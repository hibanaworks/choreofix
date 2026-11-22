//! Each worker has direct ChoreoFS requests on two distinct workstations.
use super::manufacturing_rework::{global::*, localside};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::{bus::Bus, private_fs::PrivateFs},
    localside::{file_metadata, private_io},
};
use hibana::{
    Endpoint, g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{FdBinding, FdReadRow, FdWriteRow},
};
use serde_json::json;

const A_VM: u8 = 9;
const B_VM: u8 = 10;
const C_VM: u8 = 11;
const A_TERM: u8 = 12;
const B_TERM: u8 = 13;
const C_TERM: u8 = 14;
const INSPECTOR_VM: u8 = 18;
const PARTS_FILES: u8 = 51;
const INSPECTOR_TERM: u8 = 19;
const INSPECTOR_FILES: u8 = 20;
const DISPATCHER_VM: u8 = 21;
const DISPATCHER_TERM: u8 = 22;
const DISPATCHER_FILES: u8 = 23;

const fn readable(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::readable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    )
}
const fn inspect(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::writable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 64),
        FdBinding::write(FdWriteRow::Object),
    )
}
const INSPECTION_FILES: [ChoreoFsObject<'static>; 13] = [
    readable(b"service/parts/alpha_job_a", 4),
    readable(b"service/parts/beta_job_b", 5),
    readable(b"service/parts/gamma_job_c", 6),
    inspect(b"service/inspect_quality/alpha_job_a", 7),
    inspect(b"service/inspect_quality/beta_job_b", 8),
    inspect(b"service/inspect_quality/gamma_job_c", 9),
    readable(b"service/inspection_result", 10),
    readable(b"service/parts/beta_job_a", 11),
    readable(b"service/parts/gamma_job_b", 12),
    readable(b"service/parts/alpha_job_c", 13),
    inspect(b"service/inspect_quality/beta_job_a", 14),
    inspect(b"service/inspect_quality/gamma_job_b", 15),
    inspect(b"service/inspect_quality/alpha_job_c", 16),
];

