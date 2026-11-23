//! The inspector can open the physical inventory while the workstations are running.
use super::{
    global::{Returned, STATION_1, STATION_2, STATION_3, STATION_4},
    plant::{DEPOT, MACHINE_1, MACHINE_2, MACHINE_3, MACHINE_4, MachineIdle},
};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
};
use hibana::{Endpoint, g, g::Message, runtime::program::Projectable};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet, FdSpec, ObjectId},
    protocol,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) const INSPECTOR: u8 = 42;
pub(super) const INSPECTOR_TERM: u8 = 43;
pub(super) const PARTS: u8 = 44;
pub(super) const BENCH: u8 = 45;
pub(super) type CutResult<'a, const MACHINE: u8> = g::Msg<MACHINE, &'a [u8]>;
pub(super) type Recorded<const MACHINE: u8> = g::Msg<MACHINE, ()>;
pub(super) type Retire = g::Msg<246, ()>;

const fn parts_file(bytes: &[u8]) -> ChoreoFsObject<'_> {
    ChoreoFsObject::readable(
        b"service/parts",
        ObjectId(4),
        FdSpec::new(4, 2),
        bytes,
        protocol::FdBinding::read(protocol::FdReadRow::Base),
    )
}
pub(super) const PARTS_FILE: ChoreoFsObject<'static> = parts_file(b"{}");

pub(super) fn global() -> impl Projectable {
    let read = g::seq(
        g::send::<PARTS, BENCH, protocol::FdReadReqMsg>(),
        g::send::<BENCH, PARTS, protocol::FdReadRetMsg>(),
    );
    let file = g::route(read, file_metadata::<PARTS, BENCH>());
    let close = g::send::<PARTS, BENCH, FileExit>();
    g::seq(
        g::send::<DEPOT, INSPECTOR, Loan<PARTS>>(),
        g::seq(
            g::par(
                g::route(g::seq(file.roll(), close), close),
                g::seq(
                    private_io::<INSPECTOR, INSPECTOR_TERM>(),
                    g::send::<INSPECTOR, INSPECTOR_TERM, Exit>(),
                ),
            ),
            g::send::<INSPECTOR, DEPOT, Returned<PARTS>>(),
        ),
    )
}

pub(super) async fn inspector(
    mut inspector: Endpoint<'_, INSPECTOR>,
    wash: &[u8],
) -> ShellResult<()> {
    let parts = inspector.recv::<Loan<PARTS>>().await?;
    let files = ChoreoFsFiles::new(inspector).file(ChoreoFsFile::new(PARTS_FILE, parts))?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
    let (exit, files) = storage
        .init(wash, GuestMemory::new(&mut memory), files)?
        .run()
        .await?;
    let status = exit.status() as i32;
    let (mut inspector, (file, ())) = files.into_parts();
    let mut parts = file.into_endpoint();
    parts.send::<FileExit>(&status).await?;
    inspector.send::<Exit>(&status).await?;
    inspector.send::<Returned<PARTS>>(parts).await?;
    Ok(())
}

