//! Registry inspection and database migration use disjoint infrastructure.
use super::{
    arguments::{Arguments, MIGRATION, SECURITY_COMPONENT, SECURITY_WORKSPACE},
    files,
    global::{
        ARTIFACT_STORE, BUILD_SERVER, E2e, E2eTested, Integrated, Integration, MASTER_DATA,
        MASTER_FILE, MASTER_IO, MASTER_VM, QA, QA_DATA, QA_FILE, QA_IO, QA_VM, QaReport,
        REGISTRY_OWNER, RegistryLoan, TEST_ENV,
    },
};
use crate::{
    imp::projection::rows,
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan, file_metadata, private_io},
        imp::{
            bus::Bus,
            private_fs::PrivateFs,
            service::{PairedEffects, ReceivedEffects, ResourceReceipt},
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
const SECURITY: u8 = 40;
const REVIEW_FILE: u8 = 41;
const REVIEW_DATA: u8 = 42;
const REVIEW_VM: u8 = 43;
const REVIEW_TERMINAL: u8 = 44;
const TEST_OWNER: u8 = 45;
const SESSION: u32 = 163;

type Submit = g::Msg<110, Arguments<MIGRATION>>;
type UseBuild = g::Msg<111, Arguments<MIGRATION>>;
type UseStaging = g::Msg<112, Arguments<MIGRATION>>;
type ResultBytes<'a> = g::Msg<113, &'a [u8]>;
type BuildLoan<'a> = g::Msg<114, hibana::Endpoint<'a, BUILD_SERVER>>;
type StagingLoan<'a> = g::Msg<115, hibana::Endpoint<'a, STAGING_ENV>>;
type Pull = g::Msg<116, Arguments<SECURITY_WORKSPACE>>;
type Scan = g::Msg<117, Arguments<SECURITY_COMPONENT>>;
type Pulled<'a> = g::Msg<118, &'a [u8]>;
type Scanned<'a> = g::Msg<119, &'a [u8]>;
type RegistryReport<'a> = g::Msg<120, &'a [u8]>;
type MigrationReport<'a> = g::Msg<121, &'a [u8]>;

fn registry_inspection() -> impl Projectable + Copy {
    let checkout = g::send::<REGISTRY_OWNER, SECURITY, RegistryLoan>();
    let release = g::send::<SECURITY, REGISTRY_OWNER, RegistryLoan>();
    let pull = g::seq(
        g::send::<REVIEW_FILE, SECURITY, Pull>(),
        g::seq(
            checkout,
            g::seq(
                g::send::<SECURITY, ARTIFACT_STORE, Pull>(),
                g::seq(g::send::<ARTIFACT_STORE, REVIEW_FILE, Pulled>(), release),
            ),
        ),
    );
    let scan = g::seq(
        g::send::<REVIEW_FILE, SECURITY, Scan>(),
        g::seq(
            checkout,
            g::seq(
                g::send::<SECURITY, ARTIFACT_STORE, Scan>(),
                g::seq(g::send::<ARTIFACT_STORE, REVIEW_FILE, Scanned>(), release),
            ),
        ),
    );
    let report = g::send::<SECURITY, MASTER_FILE, RegistryReport>();
    let close_review = g::seq(
        g::send::<REVIEW_FILE, SECURITY, Exit>(),
        g::seq(g::send::<SECURITY, REGISTRY_OWNER, Exit>(), report),
    );
    g::route(
        g::seq(g::seq(g::route(pull, scan), report).roll(), close_review),
        close_review,
    )
}

async fn security_reviewer(
    mut reviewer: hibana::Endpoint<'_, SECURITY>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    loop {
        let next = reviewer.offer().await?;
        let report = match next.label() {
            <Pull as g::Message>::LOGICAL_LABEL => {
                let args = Arguments::<SECURITY_WORKSPACE>::from_bytes(
                    next.recv::<Pull>().await?.as_bytes(),
                )?;
                let mut store = reviewer.recv::<RegistryLoan>().await?;
                reviewer.send::<Pull>(&args).await?;
                let request = store.recv::<Pull>().await?;
                if request.as_bytes() != args.as_bytes() {
                    return Err(ShellError::message(
                        "registry pull differs from the admitted request",
                    ));
                }
                let reply = serde_json::to_vec(&effects.apply(request).await?)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                store.send::<Pulled>(&reply.as_slice()).await?;
                reviewer.send::<RegistryLoan>(store).await?;
                reply
            }
            <Scan as g::Message>::LOGICAL_LABEL => {
                let args = Arguments::<SECURITY_COMPONENT>::from_bytes(
                    next.recv::<Scan>().await?.as_bytes(),
                )?;
                let mut store = reviewer.recv::<RegistryLoan>().await?;
                reviewer.send::<Scan>(&args).await?;
                let request = store.recv::<Scan>().await?;
                if request.as_bytes() != args.as_bytes() {
                    return Err(ShellError::message(
                        "registry scan differs from the admitted request",
                    ));
                }
                let reply = serde_json::to_vec(&effects.apply(request).await?)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                store.send::<Scanned>(&reply.as_slice()).await?;
                reviewer.send::<RegistryLoan>(store).await?;
                reply
            }
            <Exit as g::Message>::LOGICAL_LABEL => {
                let status = next.recv::<Exit>().await?;
                reviewer.send::<Exit>(&status).await?;
                reviewer.send::<RegistryReport>(&&[][..]).await?;
                break;
            }
            label => {
                return Err(ShellError::message(format!(
                    "unexpected review operation {label}"
                )));
            }
        };
        reviewer.send::<RegistryReport>(&report.as_slice()).await?;
    }
    Ok(())
}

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
    let migration_report = g::send::<DB, MASTER_FILE, MigrationReport>();
    let migration = g::seq(
        g::send::<FILE, DB, Submit>(),
        g::seq(
            loans,
            g::seq(uses, g::par(returns, g::send::<DB, FILE, ResultBytes>())),
        ),
    );
    let close = g::seq(
        g::send::<FILE, DB, Exit>(),
        g::seq(g::send::<DB, POOL, Exit>(), migration_report),
    );
    let file_exit = g::send::<FILE, DATA, FileExit>();
    let database = g::seq(
        g::send::<DATA, POOL, Loan<FILE>>(),
        g::par(
            g::route(
                g::seq(g::seq(migration, migration_report).roll(), close),
                close,
            ),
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
    let close_file = g::send::<REVIEW_FILE, REVIEW_DATA, FileExit>();
    let review = g::seq(
        g::send::<REVIEW_DATA, REGISTRY_OWNER, Loan<REVIEW_FILE>>(),
        g::par(
            registry_inspection(),
            g::par(
                g::route(
                    g::seq(
                        file_metadata::<REVIEW_FILE, REVIEW_DATA>().roll(),
                        close_file,
                    ),
                    close_file,
                ),
                g::seq(
                    private_io::<REVIEW_VM, REVIEW_TERMINAL>(),
                    g::send::<REVIEW_VM, REVIEW_TERMINAL, Exit>(),
                ),
            ),
        ),
    );
    let master_exit = g::send::<MASTER_FILE, MASTER_DATA, FileExit>();
    let qa_report = g::send::<QA, MASTER_FILE, QaReport>();
    let lend = g::send::<TEST_OWNER, QA, Loan<TEST_ENV>>();
    let release = g::send::<QA, TEST_OWNER, Loan<TEST_ENV>>();
    let integration = g::seq(
        g::send::<QA_FILE, QA, Integration>(),
        g::seq(
            lend,
            g::seq(
                g::send::<QA, TEST_ENV, Integration>(),
                g::send::<TEST_ENV, QA_FILE, Integrated>(),
            ),
        ),
    );
    let e2e = g::seq(
        g::send::<QA_FILE, QA, E2e>(),
        g::seq(
            lend,
            g::seq(
                g::send::<QA, TEST_ENV, E2e>(),
                g::send::<TEST_ENV, QA_FILE, E2eTested>(),
            ),
        ),
    );
    let suites = g::seq(g::route(integration, e2e), g::seq(release, qa_report));
    let qa_exit = g::seq(
        g::send::<QA_FILE, QA, Exit>(),
        g::seq(g::send::<QA, TEST_OWNER, Exit>(), qa_report),
    );
    let close_qa_file = g::send::<QA_FILE, QA_DATA, FileExit>();
    let qa = g::seq(
        g::send::<QA_DATA, TEST_OWNER, Loan<QA_FILE>>(),
        g::par(
            g::route(g::seq(suites.roll(), qa_exit), qa_exit),
            g::par(
                g::route(
                    g::seq(file_metadata::<QA_FILE, QA_DATA>().roll(), close_qa_file),
                    close_qa_file,
                ),
                g::seq(
                    private_io::<QA_VM, QA_IO>(),
                    g::send::<QA_VM, QA_IO, Exit>(),
                ),
            ),
        ),
    );
    let master = g::par(
        g::route(
            g::seq(
                file_metadata::<MASTER_FILE, MASTER_DATA>().roll(),
                master_exit,
            ),
            master_exit,
        ),
        g::seq(
            private_io::<MASTER_VM, MASTER_IO>(),
            g::send::<MASTER_VM, MASTER_IO, Exit>(),
        ),
    );
    let source = g::seq(
        g::send::<MASTER_DATA, MASTER_VM, Loan<MASTER_FILE>>(),
        g::par(master, g::par(qa, g::par(database, review))),
    );
    let master_file_p = project::<MASTER_FILE>(&source);
    let master_data_p = project::<MASTER_DATA>(&source);
    let master_vm_p = project::<MASTER_VM>(&source);
    let master_io_p = project::<MASTER_IO>(&source);
    let qa_p = project::<QA>(&source);
    let owner_p = project::<TEST_OWNER>(&source);
    let test_p = project::<TEST_ENV>(&source);
    let qa_vm_p = project::<QA_VM>(&source);
    let qa_file_p = project::<QA_FILE>(&source);
    let qa_data_p = project::<QA_DATA>(&source);
    let qa_io_p = project::<QA_IO>(&source);
    let sec_p = project::<SECURITY>(&source);
    let registry_p = project::<REGISTRY_OWNER>(&source);
    let store_p = project::<ARTIFACT_STORE>(&source);
    let review_file_p = project::<REVIEW_FILE>(&source);
    let review_data_p = project::<REVIEW_DATA>(&source);
    let review_vm_p = project::<REVIEW_VM>(&source);
    let review_terminal_p = project::<REVIEW_TERMINAL>(&source);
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
        "DB_FILE":FILE,"DB_DATA":DATA,"DB_VM":VM,"DB_TERMINAL":TERMINAL,
        "QA_ENGINEER":QA,"TEST_OWNER":TEST_OWNER,"TEST_ENV":TEST_ENV,"QA_VM":QA_VM,"QA_FILE":QA_FILE,"QA_DATA":QA_DATA,"QA_IO":QA_IO,
        "MASTER_FILE":MASTER_FILE,"MASTER_DATA":MASTER_DATA,"MASTER_VM":MASTER_VM,"MASTER_IO":MASTER_IO,
        "SECURITY_REVIEWER":SECURITY,"REGISTRY_OWNER":REGISTRY_OWNER,"ARTIFACT_STORE":ARTIFACT_STORE,
        "REVIEW_FILE":REVIEW_FILE,"REVIEW_DATA":REVIEW_DATA,"REVIEW_VM":REVIEW_VM,"REVIEW_TERMINAL":REVIEW_TERMINAL},
        "labels":{"Submit":110,"UseBuild":111,"UseStaging":112,"Result":113,"Pull":116,"Scan":117,"Pulled":118,"Scanned":119,"RegistryReport":120,"MigrationReport":121,
            "Integration":<Integration as g::Message>::LOGICAL_LABEL,"Integrated":<Integrated as g::Message>::LOGICAL_LABEL,"E2e":<E2e as g::Message>::LOGICAL_LABEL,"E2eTested":<E2eTested as g::Message>::LOGICAL_LABEL,"QaReport":<QaReport as g::Message>::LOGICAL_LABEL},
        "programs":[rows(&master_file_p),rows(&master_data_p),rows(&master_vm_p),rows(&master_io_p),rows(&db_p),rows(&pool_p),rows(&build_p),rows(&stage_p),rows(&file_p),rows(&data_p),rows(&vm_p),rows(&terminal_p),
            rows(&sec_p),rows(&registry_p),rows(&store_p),rows(&review_file_p),rows(&review_data_p),rows(&review_vm_p),rows(&review_terminal_p),
            rows(&owner_p),rows(&qa_p),rows(&test_p),rows(&qa_vm_p),rows(&qa_file_p),rows(&qa_data_p),rows(&qa_io_p)]});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [shell, reviewer_shell, master_shell, qa_shell]) = Bus::open(
        [
            "DB_ADMIN",
            "SECURITY_REVIEWER",
            "BUILD_MASTER",
            "QA_ENGINEER",
        ],
        [
            BUILD_SERVER,
            STAGING_ENV,
            FILE,
            ARTIFACT_STORE,
            REVIEW_FILE,
            MASTER_FILE,
            QA_FILE,
            TEST_ENV,
        ]
        .map(|role| (session, role)),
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
        let reviewer = rv.enter(session, &sec_p)?;
        let mut registry = rv.enter(session, &registry_p)?;
        let mut asset = rv.enter(session, &store_p)?;
        let mut review_data = rv.enter(session, &review_data_p)?;
        let review_file = rv.enter(session, &review_file_p)?;
        let review_vm = rv.enter(session, &review_vm_p)?;
        let mut review_terminal = rv.enter(session, &review_terminal_p)?;
        let mut db = rv.enter(session, &db_p)?;
        let mut pool = rv.enter(session, &pool_p)?;
        let mut build = rv.enter(session, &build_p)?;
        let mut stage = rv.enter(session, &stage_p)?;
        let mut data = rv.enter(session, &data_p)?;
        let file = rv.enter(session, &file_p)?;
        let vm = rv.enter(session, &vm_p)?;
        let mut terminal = rv.enter(session, &terminal_p)?;
        let mut master_data = rv.enter(session, &master_data_p)?;
        let master_file = rv.enter(session, &master_file_p)?;
        let mut master_vm = rv.enter(session, &master_vm_p)?;
        let mut master_io = rv.enter(session, &master_io_p)?;
        let mut qa = rv.enter(session, &qa_p)?;
        let mut test_owner = rv.enter(session, &owner_p)?;
        let mut test_env = rv.enter(session, &test_p)?;
        let qa_vm = rv.enter(session, &qa_vm_p)?;
        let mut qa_data = rv.enter(session, &qa_data_p)?;
        let qa_file = rv.enter(session, &qa_file_p)?;
        let mut qa_io = rv.enter(session, &qa_io_p)?;
        async { localside::file_metadata::run(&mut qa_data, qa_file, files::HARD_QA_SUITES).await };
        async {
            localside::private_io::run(
                &mut qa_io,
                PrivateFs::new(qa_shell, bus, &files::HARD_QA_SUITES),
            )
            .await
        };
        async {
            loop {
                let branch = qa.offer().await?;
                let reply = match branch.label() {
                    label if label == <Integration as g::Message>::LOGICAL_LABEL => {
                        let input =
                            Arguments::from_bytes(branch.recv::<Integration>().await?.as_bytes())?;
                        let mut env = qa.recv::<Loan<TEST_ENV>>().await?;
                        qa.send::<Integration>(&input).await?;
                        let request = env.recv::<Integration>().await?;
                        if request.as_bytes() != input.as_bytes() {
                            return Err(ShellError::message(
                                "integration suite differs from its file request",
                            ));
                        }
                        let result = crate::imp::json::encode(&effects.apply(request).await?)?;
                        env.send::<Integrated>(&result.as_slice()).await?;
                        qa.send::<Loan<TEST_ENV>>(env).await?;
                        result
                    }
                    label if label == <E2e as g::Message>::LOGICAL_LABEL => {
                        let input = Arguments::from_bytes(branch.recv::<E2e>().await?.as_bytes())?;
                        let mut env = qa.recv::<Loan<TEST_ENV>>().await?;
                        qa.send::<E2e>(&input).await?;
                        let request = env.recv::<E2e>().await?;
                        if request.as_bytes() != input.as_bytes() {
                            return Err(ShellError::message(
                                "end-to-end suite differs from its file request",
                            ));
                        }
                        let result = crate::imp::json::encode(&effects.apply(request).await?)?;
                        env.send::<E2eTested>(&result.as_slice()).await?;
                        qa.send::<Loan<TEST_ENV>>(env).await?;
                        result
                    }
                    label if label == <Exit as g::Message>::LOGICAL_LABEL => {
                        let status = branch.recv::<Exit>().await?;
                        qa.send::<Exit>(&status).await?;
                        qa.send::<QaReport>(&&[][..]).await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected QA operation {label}"
                        )));
                    }
                };
                qa.send::<QaReport>(&reply.as_slice()).await?;
            }
            Ok::<(), ShellError>(())
        };
        let inlet = test_owner.recv::<Loan<QA_FILE>>().await?;
        async {
            loop {
                let next = test_owner.offer().await?;
                if next.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    next.recv::<Exit>().await?;
                    break;
                }
                next.send::<Loan<TEST_ENV>>(test_env).await?;
                test_env = test_owner.recv::<Loan<TEST_ENV>>().await?;
            }
            Ok::<(), ShellError>(())
        };
        async {
            let mut integration = vec![0; GUEST_MEMORY_BYTES];
            let mut integrated = vec![0; GUEST_MEMORY_BYTES];
            let mut e2e = vec![0; GUEST_MEMORY_BYTES];
            let mut tested = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::HARD_QA_SUITES[0], inlet)
                .write_as::<Integration>(&mut integration)
                .read_as::<Integrated>(&mut integrated)
                .file(files::HARD_QA_SUITES[1])?
                .write_as::<E2e>(&mut e2e)
                .read_as::<E2eTested>(&mut tested);
            let mounts = ChoreoFsFiles::new(qa_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut file = file.into_endpoint();
            file.send::<FileExit>(&status).await?;
            file.send::<Exit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async {
            localside::file_metadata::run(&mut master_data, master_file, files::MASTER_REPORTS)
                .await
        };
        async {
            localside::private_io::run(
                &mut master_io,
                PrivateFs::new(master_shell, bus, &files::MASTER_REPORTS),
            )
            .await
        };
        let report_inlet = master_vm.recv::<Loan<MASTER_FILE>>().await?;
        async {
            let mut reports = vec![0; GUEST_MEMORY_BYTES];
            let mut migrations = vec![0; GUEST_MEMORY_BYTES];
            let mut suites = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::MASTER_REPORTS[0], report_inlet)
                .read_as::<RegistryReport>(&mut reports)
                .file(files::MASTER_REPORTS[1])?
                .read_as::<MigrationReport>(&mut migrations)
                .file(files::MASTER_REPORTS[2])?
                .read_as::<QaReport>(&mut suites);
            let mounts = ChoreoFsFiles::new(master_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            file.into_endpoint().send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async { localside::file_metadata::run(&mut data, file, files::DB).await };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files::DB)).await
        };
        async {
            localside::file_metadata::run(&mut review_data, review_file, files::SECURITY).await
        };
        async {
            localside::private_io::run(
                &mut review_terminal,
                PrivateFs::new(reviewer_shell, bus, &files::SECURITY),
            )
            .await
        };
        let review_inlet = registry.recv::<Loan<REVIEW_FILE>>().await?;
        async {
            let mut pull = vec![0; GUEST_MEMORY_BYTES];
            let mut pulled = vec![0; GUEST_MEMORY_BYTES];
            let mut scan = vec![0; GUEST_MEMORY_BYTES];
            let mut scanned = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::SECURITY[0], review_inlet)
                .write_as::<Pull>(&mut pull)
                .read_as::<Pulled>(&mut pulled)
                .file(files::SECURITY[1])?
                .write_as::<Scan>(&mut scan)
                .read_as::<Scanned>(&mut scanned);
            let mounts = ChoreoFsFiles::new(review_vm).file(file)?;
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
                let next = registry.offer().await?;
                if next.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    next.recv::<Exit>().await?;
                    break;
                }
                next.send::<RegistryLoan>(asset).await?;
                asset = registry.recv::<RegistryLoan>().await?;
            }
            Ok::<(), ShellError>(())
        };
        async { security_reviewer(reviewer, &effects).await };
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
                    db.send::<MigrationReport>(&&[][..]).await?;
                    break;
                }
                let arguments =
                    Arguments::<MIGRATION>::from_bytes(next.recv::<Submit>().await?.as_bytes())?;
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
                if build_request.as_bytes() != arguments.as_bytes()
                    || stage_request.as_bytes() != arguments.as_bytes()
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
                db.send::<MigrationReport>(&result.as_slice()).await?;
            }
            Ok::<(), ShellError>(())
        };
        Ok::<(), ShellError>(())
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(bus, result, Some("16H pipeline")).await
}

#[cfg(test)]
mod tests;
