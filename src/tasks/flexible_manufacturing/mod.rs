use crate::{imp, shell};
mod global;
use global::*;
use hibana::{
    g::Message,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{RoleProgram, project},
    },
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet},
    protocol,
};
use shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan},
    imp::{bus::Bus, private_fs::PrivateFs, service::ReceivedEffects},
    localside::{file_metadata, private_io},
};

#[hibana_runtime::scope]
pub(super) async fn run(path: &str) -> ShellResult<()> {
    let source = global();
    let handler: RoleProgram<HANDLER> = project(&source);
    let private: RoleProgram<PRIVATE_IO> = project(&source);
    let supply: RoleProgram<SUPPLY> = project(&source);
    let stockroom: RoleProgram<STOCKROOM> = project(&source);
    let worker: RoleProgram<WORKER_A> = project(&source);
    let worker_io: RoleProgram<WORKER_IO> = project(&source);
    let request: RoleProgram<WORKER_REQUEST> = project(&source);
    let worker_data: RoleProgram<WORKER_DATA> = project(&source);
    let projection = serde_json::json!({"type":"compiled_projection","format_version":1,"task":"11H","scope":"material_supply","session":SESSION,
        "roles":{"HANDLER":HANDLER, "PRIVATE_IO":PRIVATE_IO, "SUPPLY":SUPPLY, "STOCKROOM":STOCKROOM, "WORKER_A":WORKER_A,"WORKER_IO":WORKER_IO,"WORKER_REQUEST":WORKER_REQUEST,"WORKER_DATA":WORKER_DATA},
        "programs":[imp::projection::rows(&handler),imp::projection::rows(&private),imp::projection::rows(&supply),imp::projection::rows(&stockroom),imp::projection::rows(&worker),imp::projection::rows(&worker_io),imp::projection::rows(&request),imp::projection::rows(&worker_data)]});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [terminal, worker_terminal]) = Bus::open(
        ["MATERIAL_HANDLER", "WORKER_A"],
        [(session, SUPPLY), (session, WORKER_REQUEST)],
    );
    let (bus, simulator) = connection.split();
    let trial = async {
        bus.projected(projection);
        let capture = |event| bus.capture(event);
        let mut slab = vec![0; 256 * 1024];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        rv.observe(&capture);
        let tap = rv.tap();
        let result = async {
            let mut handler = rv.enter(session, &handler)?;
            let mut private = rv.enter(session, &private)?;
            let mut stockroom = rv.enter(session, &stockroom)?;
            let supply = rv.enter(session, &supply)?;
            let mut worker = rv.enter(session, &worker)?;
            let mut worker_io = rv.enter(session, &worker_io)?;
            let request = rv.enter(session, &request)?;
            let mut worker_data = rv.enter(session, &worker_data)?;
            async { file_metadata::serve(&mut worker_data.borrow(&mut ()), [REQUEST_FILE]).await };
            async {
                private_io::run(
                    &mut worker_io,
                    PrivateFs::new(worker_terminal, bus, &[REQUEST_FILE]),
                )
                .await
            };
            async {
                let request = worker.recv::<Loan<WORKER_REQUEST>>().await?;
                let mut arguments = vec![0; GUEST_MEMORY_BYTES];
                let file = ChoreoFsFile::new(REQUEST_FILE, request)
                    .write_as::<NeedMaterial>(&mut arguments);
                let files = ChoreoFsFiles::new(worker).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut worker, (request, ())) = files.into_parts();
                let mut request = request.into_endpoint();
                request.send::<RequestsClosed>(&()).await?;
                request.send::<FileExit>(&status).await?;
                worker.send::<Exit>(&status).await?;
                worker.send::<Loan<WORKER_REQUEST>>(request).await?;
                Ok::<(), ShellError>(())
            };
            async { private_io::run(&mut private, PrivateFs::new(terminal, bus, &FILES)).await };
            async {
                let supply = handler.recv::<Loan<SUPPLY>>().await?;
                let mut arguments = vec![0; GUEST_MEMORY_BYTES];
                let mut demand = vec![0; GUEST_MEMORY_BYTES];
                let file = ChoreoFsFile::new(FILES[0], supply)
                    .write_as::<Replenish>(&mut arguments)
                    .close_with::<DeliveryRecorded>()
                    .file(FILES[1])?
                    .file(FILES[2])?
                    .read_as::<NeedMaterial>(&mut demand);
                let files = ChoreoFsFiles::new(handler).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut handler, (supply, ())) = files.into_parts();
                let mut supply = supply.into_endpoint();
                supply.recv::<RequestsClosed>().await?;
                supply.send::<SupplyClosed>(&()).await?;
                supply.send::<FileExit>(&status).await?;
                handler.send::<Exit>(&status).await?;
                Ok::<(), ShellError>(())
            };
            async {
                async {
                    let [mut to_handler, mut to_worker] = stockroom.par()?;
                    async {
                        to_handler.send::<Loan<SUPPLY>>(supply).await?;
                    };
                    async {
                        to_worker.send::<Loan<WORKER_REQUEST>>(request).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                let mut deliveries = Vec::new();
                let mut offset = 0;
                loop {
                    let branch = stockroom.offer().await?;
                    let ledger = FILES[1];
                    let objects = ChoreoFsObjectSet::new([
                        FILES[0],
                        ChoreoFsObject::readable(
                            ledger.path(),
                            ledger.object(),
                            ledger.fd(),
                            &deliveries,
                            protocol::FdBinding::read(protocol::FdReadRow::Base),
                        ),
                        FILES[2],
                    ]);
                    match branch.label() {
                        Replenish::LOGICAL_LABEL => {
                            let received = branch.recv::<Replenish>().await?;
                            let result = simulator.apply(received).await?;
                            serde_json::to_writer(&mut deliveries, &result)
                                .map_err(|e| ShellError::message(e.to_string()))?;
                            deliveries.push(b'\n');
                            stockroom.send::<DeliveryRecorded>(&()).await?;
                        }
                        protocol::LABEL_WASI_PATH_OPEN => {
                            let req = branch.recv::<protocol::PathOpenReqMsg>().await?;
                            let result = objects.choreofs().path_open(req).opened_ret();
                            if result.0.errno() == 0 && result.0.fd() == ledger.fd().fd() {
                                offset = 0;
                            }
                            stockroom.send::<protocol::PathOpenRetMsg>(&result).await?;
                        }
                        protocol::LABEL_WASI_FD_READ => {
                            let req = branch.recv::<protocol::FdReadReqMsg>().await?;
                            let (result, next) =
                                objects.choreofs().fd_read(req).read_from(offset)?;
                            if result.0.errno() == 0 {
                                offset = next;
                            }
                            stockroom.send::<protocol::FdReadRetMsg>(&result).await?;
                        }
                        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                            let req = branch.recv::<protocol::FdWriteObjectReqMsg>().await?;
                            let result = objects.choreofs().fd_write(req).written();
                            stockroom
                                .send::<protocol::FdWriteObjectRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_FD_PRESTAT_GET => {
                            let req = branch.recv::<protocol::FdPrestatGetReqMsg>().await?;
                            let result = protocol::FdPrestatRet(
                                protocol::FdPrestat::new_with_errno(req.0.fd(), 0, 8),
                            );
                            stockroom
                                .send::<protocol::FdPrestatGetRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                            let req = branch.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                            let result = protocol::FdPrestatDirNameRet(
                                protocol::FdPrestatDirNameDone::new(req.0.fd(), b"", 8)?,
                            );
                            stockroom
                                .send::<protocol::FdPrestatDirNameRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_FD_FDSTAT_GET => {
                            let req = branch.recv::<protocol::FdFdstatGetReqMsg>().await?;
                            let result = objects.choreofs().fd_fdstat_get(req);
                            stockroom
                                .send::<protocol::FdFdstatGetRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_FD_FILESTAT_GET => {
                            let req = branch.recv::<protocol::FdFilestatGetReqMsg>().await?;
                            let result = objects.choreofs().fd_filestat_get(req);
                            stockroom
                                .send::<protocol::FdFilestatGetRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                            let req = branch.recv::<protocol::PathFilestatGetReqMsg>().await?;
                            let result = objects.choreofs().path_filestat_get(req);
                            stockroom
                                .send::<protocol::PathFilestatGetRetMsg>(&result)
                                .await?;
                        }
                        protocol::LABEL_WASI_FD_CLOSE => {
                            let req = branch.recv::<protocol::FdCloseReqMsg>().await?;
                            let result = objects.choreofs().fd_close(req);
                            stockroom.send::<protocol::FdCloseRetMsg>(&result).await?;
                        }
                        SupplyClosed::LOGICAL_LABEL => {
                            branch.recv::<SupplyClosed>().await?;
                        }
                        <Loan<WORKER_REQUEST>>::LOGICAL_LABEL => {
                            let _returned = branch.recv::<Loan<WORKER_REQUEST>>().await?;
                            break;
                        }
                        FileExit::LOGICAL_LABEL => {
                            let status = branch.recv::<FileExit>().await?;
                            if status != 0 {
                                return Err(ShellError::message(format!(
                                    "material handler exited with {status}"
                                )));
                            }
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected stockroom operation {label}"
                            )));
                        }
                    }
                }
                Ok::<(), ShellError>(())
            };
            Ok(())
        }
        .await;
        bus.checkpoint(SESSION, tap.checkpoint());
        result
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    io.finish(bus, result, Some("material_supply")).await
}
