mod global;

use crate::{
    imp::{
        json::{decode, encode},
        projection,
    },
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan},
        imp::{bus::Bus, private_fs::PrivateFs, service::ReceivedEffects},
        localside::{file_metadata, private_io},
    },
};
use global::*;
use hibana::{
    Endpoint,
    g::Message,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{RoleProgram, project},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use serde_json::{Value, json};

macro_rules! programs {
    ($($field:ident: $role:ident),+ $(,)?) => {
        pub(super) struct Programs { $($field: RoleProgram<$role>,)+ }
        impl Programs {
            pub(super) fn new() -> Self {
                let source = global();
                Self { $($field: project(&source),)+ }
            }
            pub(super) fn observation(&self) -> Value {
                let roles: serde_json::Map<String, Value> = [
                    $((stringify!($role).into(), Value::from($role)),)+
                ].into_iter().collect();
                json!({"type":"compiled_projection","format_version":1,"task":"8H",
                       "session":SESSION,"roles":roles,"programs":[$(projection::rows(&self.$field)),+]})
            }
        }
    };
}
programs!(database: DATABASE, migrator: MIGRATOR, a_file: A_FILE, builder: BUILDER_A,
          db_vm: DB_VM, db_io: DB_IO, db_data: DB_DATA, a_vm: A_VM, a_io: A_IO, a_data: A_DATA,
          b_file: B_FILE, b_vm: B_VM, b_io: B_IO, b_data: B_DATA,
          ui_file: UI_FILE, ui_vm: UI_VM, ui_io: UI_IO, ui_data: UI_DATA,
          gateway: API_GATEWAY, store: API_STORE, owner: GATEWAY_OWNER,
          review_file: REVIEW_FILE, review_vm: REVIEW_VM, review_io: REVIEW_IO, review_data: REVIEW_DATA);

async fn editing_guest<const VM: u8, const FILE: u8, const END: u8>(
    mut vm: Endpoint<'_, VM>,
    wash: &[u8],
) -> ShellResult<()> {
    let file = vm.recv::<Loan<FILE>>().await?;
    let [mut request, mut reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
    let edit = ChoreoFsFile::new(EDIT_FILES[0], file)
        .write_as::<Edit<FILE>>(&mut request)
        .read_as::<Defined<FILE>>(&mut reply);
    let files = ChoreoFsFiles::new(vm).file(edit)?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
    let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
    let (exit, files) = guest.run().await?;
    let status = exit.status() as i32;
    let (mut vm, (edit, ())) = files.into_parts();
    let mut file = edit.into_endpoint();
    file.send::<Closed<END>>(&()).await?;
    file.send::<FileExit>(&status).await?;
    vm.send::<Exit>(&status).await?;
    vm.send::<Loan<FILE>>(file).await?;
    Ok(())
}

#[hibana_runtime::scope]
pub(super) async fn run_stdio(programs: &Programs, wash: &[u8]) -> ShellResult<()> {
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            db_terminal,
            a_terminal,
            b_terminal,
            ui_terminal,
            review_terminal,
        ],
    ) = Bus::open(
        [
            "DB_ADMIN",
            "BACKEND_A",
            "BACKEND_B",
            "FRONTEND_DEV",
            "REVIEWER",
        ],
        [
            (session, DATABASE),
            (session, A_FILE),
            (session, B_FILE),
            (session, UI_FILE),
            (session, API_GATEWAY),
            (session, REVIEW_FILE),
        ],
    );
    let (bus, simulator) = connection.split();
    let trial = async {
        bus.projected(programs.observation());
        let capture = |event| bus.capture(event);
        let mut slab = vec![0; 512 * 1024];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        rv.observe(&capture);
        let tap = rv.tap();
        let result = async {
            let mut db_data = rv.enter(session, &programs.db_data)?;
            let mut a_data = rv.enter(session, &programs.a_data)?;
            let mut b_data = rv.enter(session, &programs.b_data)?;
            let mut ui_data = rv.enter(session, &programs.ui_data)?;
            let mut store = rv.enter(session, &programs.store)?;
            let gateway = rv.enter(session, &programs.gateway)?;
            let mut owner = rv.enter(session, &programs.owner)?;
            let b_file = rv.enter(session, &programs.b_file)?;
            let b_vm = rv.enter(session, &programs.b_vm)?;
            let mut b_io = rv.enter(session, &programs.b_io)?;
            let ui_file = rv.enter(session, &programs.ui_file)?;
            let ui_vm = rv.enter(session, &programs.ui_vm)?;
            let mut ui_io = rv.enter(session, &programs.ui_io)?;
            let database = rv.enter(session, &programs.database)?;
            let mut migrator = rv.enter(session, &programs.migrator)?;
            let a_file = rv.enter(session, &programs.a_file)?;
            let mut builder = rv.enter(session, &programs.builder)?;
            let mut db_vm = rv.enter(session, &programs.db_vm)?;
            let mut db_io = rv.enter(session, &programs.db_io)?;
            let mut a_vm = rv.enter(session, &programs.a_vm)?;
            let mut a_io = rv.enter(session, &programs.a_io)?;
            let mut review_data = rv.enter(session, &programs.review_data)?;
            let review_file = rv.enter(session, &programs.review_file)?;
            let mut review_vm = rv.enter(session, &programs.review_vm)?;
            let mut review_io = rv.enter(session, &programs.review_io)?;

            async {
                let request = migrator.recv::<Migrate>().await?;
                let result = simulator.apply(request).await?;
                let bytes = encode(&result)?;
                let [mut admin, mut notice, mut backend] = migrator.par()?;
                async {
                    admin.send::<Migrated>(&bytes.as_slice()).await?;
                };
                async {
                    notice.send::<SchemaNotice>(&bytes.as_slice()).await?;
                };
                async {
                    backend.send::<SchemaReady>(&bytes.as_slice()).await?;
                };
                Ok::<(), ShellError>(())
            };
            async {
                let schema = builder.recv::<SchemaReady>().await?.to_vec();
                let migration = decode(&schema)?;
                let receipt = migration["data"]["receipt"]
                    .as_u64()
                    .filter(|id| {
                        *id > 0
                            && migration["success"] == true
                            && migration["data"]["status"] == "migrated"
                            && migration["data"]["migration_name"] == "shared_db_schema"
                    })
                    .ok_or_else(|| {
                        ShellError::message("8H schema receipt is not a completed migration")
                    })?;
                loop {
                    let branch = builder.offer().await?;
                    match branch.label() {
                        Implement::LOGICAL_LABEL => {
                            let request = branch.recv::<Implement>().await?;
                            let result = simulator.apply(request).await?;
                            if result["success"] != true
                                || result["data"]["inputs"]["schema"].as_u64() != Some(receipt)
                            {
                                return Err(ShellError::message(
                                    "8H build does not reference the received schema",
                                ));
                            }
                            let bytes = encode(&result)?;
                            async {
                                let [mut author, mut reviewer] = builder.par()?;
                                async {
                                    author.send::<Implemented>(&bytes.as_slice()).await?;
                                };
                                async {
                                    reviewer.send::<Candidate>(&bytes.as_slice()).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                        }
                        <Closed<BUILDER_A>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<BUILDER_A>>().await?;
                            builder.send::<Candidate>(&[].as_slice()).await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected 8H build operation {label}"
                            )));
                        }
                    }
                }
                Ok::<(), ShellError>(())
            };
            async {
                store.send::<Loan<API_GATEWAY>>(gateway).await?;
                loop {
                    let branch = store.offer().await?;
                    let reply = match branch.label() {
                        A_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<A_FILE>>().await?)
                                .await?
                        }
                        B_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<B_FILE>>().await?)
                                .await?
                        }
                        UI_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<UI_FILE>>().await?)
                                .await?
                        }
                        <Closed<API_STORE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<API_STORE>>().await?;
                            store.send::<ApiRevision>(&[].as_slice()).await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected gateway write {label}"
                            )));
                        }
                    };
                    let bytes = encode(&reply)?;
                    async {
                        let [mut gateway, mut reviewer] = store.par()?;
                        async {
                            gateway.send::<Stored>(&bytes.as_slice()).await?;
                        };
                        async {
                            reviewer.send::<ApiRevision>(&bytes.as_slice()).await?;
                        };
                        Ok::<(), ShellError>(())
                    }
                    .await?;
                }
                let _gateway = store.recv::<Loan<API_GATEWAY>>().await?;
                Ok::<(), ShellError>(())
            };
            async {
                let mut gateway = owner.recv::<Loan<API_GATEWAY>>().await?;
                loop {
                    let branch = owner.offer().await?;
                    match branch.label() {
                        A_FILE => {
                            let request = branch.recv::<Edit<A_FILE>>().await?;
                            gateway.send::<Apply<A_FILE>>(&GatewayEdit(request)).await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<A_FILE>>(&reply).await?;
                        }
                        B_FILE => {
                            let request = branch.recv::<Edit<B_FILE>>().await?;
                            gateway.send::<Apply<B_FILE>>(&GatewayEdit(request)).await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<B_FILE>>(&reply).await?;
                        }
                        UI_FILE => {
                            let request = branch.recv::<Edit<UI_FILE>>().await?;
                            gateway
                                .send::<Apply<UI_FILE>>(&GatewayEdit(request))
                                .await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<UI_FILE>>(&reply).await?;
                        }
                        A_CLOSED => {
                            branch.recv::<Closed<A_CLOSED>>().await?;
                        }
                        B_CLOSED => {
                            branch.recv::<Closed<B_CLOSED>>().await?;
                        }
                        UI_CLOSED => {
                            branch.recv::<Closed<UI_CLOSED>>().await?;
                        }
                        <Closed<GATEWAY_OWNER>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<GATEWAY_OWNER>>().await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected API submission {label}"
                            )));
                        }
                    }
                }
                gateway.send::<Closed<API_STORE>>(&()).await?;
                owner.send::<Loan<API_GATEWAY>>(gateway).await?;
                Ok::<(), ShellError>(())
            };
            async { file_metadata::run(&mut review_data, review_file, REVIEW_FILES).await };
            async {
                private_io::run(
                    &mut review_io,
                    PrivateFs::new(review_terminal, bus, &REVIEW_FILES),
                )
                .await
            };
            async {
                let file = review_vm.recv::<Loan<REVIEW_FILE>>().await?;
                let [mut candidate, mut edits] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let inbox = ChoreoFsFile::new(REVIEW_FILES[0], file)
                    .read_as::<Candidate>(&mut candidate)
                    .file(REVIEW_FILES[1])?
                    .read_as::<ApiRevision>(&mut edits);
                let files = ChoreoFsFiles::new(review_vm).file(inbox)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (inbox, ())) = files.into_parts();
                inbox.into_endpoint().send::<FileExit>(&status).await?;
                vm.send::<Exit>(&status).await?;
                Ok::<(), ShellError>(())
            };
            async { file_metadata::run(&mut b_data, b_file, EDIT_FILES).await };
            async { file_metadata::run(&mut ui_data, ui_file, EDIT_FILES).await };
            async {
                private_io::run(&mut b_io, PrivateFs::new(b_terminal, bus, &EDIT_FILES)).await
            };
            async {
                private_io::run(&mut ui_io, PrivateFs::new(ui_terminal, bus, &EDIT_FILES)).await
            };
            async { editing_guest::<B_VM, B_FILE, B_CLOSED>(b_vm, wash).await };
            async { editing_guest::<UI_VM, UI_FILE, UI_CLOSED>(ui_vm, wash).await };
            async { file_metadata::run(&mut db_data, database, DB_FILES).await };
            async {
                file_metadata::run(&mut a_data, a_file, A_FILES).await?;
                async {
                    let [mut a, mut b, mut ui] = a_data.par()?;
                    async {
                        let _file = a.recv::<Loan<A_FILE>>().await?;
                    };
                    async {
                        let _file = b.recv::<Loan<B_FILE>>().await?;
                    };
                    async {
                        let _file = ui.recv::<Loan<UI_FILE>>().await?;
                    };
                    Ok(())
                }
                .await?;
                async {
                    let [mut gateway, mut builder] = a_data.par()?;
                    async {
                        gateway.send::<Closed<GATEWAY_OWNER>>(&()).await?;
                    };
                    async {
                        builder.send::<Closed<BUILDER_A>>(&()).await?;
                    };
                    Ok(())
                }
                .await?;
                Ok::<(), ShellError>(())
            };
            async {
                private_io::run(&mut db_io, PrivateFs::new(db_terminal, bus, &DB_FILES)).await
            };
            async { private_io::run(&mut a_io, PrivateFs::new(a_terminal, bus, &A_FILES)).await };
            async {
                let database = db_vm.recv::<Loan<DATABASE>>().await?;
                let [mut request, mut reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let migration = ChoreoFsFile::new(DB_FILES[0], database)
                    .write_as::<Migrate>(&mut request)
                    .read_as::<Migrated>(&mut reply);
                let files = ChoreoFsFiles::new(db_vm).file(migration)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (migration, ())) = files.into_parts();
                migration.into_endpoint().send::<FileExit>(&status).await?;
                vm.send::<Exit>(&status).await?;
                Ok::<(), ShellError>(())
            };
            async {
                let endpoint = a_vm.recv::<Loan<A_FILE>>().await?;
                let [mut request, mut reply, mut schema, mut edit, mut defined] =
                    [(); 5].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let service = ChoreoFsFile::new(A_FILES[0], endpoint)
                    .write_as::<Implement>(&mut request)
                    .read_as::<Implemented>(&mut reply)
                    .file(A_FILES[1])?
                    .read_as::<SchemaNotice>(&mut schema)
                    .file(A_FILES[2])?
                    .write_as::<Edit<A_FILE>>(&mut edit)
                    .read_as::<Defined<A_FILE>>(&mut defined);
                let files = ChoreoFsFiles::new(a_vm).file(service)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (service, ())) = files.into_parts();
                let mut service = service.into_endpoint();
                service.send::<Closed<A_CLOSED>>(&()).await?;
                service.send::<FileExit>(&status).await?;
                vm.send::<Exit>(&status).await?;
                vm.send::<Loan<A_FILE>>(service).await?;
                Ok::<(), ShellError>(())
            };
            Ok(())
        }
        .await;
        bus.checkpoint(SESSION, tap.checkpoint());
        result
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    io.finish(bus, result, Some("review_inputs")).await
}
