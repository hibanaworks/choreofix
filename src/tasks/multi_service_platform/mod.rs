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
          db_vm: DB_VM, db_io: DB_IO, db_data: DB_DATA, a_vm: A_VM, a_io: A_IO, a_data: A_DATA);

#[hibana_runtime::scope]
pub(super) async fn run_stdio(programs: &Programs, wash: &[u8]) -> ShellResult<()> {
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [db_terminal, a_terminal]) = Bus::open(
        ["DB_ADMIN", "BACKEND_A"],
        [(session, DATABASE), (session, A_FILE)],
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
            let database = rv.enter(session, &programs.database)?;
            let mut migrator = rv.enter(session, &programs.migrator)?;
            let a_file = rv.enter(session, &programs.a_file)?;
            let mut builder = rv.enter(session, &programs.builder)?;
            let mut db_vm = rv.enter(session, &programs.db_vm)?;
            let mut db_io = rv.enter(session, &programs.db_io)?;
            let mut a_vm = rv.enter(session, &programs.a_vm)?;
            let mut a_io = rv.enter(session, &programs.a_io)?;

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
                            builder.send::<Implemented>(&bytes.as_slice()).await?;
                        }
                        <Loan<A_FILE>>::LOGICAL_LABEL => {
                            let _returned_file = branch.recv::<Loan<A_FILE>>().await?;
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
            async { file_metadata::run(&mut db_data, database, DB_FILES).await };
            async { file_metadata::run(&mut a_data, a_file, A_FILES).await };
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
                let [mut request, mut reply, mut schema] =
                    [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let service = ChoreoFsFile::new(A_FILES[0], endpoint)
                    .write_as::<Implement>(&mut request)
                    .read_as::<Implemented>(&mut reply)
                    .file(A_FILES[1])?
                    .read_as::<SchemaNotice>(&mut schema);
                let files = ChoreoFsFiles::new(a_vm).file(service)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (service, ())) = files.into_parts();
                let mut service = service.into_endpoint();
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
    io.finish(bus, result, Some("schema_and_service_a_build"))
        .await
}
