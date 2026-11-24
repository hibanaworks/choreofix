//! 16H database migrations hold both the build server and the staging environment.
use super::{
    arguments::{Arguments, MIGRATION},
    files,
    global::BUILD_SERVER,
};
use crate::{
    imp::projection::rows,
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan, file_metadata, private_io},
        imp::{
            bus::Bus,
            private_fs::PrivateFs,
            service::{PairedEffects, ResourceReceipt},
        },
        localside,
    },
};
use hibana::{
    g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use serde_json::json;

const DB: u8 = 33;
const POOL: u8 = 34;
const STAGING_ENV: u8 = 35;
const FILE: u8 = 36;
const DATA: u8 = 37;
const VM: u8 = 38;
const TERMINAL: u8 = 39;
const SESSION: u32 = 163;

type Submit = g::Msg<110, Arguments<MIGRATION>>;
type UseBuild = g::Msg<111, Arguments<MIGRATION>>;
type UseStaging = g::Msg<112, Arguments<MIGRATION>>;
type ResultBytes<'a> = g::Msg<113, &'a [u8]>;
type BuildLoan<'a> = g::Msg<114, hibana::Endpoint<'a, BUILD_SERVER>>;
type StagingLoan<'a> = g::Msg<115, hibana::Endpoint<'a, STAGING_ENV>>;

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    let loans = g::par(
        g::send::<POOL, DB, BuildLoan>(),
        g::send::<POOL, DB, StagingLoan>(),
    );
    let uses = g::par(
        g::send::<DB, BUILD_SERVER, UseBuild>(),
        g::send::<DB, STAGING_ENV, UseStaging>(),
    );
    let returns = g::par(
        g::send::<DB, POOL, BuildLoan>(),
        g::send::<DB, POOL, StagingLoan>(),
    );
    let migrate = g::seq(
        g::send::<FILE, DB, Submit>(),
        g::seq(
            loans,
            g::seq(uses, g::par(returns, g::send::<DB, FILE, ResultBytes>())),
        ),
    );
    let close = g::seq(g::send::<FILE, DB, Exit>(), g::send::<DB, POOL, Exit>());
    let file_exit = g::send::<FILE, DATA, FileExit>();
    let source = g::seq(
        g::send::<DATA, POOL, Loan<FILE>>(),
        g::par(
            g::route(g::seq(migrate.roll(), close), close),
            g::par(
                g::route(
                    g::seq(file_metadata::<FILE, DATA>().roll(), file_exit),
                    file_exit,
                ),
                g::seq(
                    private_io::<VM, TERMINAL>(),
                    g::send::<VM, TERMINAL, Exit>(),
                ),
            ),
        ),
    );
    let db_p = project::<DB>(&source);
    let pool_p = project::<POOL>(&source);
    let build_p = project::<BUILD_SERVER>(&source);
    let stage_p = project::<STAGING_ENV>(&source);
    let file_p = project::<FILE>(&source);
    let data_p = project::<DATA>(&source);
    let vm_p = project::<VM>(&source);
    let terminal_p = project::<TERMINAL>(&source);
    let projection = json!({"type":"compiled_projection","format_version":1,"task":"16H","session":SESSION,
        "roles":{"DB_ADMIN":DB,"POOL":POOL,"BUILD_SERVER":BUILD_SERVER,"STAGING_ENV":STAGING_ENV,
        "DB_FILE":FILE,"DB_DATA":DATA,"DB_VM":VM,"DB_TERMINAL":TERMINAL},
        "labels":{"Submit":110,"UseBuild":111,"UseStaging":112,"Result":113},
        "programs":[rows(&db_p),rows(&pool_p),rows(&build_p),rows(&stage_p),rows(&file_p),rows(&data_p),rows(&vm_p),rows(&terminal_p)]});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [shell]) = Bus::open(
        ["DB_ADMIN"],
        [BUILD_SERVER, STAGING_ENV, FILE].map(|role| (session, role)),
    );
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let capture = |event| bus.capture(event);
    let mut slab = vec![0; 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&capture);
    let tap = rv.tap();
    let trial = async {
        let mut db = rv.enter(session, &db_p)?;
        let mut pool = rv.enter(session, &pool_p)?;
        let mut build = rv.enter(session, &build_p)?;
        let mut stage = rv.enter(session, &stage_p)?;
        let mut data = rv.enter(session, &data_p)?;
        let file = rv.enter(session, &file_p)?;
        let vm = rv.enter(session, &vm_p)?;
        let mut terminal = rv.enter(session, &terminal_p)?;
        async { localside::file_metadata::run(&mut data, file, files::DB).await };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files::DB)).await
        };
        let inlet = pool.recv::<Loan<FILE>>().await?;
        async {
            let mut request = vec![0; GUEST_MEMORY_BYTES];
            let mut result = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::DB[0], inlet)
                .write_as::<Submit>(&mut request)
                .read_as::<ResultBytes>(&mut result);
            let mounts = ChoreoFsFiles::new(vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            inlet.send::<FileExit>(&status).await?;
            inlet.send::<Exit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async {
            loop {
                let branch = pool.offer().await?;
                if branch.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    branch.recv::<Exit>().await?;
                    break;
                }
                drop(branch);
                async {
                    let [mut b, mut s] = pool.par()?;
                    async {
                        b.send::<BuildLoan>(build).await?;
                    };
                    async {
                        s.send::<StagingLoan>(stage).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                (build, stage) = async {
                    let [mut b, mut s] = pool.par()?;
                    async { Ok::<_, ShellError>(b.recv::<BuildLoan>().await?) };
                    async { Ok::<_, ShellError>(s.recv::<StagingLoan>().await?) };
                }
                .await?;
            }
            Ok::<(), ShellError>(())
        };
        async {
            loop {
                let next = db.offer().await?;
                if next.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    let status = next.recv::<Exit>().await?;
                    db.send::<Exit>(&status).await?;
                    break;
                }
                let admitted = ResourceReceipt::retain(next.recv::<Submit>().await?);
                let arguments = Arguments::<MIGRATION>::from_bytes(admitted.as_bytes())?;
                let (mut build, mut stage) = async {
                    let [mut b, mut s] = db.par()?;
                    async { Ok::<_, ShellError>(b.recv::<BuildLoan>().await?) };
                    async { Ok::<_, ShellError>(s.recv::<StagingLoan>().await?) };
                }
                .await?;
                let (build_request, stage_request) = async {
                    let [mut b, mut s] = db.par()?;
                    async {
                        b.send::<UseBuild>(&arguments).await?;
                        Ok::<_, ShellError>(ResourceReceipt::retain(
                            build.recv::<UseBuild>().await?,
                        ))
                    };
                    async {
                        s.send::<UseStaging>(&arguments).await?;
                        Ok::<_, ShellError>(ResourceReceipt::retain(
                            stage.recv::<UseStaging>().await?,
                        ))
                    };
                }
                .await?;
                if build_request.as_bytes() != admitted.as_bytes()
                    || stage_request.as_bytes() != admitted.as_bytes()
                {
                    return Err(ShellError::message(
                        "resource requests differ from the admitted migration",
                    ));
                }
                let result =
                    serde_json::to_vec(&effects.apply_pair(build_request, stage_request).await?)
                        .map_err(|error| ShellError::message(error.to_string()))?;
                async {
                    let [mut b, mut s, mut file] = db.par()?;
                    async {
                        b.send::<BuildLoan>(build).await?;
                    };
                    async {
                        s.send::<StagingLoan>(stage).await?;
                    };
                    async {
                        file.send::<ResultBytes>(&result.as_slice()).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
            }
            Ok::<(), ShellError>(())
        };
        Ok::<(), ShellError>(())
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(bus, result, Some("16H database migration")).await
}
