//! The inspector can open the physical inventory while the workstations are running.
use super::{
    global::{
        Accepted, Returned, STATION_1, STATION_2, STATION_3, STATION_4, WORKER_A, WORKER_B,
        WORKER_C, WORKER_D,
    },
    plant::{
        DEPOT, DRIVE_A, DRIVE_B, DRIVE_C, DRIVE_D, MACHINE_1, MACHINE_2, MACHINE_3, MACHINE_4,
        MachineIdle, PORT_A, PORT_B, PORT_C, PORT_D, Part,
    },
};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::service::SimulatorOperation,
};
use hibana::runtime::wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload};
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

pub(super) const fn order_file(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::read_write(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 66),
        b"",
        protocol::FdBinding {
            read: Some(protocol::FdReadRow::Base),
            write: Some(protocol::FdWriteRow::Object),
            readdir: None,
        },
    )
}
pub(super) const FILES: [ChoreoFsObject<'static>; 5] = [
    PARTS_FILE,
    order_file(b"service/inspect_quality/worker_a", 5),
    order_file(b"service/inspect_quality/worker_b", 6),
    order_file(b"service/inspect_quality/worker_c", 7),
    order_file(b"service/inspect_quality/worker_d", 8),
];

pub(super) struct Sample<'a, const WORKER: u8>(&'a [u8]);
impl<const WORKER: u8> Sample<'_, WORKER> {
    pub(super) const JOBS: [&'static str; 2] = match WORKER {
        WORKER_A => ["job_a1", "job_a2"],
        WORKER_B => ["job_b1", "job_b2"],
        WORKER_C => ["job_c1", "job_c2"],
        WORKER_D => ["job_d1", "job_d2"],
        _ => panic!("invalid workstation worker"),
    };
}
impl<const WORKER: u8> WireEncode for Sample<'_, WORKER> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WORKER: u8> WirePayload for Sample<'_, WORKER> {
    const SCHEMA_ID: u32 = 0xac11_6000 + WORKER as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let args: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let [first, second] = Self::JOBS;
        if args.as_object().is_some_and(|fields| fields.len() == 1)
            && args["job_id"]
                .as_str()
                .is_some_and(|id| id == first || id == second)
        {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }
    fn decode_validated_payload<'a>(value: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        value
    }
}
impl<const WORKER: u8> SimulatorOperation for Sample<'_, WORKER> {
    const RPC: (&'static str, &'static str) = ("INSPECTOR", "inspect_quality");
}
pub(super) type Check<'a, const WORKER: u8> = g::Msg<WORKER, Sample<'a, WORKER>>;
pub(super) type InspectionClosed<const PORT: u8> = g::Msg<PORT, i32>;

fn quality<const WORKER: u8, const DRIVE: u8, const PORT: u8>() -> impl Projectable {
    let measure = g::seq(
        g::send::<PARTS, DRIVE, Check<WORKER>>(),
        g::seq(
            g::send::<DRIVE, PARTS, Accepted<WORKER>>(),
            g::send::<DRIVE, PARTS, Part<WORKER>>(),
        ),
    );
    let end = g::send::<PARTS, DRIVE, InspectionClosed<PORT>>();
    g::route(g::seq(measure.roll(), end), end)
}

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
                g::par(
                    g::route(g::seq(file.roll(), close), close),
                    g::par(
                        g::par(
                            quality::<WORKER_A, DRIVE_A, PORT_A>(),
                            quality::<WORKER_B, DRIVE_B, PORT_B>(),
                        ),
                        g::par(
                            quality::<WORKER_C, DRIVE_C, PORT_C>(),
                            quality::<WORKER_D, DRIVE_D, PORT_D>(),
                        ),
                    ),
                ),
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
    let [mut a, mut b, mut c, mut d] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
    let [mut ra, mut rb, mut rc, mut rd] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
    let file = ChoreoFsFile::new(PARTS_FILE, parts)
        .file(FILES[1])?
        .write_as::<Check<WORKER_A>>(&mut a)
        .close_with::<Accepted<WORKER_A>>()
        .read_as::<Part<WORKER_A>>(&mut ra)
        .file(FILES[2])?
        .write_as::<Check<WORKER_B>>(&mut b)
        .close_with::<Accepted<WORKER_B>>()
        .read_as::<Part<WORKER_B>>(&mut rb)
        .file(FILES[3])?
        .write_as::<Check<WORKER_C>>(&mut c)
        .close_with::<Accepted<WORKER_C>>()
        .read_as::<Part<WORKER_C>>(&mut rc)
        .file(FILES[4])?
        .write_as::<Check<WORKER_D>>(&mut d)
        .close_with::<Accepted<WORKER_D>>()
        .read_as::<Part<WORKER_D>>(&mut rd);
    let files = ChoreoFsFiles::new(inspector).file(file)?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
    let (exit, files) = storage
        .init(wash, GuestMemory::new(&mut memory), files)?
        .run()
        .await?;
    let status = exit.status() as i32;
    let (mut inspector, (file, ())) = files.into_parts();
    let mut parts = file.into_endpoint();
    parts.send::<InspectionClosed<PORT_A>>(&status).await?;
    parts.send::<InspectionClosed<PORT_B>>(&status).await?;
    parts.send::<InspectionClosed<PORT_C>>(&status).await?;
    parts.send::<InspectionClosed<PORT_D>>(&status).await?;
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
        let mut files = FILES;
        files[0] = parts_file(&opened);
        let file = ChoreoFsObjectSet::new(files);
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
                let opened_file = file.choreofs().path_open(request);
                let inventory = opened_file.fd() == Some(PARTS_FILE.fd().fd());
                let reply = opened_file.opened_ret();
                if inventory {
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
                let mut files = FILES;
                files[0] = parts_file(&bytes);
                let current = ChoreoFsObjectSet::new(files);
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
