use crate::{imp, shell};
mod global;
use global::*;
use hibana::{
    Endpoint,
    g::Message,
    runtime::{SessionKitStorage, ids::SessionId, program::project},
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet},
    protocol,
};
use shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan},
    imp::{
        bus::{Bus, Terminal},
        private_fs::PrivateFs,
        service::ReceivedEffects,
    },
    localside::{file_metadata, private_io},
};

#[hibana_runtime::scope]
async fn worker<'r, const WORKER: u8, const TERM: u8, const REQUEST: u8, const DATA: u8>(
    (mut worker, mut worker_io, mut worker_data): (
        Endpoint<'r, WORKER>,
        Endpoint<'r, TERM>,
        Endpoint<'r, DATA>,
    ),
    worker_terminal: Terminal,
    (bus, wash): (&Bus, &[u8]),
) -> ShellResult<()> {
    async { file_metadata::serve(&mut worker_data.borrow(&mut ()), [REQUEST_FILE]).await };
    async {
        private_io::run(
            &mut worker_io,
            PrivateFs::new(worker_terminal, bus, &[REQUEST_FILE]),
        )
        .await
    };
    async {
        let request = worker.recv::<Loan<REQUEST>>().await?;
        let mut arguments = vec![0; GUEST_MEMORY_BYTES];
        let file = ChoreoFsFile::new(REQUEST_FILE, request)
            .write_as::<NeedMaterial<REQUEST>>(&mut arguments);
        let files = ChoreoFsFiles::new(worker).file(file)?;
        let mut memory = vec![0; GUEST_MEMORY_BYTES];
        let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
        let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
        let (exit, files) = guest.run().await?;
        let status = exit.status() as i32;
        let (mut worker, (request, ())) = files.into_parts();
        let mut request = request.into_endpoint();
        request.send::<RequestsClosed<DATA>>(&()).await?;
        request.send::<FileExit>(&status).await?;
        worker.send::<Exit>(&status).await?;
        worker.send::<Returned<REQUEST>>(request).await?;
        Ok::<(), ShellError>(())
    };
    Ok(())
}