pub(super) async fn bench(mut bench: Endpoint<'_, BENCH>) -> ShellResult<()> {
    let mut parts = BTreeMap::<String, Value>::new();
    let mut opened = Vec::new();
    let mut offset = 0;
    loop {
        let branch = bench.offer().await?;
        let label = branch.label();
        let file = ChoreoFsObjectSet::new([parts_file(&opened)]);
        match label {
            STATION_1 => {
                let status = branch.recv::<MachineIdle<STATION_1>>().await?;
                bench.send::<MachineIdle<MACHINE_1>>(&status).await?;
            }
            STATION_2 => {
                let status = branch.recv::<MachineIdle<STATION_2>>().await?;
                bench.send::<MachineIdle<MACHINE_2>>(&status).await?;
            }
            STATION_3 => {
                let status = branch.recv::<MachineIdle<STATION_3>>().await?;
                bench.send::<MachineIdle<MACHINE_3>>(&status).await?;
            }
            STATION_4 => {
                let status = branch.recv::<MachineIdle<STATION_4>>().await?;
                bench.send::<MachineIdle<MACHINE_4>>(&status).await?;
            }
            MACHINE_1 | MACHINE_2 | MACHINE_3 | MACHINE_4 => {
                let payload = match label {
                    MACHINE_1 => branch.recv::<CutResult<MACHINE_1>>().await?,
                    MACHINE_2 => branch.recv::<CutResult<MACHINE_2>>().await?,
                    MACHINE_3 => branch.recv::<CutResult<MACHINE_3>>().await?,
                    _ => branch.recv::<CutResult<MACHINE_4>>().await?,
                };
                let result: Value = serde_json::from_slice(payload)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                let part = &result["data"];
                match (result["success"].as_bool(), part["status"].as_str()) {
                    (Some(false), Some("material_exhausted")) => (),
                    (Some(true), Some("completed")) => {
                        let id = part["job_id"]
                            .as_str()
                            .ok_or_else(|| ShellError::message("missing job id"))?;
                        let receipt = part["receipt"]
                            .as_u64()
                            .ok_or_else(|| ShellError::message("missing part receipt"))?;
                        if parts
                            .get(id)
                            .and_then(|p| p["receipt"].as_u64())
                            .is_none_or(|previous| previous < receipt)
                        {
                            parts.insert(id.to_owned(), part.clone());
                        }
                    }
                    _ => return Err(ShellError::message("unexpected manufacturing result")),
                }
                match label {
                    MACHINE_1 => bench.send::<Recorded<MACHINE_1>>(&()).await?,
                    MACHINE_2 => bench.send::<Recorded<MACHINE_2>>(&()).await?,
                    MACHINE_3 => bench.send::<Recorded<MACHINE_3>>(&()).await?,
                    _ => bench.send::<Recorded<MACHINE_4>>(&()).await?,
                }
            }
            protocol::LABEL_WASI_PATH_OPEN => {
                let request = branch.recv::<protocol::PathOpenReqMsg>().await?;
                let reply = file.choreofs().path_open(request).opened_ret();
                if reply.0.errno() == 0 {
                    opened = serde_json::to_vec(&parts)
                        .map_err(|e| ShellError::message(e.to_string()))?;
                    offset = 0;
                }
                bench.send::<protocol::PathOpenRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_READ => {
                let request = branch.recv::<protocol::FdReadReqMsg>().await?;
                let (reply, next) = file.choreofs().fd_read(request).read_from(offset)?;
                offset = next;
                bench.send::<protocol::FdReadRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let request = branch.recv::<protocol::FdWriteObjectReqMsg>().await?;
                let reply = file.choreofs().fd_write(request).written();
                bench.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let request = branch.recv::<protocol::FdFdstatGetReqMsg>().await?;
                let reply = file.choreofs().fd_fdstat_get(request);
                bench.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET => {
                let request = branch.recv::<protocol::FdFilestatGetReqMsg>().await?;
                let reply = file.choreofs().fd_filestat_get(request);
                bench.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let request = branch.recv::<protocol::PathFilestatGetReqMsg>().await?;
                let bytes =
                    serde_json::to_vec(&parts).map_err(|e| ShellError::message(e.to_string()))?;
                let current = ChoreoFsObjectSet::new([parts_file(&bytes)]);
                let reply = current.choreofs().path_filestat_get(request);
                bench
                    .send::<protocol::PathFilestatGetRetMsg>(&reply)
                    .await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_GET => {
                let request = branch.recv::<protocol::FdPrestatGetReqMsg>().await?;
                let reply = protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(
                    request.0.fd(),
                    0,
                    8,
                ));
                bench.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = branch.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                    request.0.fd(),
                    b"",
                    8,
                )?);
                bench
                    .send::<protocol::FdPrestatDirNameRetMsg>(&reply)
                    .await?;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let request = branch.recv::<protocol::FdCloseReqMsg>().await?;
                let reply = file.choreofs().fd_close(request);
                bench.send::<protocol::FdCloseRetMsg>(&reply).await?;
            }
            FileExit::LOGICAL_LABEL => {
                let status = branch.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!(
                        "inspector exited with {status}"
                    )));
                }
            }
            Retire::LOGICAL_LABEL => {
                branch.recv::<Retire>().await?;
                return Ok(());
            }
            _ => {
                return Err(ShellError::message(format!(
                    "unexpected inspection bench operation {label}"
                )));
            }
        }
    }
}