const fn request_reply(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::read_write(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 66),
        b"",
        FdBinding {
            read: Some(FdReadRow::Base),
            write: Some(FdWriteRow::Object),
            readdir: None,
        },
    )
}
const JOB: ChoreoFsObject<'static> = request_reply(b"service/do_job", 4);
const WORKSTATION_FILES: [ChoreoFsObject<'static>; 2] = [JOB, readable(b"service/job_update", 5)];
const OTHER_JOB: ChoreoFsObject<'static> = request_reply(b"service/do_job_at_other_station", 6);
const OTHER_UPDATE: ChoreoFsObject = readable(b"service/other_job_update", 7);
const WORKER_FILES: [ChoreoFsObject<'static>; 4] =
    [JOB, WORKSTATION_FILES[1], OTHER_JOB, OTHER_UPDATE];
const ORDERS: [ChoreoFsObject<'static>; 12] = [
    readable(b"service/failed/alpha_job_a", 4),
    readable(b"service/failed/beta_job_b", 5),
    readable(b"service/failed/gamma_job_c", 6),
    readable(b"service/failed/beta_job_a", 7),
    readable(b"service/failed/gamma_job_b", 8),
    readable(b"service/failed/alpha_job_c", 9),
    request_reply(b"service/dispatch_rework/alpha_job_a", 10),
    request_reply(b"service/dispatch_rework/beta_job_b", 11),
    request_reply(b"service/dispatch_rework/gamma_job_c", 12),
    request_reply(b"service/dispatch_rework/beta_job_a", 13),
    request_reply(b"service/dispatch_rework/gamma_job_b", 14),
    request_reply(b"service/dispatch_rework/alpha_job_c", 15),
];

fn shell_io<const VM: u8, const STATION: u8, const FILES: u8, const TERM: u8>() -> impl Projectable
{
    g::par(
        g::seq(
            file_metadata::<STATION, FILES>().roll(),
            g::send::<STATION, FILES, FileExit>(),
        ),
        g::seq(private_io::<VM, TERM>(), g::send::<VM, TERM, Exit>()),
    )
}

#[hibana_runtime::scope]
async fn worker_shell<
    const WORKER: u8,
    const VM: u8,
    const STATION: u8,
    const OTHER: u8,
    const JOB_ID: u8,
>(
    vm: Endpoint<VM>,
    (station, other): (Endpoint<STATION>, Endpoint<OTHER>),
    module: &[u8],
) -> ShellResult<()> {
    let mut request = vec![0; GUEST_MEMORY_BYTES];
    let mut result = vec![0; GUEST_MEMORY_BYTES];
    let mut update = vec![0; GUEST_MEMORY_BYTES];
    let file = ChoreoFsFile::new(JOB, station)
        .write_as::<StationJob<WORKER>>(&mut request)
        .read_as::<JobResult>(&mut result)
        .file(WORKSTATION_FILES[1])?
        .read_as::<JobUpdate>(&mut update);
    let mut other_request = vec![0; GUEST_MEMORY_BYTES];
    let mut other_result = vec![0; GUEST_MEMORY_BYTES];
    let mut other_update = vec![0; GUEST_MEMORY_BYTES];
    let files = ChoreoFsFiles::new(vm).file(file)?.file(
        ChoreoFsFile::new(OTHER_JOB, other)
            .write_as::<StationJob<JOB_ID>>(&mut other_request)
            .read_as::<JobResult>(&mut other_result)
            .file(OTHER_UPDATE)?
            .read_as::<JobUpdate>(&mut other_update),
    )?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
    let guest = storage.init(module, GuestMemory::new(&mut memory), files)?;
    let (exit, files) = guest.run().await?;
    let status = exit.status() as i32;
    let (mut vm, (file, (other, ()))) = files.into_parts();
    async {
        other.into_endpoint().send::<FileExit>(&status).await?;
    };
    async {
        file.into_endpoint().send::<FileExit>(&status).await?;
    };
    vm.send::<Exit>(&status).await?;
    Ok(())
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    let io = g::par(
        shell_io::<A_VM, ALPHA, A_FILES, A_TERM>(),
        g::par(
            shell_io::<B_VM, BETA, B_FILES, B_TERM>(),
            shell_io::<C_VM, GAMMA, C_FILES, C_TERM>(),
        ),
    );
    let metadata = g::par(
        g::seq(
            file_metadata::<ALPHA_C, ALPHA_C_FILES>().roll(),
            g::send::<ALPHA_C, ALPHA_C_FILES, FileExit>(),
        ),
        g::par(
            g::seq(
                file_metadata::<BETA_A, BETA_A_FILES>().roll(),
                g::send::<BETA_A, BETA_A_FILES, FileExit>(),
            ),
            g::seq(
                file_metadata::<GAMMA_B, GAMMA_B_FILES>().roll(),
                g::send::<GAMMA_B, GAMMA_B_FILES, FileExit>(),
            ),
        ),
    );
    let bootstrap = g::par(
        workstation_files(),
        g::par(
            g::seq(
                g::seq(
                    g::send::<PARTS_FILES, INSPECTOR_FILES, Loan<PARTS>>(),
                    g::send::<INSPECTOR_FILES, INSPECTOR_VM, Loan<BENCH>>(),
                ),
                g::send::<INSPECTOR_FILES, INSPECTOR_VM, Loan<INSPECTOR>>(),
            ),
            g::send::<DISPATCHER_FILES, DISPATCHER_VM, Loan<DISPATCHER>>(),
        ),
    );
    let files = g::par(
        g::par(
            g::par(io, metadata),
            g::seq(
                file_metadata::<PARTS, PARTS_FILES>().roll(),
                g::send::<PARTS, PARTS_FILES, FileExit>(),
            ),
        ),
        g::par(
            g::par(
                g::seq(
                    file_metadata::<INSPECTOR, INSPECTOR_FILES>().roll(),
                    g::send::<BENCH, INSPECTOR_FILES, FileExit>(),
                ),
                g::seq(
                    private_io::<INSPECTOR_VM, INSPECTOR_TERM>(),
                    g::send::<INSPECTOR_VM, INSPECTOR_TERM, Exit>(),
                ),
            ),
            shell_io::<DISPATCHER_VM, DISPATCHER, DISPATCHER_FILES, DISPATCHER_TERM>(),
        ),
    );
    let files_closed = g::seq(
        files,
        g::seq(
            g::par(
                g::send::<ALPHA_C_FILES, DEPOT, StationClosed<ALPHA_DRIVE>>(),
                g::par(
                    g::send::<BETA_A_FILES, DEPOT, StationClosed<BETA_DRIVE>>(),
                    g::send::<GAMMA_B_FILES, DEPOT, StationClosed<GAMMA_DRIVE>>(),
                ),
            ),
            g::send::<DEPOT, CABINET, FileExit>(),
        ),
    );
    let global = g::seq(
        bootstrap,
        g::par(
            source(),
            g::seq(
                files_closed,
                g::par(
                    g::seq(
                        g::send::<DEPOT, ALPHA_DRIVE, StationClosed<ALPHA_DRIVE>>(),
                        g::send::<ALPHA_DRIVE, ALPHA_OWNER, FileExit>(),
                    ),
                    g::par(
                        g::seq(
                            g::send::<DEPOT, BETA_DRIVE, StationClosed<BETA_DRIVE>>(),
                            g::send::<BETA_DRIVE, BETA_OWNER, FileExit>(),
                        ),
                        g::seq(
                            g::send::<DEPOT, GAMMA_DRIVE, StationClosed<GAMMA_DRIVE>>(),
                            g::send::<GAMMA_DRIVE, GAMMA_OWNER, FileExit>(),
                        ),
                    ),
                ),
            ),
        ),
    );
    let cabinet = project::<CABINET>(&global);
    let inspector = project::<INSPECTOR>(&global);
    let bench = project::<BENCH>(&global);
    let parts = project::<PARTS>(&global);
    let order_alpha_job_a = project::<ORDER_ALPHA_JOB_A>(&global);
    let order_beta_job_b = project::<ORDER_BETA_JOB_B>(&global);
    let order_gamma_job_c = project::<ORDER_GAMMA_JOB_C>(&global);
    let order_beta_job_a = project::<ORDER_BETA_JOB_A>(&global);
    let order_gamma_job_b = project::<ORDER_GAMMA_JOB_B>(&global);
    let order_alpha_job_c = project::<ORDER_ALPHA_JOB_C>(&global);
    let parts_files = project::<PARTS_FILES>(&global);
    let gauge = project::<GAUGE>(&global);
    let readout = project::<READOUT>(&global);
    let dispatcher = project::<DISPATCHER>(&global);
    let dispatcher_vm = project::<DISPATCHER_VM>(&global);
    let dispatcher_files = project::<DISPATCHER_FILES>(&global);
    let dispatcher_term = project::<DISPATCHER_TERM>(&global);
    let inspector_vm = project::<INSPECTOR_VM>(&global);
    let inspector_files = project::<INSPECTOR_FILES>(&global);
    let inspector_term = project::<INSPECTOR_TERM>(&global);
    let worker_a = project::<WORKER_A>(&global);
    let worker_b = project::<WORKER_B>(&global);
    let worker_c = project::<WORKER_C>(&global);
    let depot = project::<DEPOT>(&global);
    let tool_0 = project::<TOOL_0>(&global);
    let tool_1 = project::<TOOL_1>(&global);
    let alpha = project::<ALPHA>(&global);
    let beta = project::<BETA>(&global);
    let gamma = project::<GAMMA>(&global);
    let a_vm = project::<A_VM>(&global);
    let b_vm = project::<B_VM>(&global);
    let c_vm = project::<C_VM>(&global);
    let a_term = project::<A_TERM>(&global);
    let b_term = project::<B_TERM>(&global);
    let c_term = project::<C_TERM>(&global);
    let a_files = project::<A_FILES>(&global);
    let b_files = project::<B_FILES>(&global);
    let c_files = project::<C_FILES>(&global);
    let alpha_machine = project::<ALPHA_MACHINE>(&global);
    let alpha_drive = project::<ALPHA_DRIVE>(&global);
    let alpha_owner = project::<ALPHA_OWNER>(&global);
    let alpha_service = project::<ALPHA_SERVICE>(&global);
    let alpha_c = project::<ALPHA_C>(&global);
    let alpha_c_files = project::<ALPHA_C_FILES>(&global);
    let beta_machine = project::<BETA_MACHINE>(&global);
    let beta_drive = project::<BETA_DRIVE>(&global);
    let beta_owner = project::<BETA_OWNER>(&global);
    let beta_service = project::<BETA_SERVICE>(&global);
    let beta_a = project::<BETA_A>(&global);
    let beta_a_files = project::<BETA_A_FILES>(&global);
    let gamma_machine = project::<GAMMA_MACHINE>(&global);
    let gamma_drive = project::<GAMMA_DRIVE>(&global);
    let gamma_owner = project::<GAMMA_OWNER>(&global);
    let gamma_service = project::<GAMMA_SERVICE>(&global);
    let gamma_b = project::<GAMMA_B>(&global);
    let gamma_b_files = project::<GAMMA_B_FILES>(&global);
    let roles = [
        ("BENCH", BENCH),
        ("PARTS", PARTS),
        ("ORDER_ALPHA_JOB_A", ORDER_ALPHA_JOB_A),
        ("ORDER_BETA_JOB_B", ORDER_BETA_JOB_B),
        ("ORDER_GAMMA_JOB_C", ORDER_GAMMA_JOB_C),
        ("ORDER_BETA_JOB_A", ORDER_BETA_JOB_A),
        ("ORDER_GAMMA_JOB_B", ORDER_GAMMA_JOB_B),
        ("ORDER_ALPHA_JOB_C", ORDER_ALPHA_JOB_C),
        ("PARTS_FILES", PARTS_FILES),
        ("GAUGE", GAUGE),
        ("READOUT", READOUT),
        ("ALPHA_MACHINE", ALPHA_MACHINE),
        ("ALPHA_OWNER", ALPHA_OWNER),
        ("ALPHA_DRIVE", ALPHA_DRIVE),
        ("ALPHA_SERVICE", ALPHA_SERVICE),
        ("ALPHA_C", ALPHA_C),
        ("ALPHA_C_FILES", ALPHA_C_FILES),
        ("BETA_MACHINE", BETA_MACHINE),
        ("BETA_OWNER", BETA_OWNER),
        ("BETA_DRIVE", BETA_DRIVE),
        ("BETA_SERVICE", BETA_SERVICE),
        ("BETA_A", BETA_A),
        ("BETA_A_FILES", BETA_A_FILES),
        ("GAMMA_MACHINE", GAMMA_MACHINE),
        ("GAMMA_OWNER", GAMMA_OWNER),
        ("GAMMA_DRIVE", GAMMA_DRIVE),
        ("GAMMA_SERVICE", GAMMA_SERVICE),
        ("GAMMA_B", GAMMA_B),
        ("GAMMA_B_FILES", GAMMA_B_FILES),
        ("DISPATCHER", DISPATCHER),
        ("DISPATCHER_VM", DISPATCHER_VM),
        ("DISPATCHER_FILES", DISPATCHER_FILES),
        ("DISPATCHER_TERM", DISPATCHER_TERM),
        ("INSPECTOR", INSPECTOR),
        ("INSPECTOR_VM", INSPECTOR_VM),
        ("INSPECTOR_FILES", INSPECTOR_FILES),
        ("INSPECTOR_TERM", INSPECTOR_TERM),
        ("WORKER_A", WORKER_A),
        ("WORKER_B", WORKER_B),
        ("WORKER_C", WORKER_C),
        ("DEPOT", DEPOT),
        ("CABINET", CABINET),
        ("TOOL_0", TOOL_0),
        ("TOOL_1", TOOL_1),
        ("ALPHA", ALPHA),
        ("BETA", BETA),
        ("GAMMA", GAMMA),
        ("A_VM", A_VM),
        ("B_VM", B_VM),
        ("C_VM", C_VM),
        ("A_TERM", A_TERM),
        ("B_TERM", B_TERM),
        ("C_TERM", C_TERM),
        ("A_FILES", A_FILES),
        ("B_FILES", B_FILES),
        ("C_FILES", C_FILES),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let programs = vec![
        rows(&bench),
        rows(&parts),
        rows(&order_alpha_job_a),
        rows(&order_beta_job_b),
        rows(&order_gamma_job_c),
        rows(&order_beta_job_a),
        rows(&order_gamma_job_b),
        rows(&order_alpha_job_c),
        rows(&parts_files),
        rows(&gauge),
        rows(&readout),
        rows(&alpha_machine),
        rows(&alpha_owner),
        rows(&alpha_service),
        rows(&alpha_drive),
        rows(&alpha_c),
        rows(&alpha_c_files),
        rows(&beta_machine),
        rows(&beta_owner),
        rows(&beta_service),
        rows(&beta_drive),
        rows(&beta_a),
        rows(&beta_a_files),
        rows(&gamma_machine),
        rows(&gamma_owner),
        rows(&gamma_service),
        rows(&gamma_drive),
        rows(&gamma_b),
        rows(&gamma_b_files),
        rows(&dispatcher),
        rows(&dispatcher_vm),
        rows(&dispatcher_files),
        rows(&dispatcher_term),
        rows(&inspector),
        rows(&inspector_vm),
        rows(&inspector_files),
        rows(&inspector_term),
        rows(&worker_a),
        rows(&worker_b),
        rows(&worker_c),
        rows(&depot),
        rows(&cabinet),
        rows(&tool_0),
        rows(&tool_1),
        rows(&alpha),
        rows(&beta),
        rows(&gamma),
        rows(&a_vm),
        rows(&b_vm),
        rows(&c_vm),
        rows(&a_term),
        rows(&b_term),
        rows(&c_term),
        rows(&a_files),
        rows(&b_files),
        rows(&c_files),
    ];
    let projection = json!({
        "type": "compiled_projection", "format_version": 1, "task": "11M",
        "scope": "six jobs on shared workstations and one inspection gauge, with repeat manufacture after a measured rejection and dispatch", "session": SESSION,
        "roles": roles,
        "programs": programs,
    });
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            terminal_a,
            terminal_b,
            terminal_c,
            terminal_inspector,
            terminal_dispatcher,
        ],
    ) = Bus::open(
        [
            "WORKER_A",
            "WORKER_B",
            "WORKER_C",
            "INSPECTOR",
            "DISPATCHER",
        ],
        [
            (session, ORDER_ALPHA_JOB_A),
            (session, ORDER_BETA_JOB_B),
            (session, ORDER_GAMMA_JOB_C),
            (session, ORDER_BETA_JOB_A),
            (session, ORDER_GAMMA_JOB_B),
            (session, ORDER_ALPHA_JOB_C),
            (session, ALPHA_C),
            (session, ALPHA_DRIVE),
            (session, ALPHA_SERVICE),
            (session, ALPHA_MACHINE),
            (session, BETA_A),
            (session, BETA_DRIVE),
            (session, BETA_SERVICE),
            (session, BETA_MACHINE),
            (session, GAMMA_B),
            (session, GAMMA_DRIVE),
            (session, GAMMA_SERVICE),
            (session, GAMMA_MACHINE),
            (session, TOOL_0),
            (session, TOOL_1),
            (session, ALPHA),
            (session, BETA),
            (session, GAMMA),
            (session, INSPECTOR),
            (session, GAUGE),
            (session, BENCH),
            (session, PARTS),
            (session, DISPATCHER),
        ],
    );
    let (bus, simulator) = connection.split();
    bus.projected(projection);
    let capture = |row| bus.capture(row);
    let mut slab = vec![0; 2 * 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&capture);
    let observations = rv.tap();
    let trial = async {
        let mut inspector_files = rv.enter(session, &inspector_files)?;
        let bench = rv.enter(session, &bench)?;
        let mut parts_files = rv.enter(session, &parts_files)?;
        let parts = rv.enter(session, &parts)?;
        async {
            file_metadata::run(
                &mut parts_files,
                parts,
                [7, 8, 9].map(|i| INSPECTION_FILES[i]),
            )
            .await?;
        };
        let part_inbox = inspector_files.recv::<Loan<PARTS>>().await?;
        let readout = rv.enter(session, &readout)?;
        let gauge = rv.enter(session, &gauge)?;
        async {
            localside::inspection::readout(readout, gauge, &simulator).await?;
        };
        let mut dispatcher_files = rv.enter(session, &dispatcher_files)?;
        let dispatcher = rv.enter(session, &dispatcher)?;
        let mut dispatcher_vm = rv.enter(session, &dispatcher_vm)?;
        let mut dispatcher_term = rv.enter(session, &dispatcher_term)?;
        async {
            file_metadata::run(&mut dispatcher_files, dispatcher, ORDERS).await?;
        };
        async {
            private_io::run(
                &mut dispatcher_term,
                PrivateFs::new(terminal_dispatcher, bus, &ORDERS),
            )
            .await?;
        };
        async {
            let endpoint = dispatcher_vm.recv::<Loan<DISPATCHER>>().await?;
            let [
                mut failed_a,
                mut failed_b,
                mut failed_c,
                mut failed_ba,
                mut failed_gb,
                mut failed_ac,
            ] = [(); 6].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let [
                mut request_a,
                mut request_b,
                mut request_c,
                mut request_ba,
                mut request_gb,
                mut request_ac,
            ] = [(); 6].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let [
                mut order_a,
                mut order_b,
                mut order_c,
                mut order_ba,
                mut order_gb,
                mut order_ac,
            ] = [(); 6].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let orders = ChoreoFsFile::new(ORDERS[0], endpoint)
                .read_as::<FailureStream<WORKER_A>>(&mut failed_a)
                .file(ORDERS[1])?
                .read_as::<FailureStream<WORKER_B>>(&mut failed_b)
                .file(ORDERS[2])?
                .read_as::<FailureStream<WORKER_C>>(&mut failed_c)
                .file(ORDERS[3])?
                .read_as::<FailureStream<BETA_JOB_A>>(&mut failed_ba)
                .file(ORDERS[4])?
                .read_as::<FailureStream<GAMMA_JOB_B>>(&mut failed_gb)
                .file(ORDERS[5])?
                .read_as::<FailureStream<ALPHA_JOB_C>>(&mut failed_ac)
                .file(ORDERS[6])?
                .write_as::<DispatchRequest<WORKER_A>>(&mut request_a)
                .read_as::<WorkOrder<WORKER_A>>(&mut order_a)
                .file(ORDERS[7])?
                .write_as::<DispatchRequest<WORKER_B>>(&mut request_b)
                .read_as::<WorkOrder<WORKER_B>>(&mut order_b)
                .file(ORDERS[8])?
                .write_as::<DispatchRequest<WORKER_C>>(&mut request_c)
                .read_as::<WorkOrder<WORKER_C>>(&mut order_c)
                .file(ORDERS[9])?
                .write_as::<DispatchRequest<BETA_JOB_A>>(&mut request_ba)
                .read_as::<WorkOrder<BETA_JOB_A>>(&mut order_ba)
                .file(ORDERS[10])?
                .write_as::<DispatchRequest<GAMMA_JOB_B>>(&mut request_gb)
                .read_as::<WorkOrder<GAMMA_JOB_B>>(&mut order_gb)
                .file(ORDERS[11])?
                .write_as::<DispatchRequest<ALPHA_JOB_C>>(&mut request_ac)
                .read_as::<WorkOrder<ALPHA_JOB_C>>(&mut order_ac);
            let files = ChoreoFsFiles::new(dispatcher_vm).file(orders)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), files)?;
            let (exit, files) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (orders, ())) = files.into_parts();
            async {
                orders.into_endpoint().send::<FileExit>(&status).await?;
            };
            vm.send::<Exit>(&status).await?;
            Ok(())
        };
        let inspector = rv.enter(session, &inspector)?;
        let mut inspector_vm = rv.enter(session, &inspector_vm)?;
        let mut inspector_term = rv.enter(session, &inspector_term)?;
        async {
            inspector_files.send::<Loan<BENCH>>(bench).await?;
            file_metadata::run(
                &mut inspector_files,
                inspector,
                [0, 1, 2, 3, 4, 5, 6, 10, 11, 12].map(|i| INSPECTION_FILES[i]),
            )
            .await?;
        };
        async {
            private_io::run(
                &mut inspector_term,
                PrivateFs::new(terminal_inspector, bus, &INSPECTION_FILES),
            )
            .await?;
        };
        async {
            let mut bench = inspector_vm.recv::<Loan<BENCH>>().await?;
            async {
                let status = localside::inspection::bench(&mut bench).await?;
                bench.send::<FileExit>(&status).await?;
            };
            let inbox = inspector_vm.recv::<Loan<INSPECTOR>>().await?;
            let [mut alpha, mut beta, mut gamma] = [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let [mut check_a, mut check_b, mut check_c, mut verdict] =
                [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let [mut beta_a, mut gamma_b, mut alpha_c] =
                [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let [mut check_ba, mut check_gb, mut check_ac] =
                [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let parts = ChoreoFsFile::new(INSPECTION_FILES[7], part_inbox)
                .read_as::<FinishedPart<BETA_JOB_A>>(&mut beta_a)
                .file(INSPECTION_FILES[8])?
                .read_as::<FinishedPart<GAMMA_JOB_B>>(&mut gamma_b)
                .file(INSPECTION_FILES[9])?
                .read_as::<FinishedPart<ALPHA_JOB_C>>(&mut alpha_c);
            let inspection = ChoreoFsFile::new(INSPECTION_FILES[0], inbox)
                .read_as::<FinishedPart<WORKER_A>>(&mut alpha)
                .file(INSPECTION_FILES[1])?
                .read_as::<FinishedPart<WORKER_B>>(&mut beta)
                .file(INSPECTION_FILES[2])?
                .read_as::<FinishedPart<WORKER_C>>(&mut gamma)
                .file(INSPECTION_FILES[3])?
                .write_as::<CheckPart<WORKER_A>>(&mut check_a)
                .file(INSPECTION_FILES[4])?
                .write_as::<CheckPart<WORKER_B>>(&mut check_b)
                .file(INSPECTION_FILES[5])?
                .write_as::<CheckPart<WORKER_C>>(&mut check_c)
                .file(INSPECTION_FILES[6])?
                .read_as::<InspectionResult>(&mut verdict)
                .file(INSPECTION_FILES[10])?
                .write_as::<CheckPart<BETA_JOB_A>>(&mut check_ba)
                .file(INSPECTION_FILES[11])?
                .write_as::<CheckPart<GAMMA_JOB_B>>(&mut check_gb)
                .file(INSPECTION_FILES[12])?
                .write_as::<CheckPart<ALPHA_JOB_C>>(&mut check_ac);
            let files = ChoreoFsFiles::new(inspector_vm)
                .file(parts)?
                .file(inspection)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), files)?;
            let (exit, files) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (inspection, (parts, ()))) = files.into_parts();
            async {
                inspection.into_endpoint().send::<FileExit>(&status).await?;
            };
            async {
                parts.into_endpoint().send::<FileExit>(&status).await?;
            };
            vm.send::<Exit>(&status).await?;
            Ok(())
        };
        let mut cabinet = rv.enter(session, &cabinet)?;
        async {
            localside::tool_depot::run(&mut cabinet).await?;
        };
        let mut depot = rv.enter(session, &depot)?;
        let tool_0 = rv.enter(session, &tool_0)?;
        let tool_1 = rv.enter(session, &tool_1)?;
        let mut a_files = rv.enter(session, &a_files)?;
        let mut b_files = rv.enter(session, &b_files)?;
        let mut c_files = rv.enter(session, &c_files)?;
        let a_vm = rv.enter(session, &a_vm)?;
        let b_vm = rv.enter(session, &b_vm)?;
        let c_vm = rv.enter(session, &c_vm)?;
        let alpha = rv.enter(session, &alpha)?;
        let beta = rv.enter(session, &beta)?;
        let gamma = rv.enter(session, &gamma)?;
        let mut worker_a = rv.enter(session, &worker_a)?;
        let mut worker_b = rv.enter(session, &worker_b)?;
        let mut worker_c = rv.enter(session, &worker_c)?;
        let mut a_term = rv.enter(session, &a_term)?;
        let mut b_term = rv.enter(session, &b_term)?;
        let mut c_term = rv.enter(session, &c_term)?;
        let mut alpha_owner = rv.enter(session, &alpha_owner)?;
        let alpha_drive = rv.enter(session, &alpha_drive)?;
        let alpha_service = rv.enter(session, &alpha_service)?;
        let alpha_machine = rv.enter(session, &alpha_machine)?;
        let mut alpha_c_files = rv.enter(session, &alpha_c_files)?;
        let alpha_c = rv.enter(session, &alpha_c)?;
        async {
            file_metadata::run(&mut alpha_c_files, alpha_c, [OTHER_JOB, OTHER_UPDATE]).await?;
            alpha_c_files.send::<StationClosed<ALPHA_DRIVE>>(&0).await?;
        };
        let mut beta_owner = rv.enter(session, &beta_owner)?;
        let beta_drive = rv.enter(session, &beta_drive)?;
        let beta_service = rv.enter(session, &beta_service)?;
        let beta_machine = rv.enter(session, &beta_machine)?;
        let mut beta_a_files = rv.enter(session, &beta_a_files)?;
        let beta_a = rv.enter(session, &beta_a)?;
        async {
            file_metadata::run(&mut beta_a_files, beta_a, [OTHER_JOB, OTHER_UPDATE]).await?;
            beta_a_files.send::<StationClosed<BETA_DRIVE>>(&0).await?;
        };
        let mut gamma_owner = rv.enter(session, &gamma_owner)?;
        let gamma_drive = rv.enter(session, &gamma_drive)?;
        let gamma_service = rv.enter(session, &gamma_service)?;
        let gamma_machine = rv.enter(session, &gamma_machine)?;
        let mut gamma_b_files = rv.enter(session, &gamma_b_files)?;
        let gamma_b = rv.enter(session, &gamma_b)?;
        async {
            file_metadata::run(&mut gamma_b_files, gamma_b, [OTHER_JOB, OTHER_UPDATE]).await?;
            gamma_b_files.send::<StationClosed<GAMMA_DRIVE>>(&0).await?;
        };
        async {
            file_metadata::run(&mut a_files, alpha, WORKSTATION_FILES).await?;
        };
        async {
            file_metadata::run(&mut b_files, beta, WORKSTATION_FILES).await?;
        };
        async {
            file_metadata::run(&mut c_files, gamma, WORKSTATION_FILES).await?;
        };
        let (
            (alpha_a_file, alpha_c_file),
            (beta_b_file, beta_a_file),
            (gamma_c_file, gamma_b_file),
        ) = async {
            async {
                let [mut primary, mut other, mut operator, mut drive] = alpha_owner.par()?;
                let (first, second, (), ()) = async {
                    async { primary.recv::<Loan<ALPHA>>().await };
                    async { other.recv::<Loan<ALPHA_C>>().await };
                    async { operator.send::<Loan<ALPHA_SERVICE>>(alpha_service).await };
                    async { drive.send::<Loan<ALPHA_DRIVE>>(alpha_drive).await };
                }
                .await?;
                Ok::<_, ShellError>((first, second))
            };
            async {
                let [mut primary, mut other, mut operator, mut drive] = beta_owner.par()?;
                let (first, second, (), ()) = async {
                    async { primary.recv::<Loan<BETA>>().await };
                    async { other.recv::<Loan<BETA_A>>().await };
                    async { operator.send::<Loan<BETA_SERVICE>>(beta_service).await };
                    async { drive.send::<Loan<BETA_DRIVE>>(beta_drive).await };
                }
                .await?;
                Ok::<_, ShellError>((first, second))
            };
            async {
                let [mut primary, mut other, mut operator, mut drive] = gamma_owner.par()?;
                let (first, second, (), ()) = async {
                    async { primary.recv::<Loan<GAMMA>>().await };
                    async { other.recv::<Loan<GAMMA_B>>().await };
                    async { operator.send::<Loan<GAMMA_SERVICE>>(gamma_service).await };
                    async { drive.send::<Loan<GAMMA_DRIVE>>(gamma_drive).await };
                }
                .await?;
                Ok::<_, ShellError>((first, second))
            };
        }
        .await?;
        async {
            localside::worker::station::<ALPHA_OWNER, ALPHA_MACHINE, WORKER_A, ALPHA_JOB_C>(
                &mut alpha_owner,
                alpha_machine,
            )
            .await?;
        };
        async {
            localside::worker::station::<BETA_OWNER, BETA_MACHINE, WORKER_B, BETA_JOB_A>(
                &mut beta_owner,
                beta_machine,
            )
            .await?;
        };
        async {
            localside::worker::station::<GAMMA_OWNER, GAMMA_MACHINE, WORKER_C, GAMMA_JOB_B>(
                &mut gamma_owner,
                gamma_machine,
            )
            .await?;
        };
        async {
            let alpha_drive = depot.recv::<Loan<ALPHA_DRIVE>>().await?;
            let beta_drive = depot.recv::<Loan<BETA_DRIVE>>().await?;
            let gamma_drive = depot.recv::<Loan<GAMMA_DRIVE>>().await?;
            depot.send::<SlotLoan<TOOL_0, TOOL_0>>(tool_0).await?;
            depot.send::<SlotLoan<TOOL_1, TOOL_1>>(tool_1).await?;
            async {
                localside::worker::drive::<ALPHA_DRIVE, WORKER_A, ALPHA_JOB_C, 60, 63>(
                    alpha_drive,
                    &simulator,
                )
                .await?;
            };
            async {
                localside::worker::drive::<BETA_DRIVE, WORKER_B, BETA_JOB_A, 61, 64>(
                    beta_drive, &simulator,
                )
                .await?;
            };
            async {
                localside::worker::drive::<GAMMA_DRIVE, WORKER_C, GAMMA_JOB_B, 62, 65>(
                    gamma_drive,
                    &simulator,
                )
                .await?;
            };
            let alpha = depot.recv::<StationClosed<ALPHA_DRIVE>>().await?;
            let beta = depot.recv::<StationClosed<BETA_DRIVE>>().await?;
            let gamma = depot.recv::<StationClosed<GAMMA_DRIVE>>().await?;
            depot.send::<FileExit>(&(alpha | beta | gamma)).await?;
            let _tool0 = depot.recv::<SlotLoan<TOOL_0, TOOL_0>>().await?;
            let _tool1 = depot.recv::<SlotLoan<TOOL_1, TOOL_1>>().await?;
            depot.send::<StationClosed<ALPHA_DRIVE>>(&alpha).await?;
            depot.send::<StationClosed<BETA_DRIVE>>(&beta).await?;
            depot.send::<StationClosed<GAMMA_DRIVE>>(&gamma).await?;
        };
        async {
            let mut service = worker_a.recv::<Loan<ALPHA_SERVICE>>().await?;
            async {
                localside::worker::station_job::<
                    ALPHA_SERVICE,
                    ALPHA_MACHINE,
                    ALPHA_JOB_C,
                    ALPHA_C,
                    ORDER_ALPHA_JOB_C,
                >(
                    &mut service,
                    rv.enter(session, &order_alpha_job_c)?,
                    &simulator,
                )
                .await?;
            };
            localside::worker::station_job::<
                WORKER_A,
                ALPHA_MACHINE,
                WORKER_A,
                ALPHA,
                ORDER_ALPHA_JOB_A,
            >(
                &mut worker_a,
                rv.enter(session, &order_alpha_job_a)?,
                &simulator,
            )
            .await?;
        };
        async {
            worker_shell::<WORKER_A, A_VM, ALPHA, BETA_A, BETA_JOB_A>(
                a_vm,
                (alpha_a_file, beta_a_file),
                &module,
            )
            .await?;
        };
        async {
            private_io::run(&mut a_term, PrivateFs::new(terminal_a, bus, &WORKER_FILES)).await?;
        };
        async {
            let mut service = worker_b.recv::<Loan<BETA_SERVICE>>().await?;
            async {
                localside::worker::station_job::<
                    BETA_SERVICE,
                    BETA_MACHINE,
                    BETA_JOB_A,
                    BETA_A,
                    ORDER_BETA_JOB_A,
                >(
                    &mut service,
                    rv.enter(session, &order_beta_job_a)?,
                    &simulator,
                )
                .await?;
            };
            localside::worker::station_job::<
                WORKER_B,
                BETA_MACHINE,
                WORKER_B,
                BETA,
                ORDER_BETA_JOB_B,
            >(
                &mut worker_b,
                rv.enter(session, &order_beta_job_b)?,
                &simulator,
            )
            .await?;
        };
        async {
            worker_shell::<WORKER_B, B_VM, BETA, GAMMA_B, GAMMA_JOB_B>(
                b_vm,
                (beta_b_file, gamma_b_file),
                &module,
            )
            .await?;
        };
        async {
            private_io::run(&mut b_term, PrivateFs::new(terminal_b, bus, &WORKER_FILES)).await?;
        };
        async {
            let mut service = worker_c.recv::<Loan<GAMMA_SERVICE>>().await?;
            async {
                localside::worker::station_job::<
                    GAMMA_SERVICE,
                    GAMMA_MACHINE,
                    GAMMA_JOB_B,
                    GAMMA_B,
                    ORDER_GAMMA_JOB_B,
                >(
                    &mut service,
                    rv.enter(session, &order_gamma_job_b)?,
                    &simulator,
                )
                .await?;
            };
            localside::worker::station_job::<
                WORKER_C,
                GAMMA_MACHINE,
                WORKER_C,
                GAMMA,
                ORDER_GAMMA_JOB_C,
            >(
                &mut worker_c,
                rv.enter(session, &order_gamma_job_c)?,
                &simulator,
            )
            .await?;
        };
        async {
            worker_shell::<WORKER_C, C_VM, GAMMA, ALPHA_C, ALPHA_JOB_C>(
                c_vm,
                (gamma_c_file, alpha_c_file),
                &module,
            )
            .await?;
        };
        async {
            private_io::run(&mut c_term, PrivateFs::new(terminal_c, bus, &WORKER_FILES)).await?;
        };
        Ok::<(), ShellError>(())
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    bus.checkpoint(SESSION, observations.checkpoint());
    io.finish(bus, result, Some("workstation_tool_jobs")).await
}