#[hibana_runtime::scope]
pub(super) async fn run(path: &str) -> ShellResult<()> {
    let source = global();
    // Export exactly the programs that this run will attach.
    macro_rules! project_roles {
        ($export:ident; $($value:ident: $role:ident),+ $(,)?) => {
            $(let $value = project::<$role>(&source);)+
            let roles = [ $((stringify!($role), $role)),+ ]
                .into_iter().collect::<std::collections::BTreeMap<_, _>>();
            let $export = serde_json::json!({
                "type":"compiled_projection", "format_version":1, "task":"11H", "scope":"material_supply",
                "session":SESSION, "roles":roles, "programs":[$(imp::projection::rows(&$value)),+]
            });
        };
    }
    project_roles!(projection;
        handler: HANDLER, private_io: PRIVATE_IO, stockroom: STOCKROOM, supply: SUPPLY,
        worker_a: WORKER_A, term_a: TERM_A, data_a: DATA_A, request_a: REQUEST_A,
        worker_b: WORKER_B, term_b: TERM_B, data_b: DATA_B, request_b: REQUEST_B,
        worker_c: WORKER_C, term_c: TERM_C, data_c: DATA_C, request_c: REQUEST_C,
        worker_d: WORKER_D, term_d: TERM_D, data_d: DATA_D, request_d: REQUEST_D,
    );
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [terminal, a_terminal, b_terminal, c_terminal, d_terminal]) =
        Bus::open(
            [
                "MATERIAL_HANDLER",
                "WORKER_A",
                "WORKER_B",
                "WORKER_C",
                "WORKER_D",
            ],
            [SUPPLY, REQUEST_A, REQUEST_B, REQUEST_C, REQUEST_D].map(|role| (session, role)),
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
            let mut private = rv.enter(session, &private_io)?;
            let mut stockroom = rv.enter(session, &stockroom)?;
            let supply = rv.enter(session, &supply)?;
            let endpoints_a = (
                rv.enter(session, &worker_a)?,
                rv.enter(session, &term_a)?,
                rv.enter(session, &data_a)?,
            );
            let endpoints_b = (
                rv.enter(session, &worker_b)?,
                rv.enter(session, &term_b)?,
                rv.enter(session, &data_b)?,
            );
            let endpoints_c = (
                rv.enter(session, &worker_c)?,
                rv.enter(session, &term_c)?,
                rv.enter(session, &data_c)?,
            );
            let endpoints_d = (
                rv.enter(session, &worker_d)?,
                rv.enter(session, &term_d)?,
                rv.enter(session, &data_d)?,
            );
            let request_a = rv.enter(session, &request_a)?;
            async {
                worker::<WORKER_A, TERM_A, REQUEST_A, DATA_A>(endpoints_a, a_terminal, (bus, &wash))
                    .await
            };
            let request_b = rv.enter(session, &request_b)?;
            async {
                worker::<WORKER_B, TERM_B, REQUEST_B, DATA_B>(endpoints_b, b_terminal, (bus, &wash))
                    .await
            };
            let request_c = rv.enter(session, &request_c)?;
            async {
                worker::<WORKER_C, TERM_C, REQUEST_C, DATA_C>(endpoints_c, c_terminal, (bus, &wash))
                    .await
            };
            let request_d = rv.enter(session, &request_d)?;
            async {
                worker::<WORKER_D, TERM_D, REQUEST_D, DATA_D>(endpoints_d, d_terminal, (bus, &wash))
                    .await
            };
            async { private_io::run(&mut private, PrivateFs::new(terminal, bus, &FILES)).await };
            async {
                let supply = handler.recv::<Loan<SUPPLY>>().await?;
                let mut orders = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let mut demands = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [order_a, order_b, order_c, order_d] = &mut orders;
                let [demand_a, demand_b, demand_c, demand_d] = &mut demands;
                let file = ChoreoFsFile::new(FILES[0], supply)
                    .file(FILES[1])?
                    .read_as::<NeedMaterial<REQUEST_A>>(demand_a)
                    .file(FILES[2])?
                    .write_as::<Replenish<WORKER_A>>(order_a)
                    .close_with::<DeliveryRecorded<WORKER_A>>()
                    .file(FILES[3])?
                    .read_as::<NeedMaterial<REQUEST_B>>(demand_b)
                    .file(FILES[4])?
                    .write_as::<Replenish<WORKER_B>>(order_b)
                    .close_with::<DeliveryRecorded<WORKER_B>>()
                    .file(FILES[5])?
                    .read_as::<NeedMaterial<REQUEST_C>>(demand_c)
                    .file(FILES[6])?
                    .write_as::<Replenish<WORKER_C>>(order_c)
                    .close_with::<DeliveryRecorded<WORKER_C>>()
                    .file(FILES[7])?
                    .read_as::<NeedMaterial<REQUEST_D>>(demand_d)
                    .file(FILES[8])?
                    .write_as::<Replenish<WORKER_D>>(order_d)
                    .close_with::<DeliveryRecorded<WORKER_D>>();
                let files = ChoreoFsFiles::new(handler).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut handler, (supply, ())) = files.into_parts();
                let mut supply = supply.into_endpoint();
                async {
                    let [mut a, mut b, mut c, mut d, mut metadata] = supply.par()?;
                    async {
                        a.recv::<RequestsClosed<DATA_A>>().await?;
                        a.send::<SupplyClosed<TERM_A>>(&()).await?;
                    };
                    async {
                        b.recv::<RequestsClosed<DATA_B>>().await?;
                        b.send::<SupplyClosed<TERM_B>>(&()).await?;
                    };
                    async {
                        c.recv::<RequestsClosed<DATA_C>>().await?;
                        c.send::<SupplyClosed<TERM_C>>(&()).await?;
                    };
                    async {
                        d.recv::<RequestsClosed<DATA_D>>().await?;
                        d.send::<SupplyClosed<TERM_D>>(&()).await?;
                    };
                    async {
                        metadata.send::<FileExit>(&status).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                handler.send::<Exit>(&status).await?;
                Ok::<(), ShellError>(())
            };
            async {
                async {
                    let [mut to_handler, mut a, mut b, mut c, mut d] = stockroom.par()?;
                    async {
                        to_handler.send::<Loan<SUPPLY>>(supply).await?;
                    };
                    async {
                        a.send::<Loan<REQUEST_A>>(request_a).await?;
                    };
                    async {
                        b.send::<Loan<REQUEST_B>>(request_b).await?;
                    };
                    async {
                        c.send::<Loan<REQUEST_C>>(request_c).await?;
                    };
                    async {
                        d.send::<Loan<REQUEST_D>>(request_d).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                let mut deliveries = Vec::new();
                let mut offset = 0;
                loop {
                    let branch = stockroom.offer().await?;
                    let ledger = FILES[0];
                    let mut entries = FILES;
                    entries[0] = ChoreoFsObject::readable(
                        ledger.path(),
                        ledger.object(),
                        ledger.fd(),
                        &deliveries,
                        protocol::FdBinding::read(protocol::FdReadRow::Base),
                    );
                    let objects = ChoreoFsObjectSet::new(entries);
                    match branch.label() {
                        worker @ (WORKER_A | WORKER_B | WORKER_C | WORKER_D) => {
                            let received = match worker {
                                WORKER_A => branch.recv::<Replenish<WORKER_A>>().await?,
                                WORKER_B => branch.recv::<Replenish<WORKER_B>>().await?,
                                WORKER_C => branch.recv::<Replenish<WORKER_C>>().await?,
                                WORKER_D => branch.recv::<Replenish<WORKER_D>>().await?,
                                _ => unreachable!(),
                            };
                            let result = simulator.apply(received).await?;
                            serde_json::to_writer(&mut deliveries, &result)
                                .map_err(|e| ShellError::message(e.to_string()))?;
                            deliveries.push(b'\n');
                            match worker {
                                WORKER_A => {
                                    stockroom.send::<DeliveryRecorded<WORKER_A>>(&()).await?
                                }
                                WORKER_B => {
                                    stockroom.send::<DeliveryRecorded<WORKER_B>>(&()).await?
                                }
                                WORKER_C => {
                                    stockroom.send::<DeliveryRecorded<WORKER_C>>(&()).await?
                                }
                                WORKER_D => {
                                    stockroom.send::<DeliveryRecorded<WORKER_D>>(&()).await?
                                }
                                _ => unreachable!(),
                            }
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
                        TERM_A => {
                            branch.recv::<SupplyClosed<TERM_A>>().await?;
                        }
                        TERM_B => {
                            branch.recv::<SupplyClosed<TERM_B>>().await?;
                        }
                        TERM_C => {
                            branch.recv::<SupplyClosed<TERM_C>>().await?;
                        }
                        TERM_D => {
                            branch.recv::<SupplyClosed<TERM_D>>().await?;
                        }
                        REQUEST_A | REQUEST_B | REQUEST_C | REQUEST_D => break,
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
                let [mut a, mut b, mut c, mut d] = stockroom.par()?;
                async {
                    let _returned = a.recv::<Returned<REQUEST_A>>().await?;
                };
                async {
                    let _returned = b.recv::<Returned<REQUEST_B>>().await?;
                };
                async {
                    let _returned = c.recv::<Returned<REQUEST_C>>().await?;
                };
                async {
                    let _returned = d.recv::<Returned<REQUEST_D>>().await?;
                };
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
