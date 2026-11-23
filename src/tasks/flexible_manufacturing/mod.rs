use crate::{imp, shell};
mod global;
mod inspection;
mod packing;
use packing::{BATCHES, PACKAGER, PACKAGER_TERM, SHIPPING};
mod plant;
use global::*;
use hibana::{
    Endpoint,
    g::Message,
    runtime::{SessionKitStorage, ids::SessionId, program::project, wire::ReceivedPayload},
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet},
    protocol,
};
use inspection::{BENCH, CutResult, INSPECTOR, INSPECTOR_TERM, PARTS, Recorded, Retire};
use plant::*;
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
async fn worker<
    'r,
    const WORKER: u8,
    const TERM: u8,
    const REQUEST: u8,
    const DATA: u8,
    const FIRST: u8,
    const SECOND: u8,
    const FIXED: u8,
    const END_FIRST: u8,
    const END_SECOND: u8,
    const END_FIXED: u8,
>(
    (mut worker, mut worker_io, mut worker_data): (
        Endpoint<'r, WORKER>,
        Endpoint<'r, TERM>,
        Endpoint<'r, DATA>,
    ),
    worker_terminal: Terminal,
    (bus, wash): (&Bus, &[u8]),
) -> ShellResult<()> {
    let objects = [
        REQUEST_FILE,
        work_file(FIRST),
        work_file(SECOND),
        work_file(FIXED),
    ];
    async { file_metadata::serve(&mut worker_data.borrow(&mut ()), objects).await };
    async {
        private_io::run(
            &mut worker_io,
            PrivateFs::new(worker_terminal, bus, &objects),
        )
        .await
    };
    async {
        let request = worker.recv::<Loan<REQUEST>>().await?;
        let mut arguments = vec![0; GUEST_MEMORY_BYTES];
        let [mut first, mut second, mut fixed] = [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
        let [mut answer_a, mut answer_b, mut answer_c] =
            [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
        let file = ChoreoFsFile::new(REQUEST_FILE, request)
            .write_as::<NeedMaterial<REQUEST>>(&mut arguments)
            .file(objects[1])?
            .write_as::<Submit<FIRST>>(&mut first)
            .close_with::<Accepted<FIRST>>()
            .read_as::<Part<FIRST>>(&mut answer_a)
            .file(objects[2])?
            .write_as::<Submit<SECOND>>(&mut second)
            .close_with::<Accepted<SECOND>>()
            .read_as::<Part<SECOND>>(&mut answer_b)
            .file(objects[3])?
            .write_as::<Submit<FIXED>>(&mut fixed)
            .close_with::<Accepted<FIXED>>()
            .read_as::<Part<FIXED>>(&mut answer_c);
        let files = ChoreoFsFiles::new(worker).file(file)?;
        let mut memory = vec![0; GUEST_MEMORY_BYTES];
        let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
        let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
        let (exit, files) = guest.run().await?;
        let status = exit.status() as i32;
        let (mut worker, (request, ())) = files.into_parts();
        let mut request = request.into_endpoint();
        request.send::<OrdersClosed<END_FIRST>>(&status).await?;
        request.send::<OrdersClosed<END_SECOND>>(&status).await?;
        request.send::<OrdersClosed<END_FIXED>>(&status).await?;
        request.send::<RequestsClosed<DATA>>(&()).await?;
        request.send::<FileExit>(&status).await?;
        worker.send::<Exit>(&status).await?;
        worker.send::<Returned<REQUEST>>(request).await?;
        Ok::<(), ShellError>(())
    };
    Ok(())
}

fn record_order<const ID: u8>(
    ledger: &mut Vec<u8>,
    received: ReceivedPayload<WorkOrder<ID>>,
) -> ShellResult<()> {
    let arguments: serde_json::Value = serde_json::from_slice(received.as_bytes())
        .map_err(|err| ShellError::message(err.to_string()))?;
    serde_json::to_writer(
        &mut *ledger,
        &serde_json::json!({"worker":WorkOrder::<ID>::WORKER,"station":WorkOrder::<ID>::STATION,"arguments":arguments}),
    )
    .map_err(|err| ShellError::message(err.to_string()))?;
    ledger.push(b'\n');
    Ok(())
}

/// One physical machine serves any of the three eligible worker files.
async fn workstation<
    'r,
    const STATION: u8,
    const MACHINE: u8,
    const A: u8,
    const B: u8,
    const C: u8,
    const WA: u8,
    const WB: u8,
    const WC: u8,
    const EA: u8,
    const EB: u8,
    const EC: u8,
>(
    mut station: Endpoint<'r, STATION>,
) -> ShellResult<()> {
    let mut machine = station.recv::<Loan<MACHINE>>().await?;
    loop {
        let next = station.offer().await?;
        match next.label() {
            n if n == A => {
                let order = next.recv::<Submit<A>>().await?.as_bytes().to_vec();
                let bytes = WorkOrder::<A>::at_station(&order)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                machine.send::<Run<A, WA>>(&Job(&bytes)).await?;
                machine.send::<ToolNeeded<A>>(&()).await?;
                let part = machine.recv::<Part<A>>().await?.to_vec();
                machine.send::<CutResult<MACHINE>>(&part.as_slice()).await?;
                machine.recv::<Recorded<MACHINE>>().await?;
                station.send::<Posted<A>>(&WorkOrder(&order)).await?;
                station.send::<Part<A>>(&part.as_slice()).await?;
            }
            n if n == B => {
                let order = next.recv::<Submit<B>>().await?.as_bytes().to_vec();
                let bytes = WorkOrder::<B>::at_station(&order)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                machine.send::<Run<B, WB>>(&Job(&bytes)).await?;
                machine.send::<ToolNeeded<B>>(&()).await?;
                let part = machine.recv::<Part<B>>().await?.to_vec();
                machine.send::<CutResult<MACHINE>>(&part.as_slice()).await?;
                machine.recv::<Recorded<MACHINE>>().await?;
                station.send::<Posted<B>>(&WorkOrder(&order)).await?;
                station.send::<Part<B>>(&part.as_slice()).await?;
            }
            n if n == C => {
                let order = next.recv::<Submit<C>>().await?.as_bytes().to_vec();
                let bytes = WorkOrder::<C>::at_station(&order)
                    .map_err(|e| ShellError::message(e.to_string()))?;
                machine.send::<Run<C, WC>>(&Job(&bytes)).await?;
                machine.send::<ToolNeeded<C>>(&()).await?;
                let part = machine.recv::<Part<C>>().await?.to_vec();
                machine.send::<CutResult<MACHINE>>(&part.as_slice()).await?;
                machine.recv::<Recorded<MACHINE>>().await?;
                station.send::<Posted<C>>(&WorkOrder(&order)).await?;
                station.send::<Part<C>>(&part.as_slice()).await?;
            }
            n if n == EA => {
                let status = next.recv::<OrdersClosed<EA>>().await?;
                station.send::<OrdersClosed<EA>>(&status).await?;
            }
            n if n == EB => {
                let status = next.recv::<OrdersClosed<EB>>().await?;
                station.send::<OrdersClosed<EB>>(&status).await?;
            }
            n if n == EC => {
                let status = next.recv::<OrdersClosed<EC>>().await?;
                station.send::<OrdersClosed<EC>>(&status).await?;
            }
            n if n == STATION => {
                let status = next.recv::<Shutdown<STATION>>().await?;
                machine.send::<MachineIdle<STATION>>(&status).await?;
                station.send::<Returned<MACHINE>>(machine).await?;
                return Ok(());
            }
            label => {
                return Err(ShellError::message(format!(
                    "unexpected workstation input {label}"
                )));
            }
        }
    }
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
                "type":"compiled_projection", "format_version":1, "task":"11H", "scope":"flexible_production_line",
                "session":SESSION, "roles":roles, "programs":[$(imp::projection::rows(&$value)),+]
            });
        };
    }
    project_roles!(projection;
        packager: PACKAGER, packager_term: PACKAGER_TERM, shipping: SHIPPING, batches: BATCHES,
        inspector: INSPECTOR, inspector_term: INSPECTOR_TERM, parts: PARTS, bench: BENCH,
        handler: HANDLER, private_io: PRIVATE_IO, stockroom: STOCKROOM, supply: SUPPLY,
        worker_a: WORKER_A, term_a: TERM_A, data_a: DATA_A, request_a: REQUEST_A,
        worker_b: WORKER_B, term_b: TERM_B, data_b: DATA_B, request_b: REQUEST_B,
        worker_c: WORKER_C, term_c: TERM_C, data_c: DATA_C, request_c: REQUEST_C,
        worker_d: WORKER_D, term_d: TERM_D, data_d: DATA_D, request_d: REQUEST_D,
        station_1: STATION_1, station_2: STATION_2, station_3: STATION_3, station_4: STATION_4,
        machine_1: MACHINE_1, machine_2: MACHINE_2, machine_3: MACHINE_3, machine_4: MACHINE_4, drive_a: DRIVE_A, drive_b: DRIVE_B, drive_c: DRIVE_C, drive_d: DRIVE_D, port_a: PORT_A, port_b: PORT_B, port_c: PORT_C, port_d: PORT_D, tool_1: TOOL_1, tool_2: TOOL_2, tool_3: TOOL_3, cabinet: CABINET, desk: DESK, depot: DEPOT,
    );
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            terminal,
            a_terminal,
            b_terminal,
            c_terminal,
            d_terminal,
            inspector_terminal,
            packager_terminal,
        ],
    ) = Bus::open(
        [
            "MATERIAL_HANDLER",
            "WORKER_A",
            "WORKER_B",
            "WORKER_C",
            "WORKER_D",
            "INSPECTOR",
            "PACKAGER",
        ],
        [
            SUPPLY, REQUEST_A, REQUEST_B, REQUEST_C, REQUEST_D, MACHINE_1, MACHINE_2, MACHINE_3,
            MACHINE_4, TOOL_1, TOOL_2, TOOL_3, DRIVE_A, PORT_A, DRIVE_B, PORT_B, DRIVE_C, PORT_C,
            DRIVE_D, PORT_D, DESK, PARTS, BATCHES,
        ]
        .map(|role| (session, role)),
    );
    let (bus, simulator) = connection.split();
    let trial = async {
        bus.projected(projection);
        let capture = |event| bus.capture(event);
        let mut slab = vec![0; 2 * 1024 * 1024];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        rv.observe(&capture);
        let tap = rv.tap();
        let result = async {
            let mut handler = rv.enter(session, &handler)?;
            let packager = rv.enter(session, &packager)?;
            let mut packager_term = rv.enter(session, &packager_term)?;
            let mut shipping = rv.enter(session, &shipping)?;
            let inspector = rv.enter(session, &inspector)?;
            let mut inspector_term = rv.enter(session, &inspector_term)?;
            let bench = rv.enter(session, &bench)?;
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
            let station_1 = rv.enter(session, &station_1)?;
            let station_2 = rv.enter(session, &station_2)?;
            let station_3 = rv.enter(session, &station_3)?;
            let station_4 = rv.enter(session, &station_4)?;
            let drive_a = rv.enter(session, &drive_a)?;
            let port_a = rv.enter(session, &port_a)?;
            let drive_b = rv.enter(session, &drive_b)?;
            let port_b = rv.enter(session, &port_b)?;
            let drive_c = rv.enter(session, &drive_c)?;
            let port_c = rv.enter(session, &port_c)?;
            let drive_d = rv.enter(session, &drive_d)?;
            let port_d = rv.enter(session, &port_d)?;
            let desk = rv.enter(session, &desk)?;
            let cabinet = rv.enter(session, &cabinet)?;
            let mut depot = rv.enter(session, &depot)?;
            let parts = rv.enter(session, &parts)?;
            let batches = rv.enter(session, &batches)?;
            let machine_1 = rv.enter(session, &machine_1)?;
            let machine_2 = rv.enter(session, &machine_2)?;
            let machine_3 = rv.enter(session, &machine_3)?;
            let machine_4 = rv.enter(session, &machine_4)?;
            let tool_1 = rv.enter(session, &tool_1)?;
            let tool_2 = rv.enter(session, &tool_2)?;
            let tool_3 = rv.enter(session, &tool_3)?;
            let request_a = rv.enter(session, &request_a)?;
            let request_b = rv.enter(session, &request_b)?;
            let request_c = rv.enter(session, &request_c)?;
            let request_d = rv.enter(session, &request_d)?;
            // The physical production service owns its machine and tool input ports.
            let ((), (drive_a, port_a, drive_b, port_b, drive_c, port_c, drive_d, port_d, desk)) =
                async {
                    async {
                        stockroom.send::<Loan<DRIVE_A>>(drive_a).await?;
                        stockroom.send::<Loan<PORT_A>>(port_a).await?;
                        stockroom.send::<Loan<DRIVE_B>>(drive_b).await?;
                        stockroom.send::<Loan<PORT_B>>(port_b).await?;
                        stockroom.send::<Loan<DRIVE_C>>(drive_c).await?;
                        stockroom.send::<Loan<PORT_C>>(port_c).await?;
                        stockroom.send::<Loan<DRIVE_D>>(drive_d).await?;
                        stockroom.send::<Loan<PORT_D>>(port_d).await?;
                        stockroom.send::<Loan<DESK>>(desk).await?;
                        Ok::<(), ShellError>(())
                    };
                    async {
                        let drive_a = depot.recv::<Loan<DRIVE_A>>().await?;
                        let port_a = depot.recv::<Loan<PORT_A>>().await?;
                        let drive_b = depot.recv::<Loan<DRIVE_B>>().await?;
                        let port_b = depot.recv::<Loan<PORT_B>>().await?;
                        let drive_c = depot.recv::<Loan<DRIVE_C>>().await?;
                        let port_c = depot.recv::<Loan<PORT_C>>().await?;
                        let drive_d = depot.recv::<Loan<DRIVE_D>>().await?;
                        let port_d = depot.recv::<Loan<PORT_D>>().await?;
                        let desk = depot.recv::<Loan<DESK>>().await?;
                        Ok::<_, ShellError>((
                            drive_a, port_a, drive_b, port_b, drive_c, port_c, drive_d, port_d,
                            desk,
                        ))
                    };
                }
                .await?;
            async {
                workstation::<
                    STATION_1,
                    MACHINE_1,
                    A_AT_1,
                    C_AT_1,
                    D_AT_1,
                    WORKER_A,
                    WORKER_C,
                    WORKER_D,
                    { A_AT_1 + 16 },
                    { C_AT_1 + 16 },
                    { D_AT_1 + 16 },
                >(station_1)
                .await
            };
            async {
                workstation::<
                    STATION_2,
                    MACHINE_2,
                    A_AT_2,
                    B_AT_2,
                    D_AT_2,
                    WORKER_A,
                    WORKER_B,
                    WORKER_D,
                    { A_AT_2 + 16 },
                    { B_AT_2 + 16 },
                    { D_AT_2 + 16 },
                >(station_2)
                .await
            };
            async {
                workstation::<
                    STATION_3,
                    MACHINE_3,
                    A_AT_3,
                    B_AT_3,
                    C_AT_3,
                    WORKER_A,
                    WORKER_B,
                    WORKER_C,
                    { A_AT_3 + 16 },
                    { B_AT_3 + 16 },
                    { C_AT_3 + 16 },
                >(station_3)
                .await
            };
            async {
                workstation::<
                    STATION_4,
                    MACHINE_4,
                    B_AT_4,
                    C_AT_4,
                    D_AT_4,
                    WORKER_B,
                    WORKER_C,
                    WORKER_D,
                    { B_AT_4 + 16 },
                    { C_AT_4 + 16 },
                    { D_AT_4 + 16 },
                >(station_4)
                .await
            };
            async {
                plant::drive::<
                    WORKER_A,
                    DRIVE_A,
                    PORT_A,
                    A_AT_1,
                    A_AT_2,
                    A_AT_3,
                    { grant(TOOL_1, WORKER_A) },
                    { grant(TOOL_2, WORKER_A) },
                    { grant(TOOL_3, WORKER_A) },
                    172,
                    176,
                >(drive_a, port_a, &simulator)
                .await
            };
            async {
                plant::drive::<
                    WORKER_B,
                    DRIVE_B,
                    PORT_B,
                    B_AT_2,
                    B_AT_3,
                    B_AT_4,
                    { grant(TOOL_1, WORKER_B) },
                    { grant(TOOL_2, WORKER_B) },
                    { grant(TOOL_3, WORKER_B) },
                    173,
                    177,
                >(drive_b, port_b, &simulator)
                .await
            };
            async {
                plant::drive::<
                    WORKER_C,
                    DRIVE_C,
                    PORT_C,
                    C_AT_3,
                    C_AT_4,
                    C_AT_1,
                    { grant(TOOL_1, WORKER_C) },
                    { grant(TOOL_2, WORKER_C) },
                    { grant(TOOL_3, WORKER_C) },
                    174,
                    178,
                >(drive_c, port_c, &simulator)
                .await
            };
            async {
                plant::drive::<
                    WORKER_D,
                    DRIVE_D,
                    PORT_D,
                    D_AT_4,
                    D_AT_1,
                    D_AT_2,
                    { grant(TOOL_1, WORKER_D) },
                    { grant(TOOL_2, WORKER_D) },
                    { grant(TOOL_3, WORKER_D) },
                    175,
                    179,
                >(drive_d, port_d, &simulator)
                .await
            };
            async { tool_cabinet(desk, cabinet).await };
            async { inspection::inspector(inspector, &wash).await };
            async {
                private_io::run(
                    &mut inspector_term,
                    PrivateFs::new(inspector_terminal, bus, &inspection::FILES),
                )
                .await
            };
            async { inspection::bench(bench).await };
            async { packing::packager(packager, &wash).await };
            async { file_metadata::serve(&mut shipping.borrow(&mut ()), packing::FILES).await };
            async {
                private_io::run(
                    &mut packager_term,
                    PrivateFs::new(packager_terminal, bus, &packing::FILES),
                )
                .await
            };
            async {
                depot.send::<Loan<PARTS>>(parts).await?;
                depot.send::<Loan<BATCHES>>(batches).await?;
                depot.send::<Loan<MACHINE_1>>(machine_1).await?;
                depot.send::<Loan<MACHINE_2>>(machine_2).await?;
                depot.send::<Loan<MACHINE_3>>(machine_3).await?;
                depot.send::<Loan<MACHINE_4>>(machine_4).await?;
                depot.send::<Returned<TOOL_1>>(tool_1).await?;
                depot.send::<Returned<TOOL_2>>(tool_2).await?;
                depot.send::<Returned<TOOL_3>>(tool_3).await?;
                depot.recv::<MachineIdle<MACHINE_1>>().await?;
                let _machine_1 = depot.recv::<Returned<MACHINE_1>>().await?;
                depot.recv::<MachineIdle<MACHINE_2>>().await?;
                let _machine_2 = depot.recv::<Returned<MACHINE_2>>().await?;
                depot.recv::<MachineIdle<MACHINE_3>>().await?;
                let _machine_3 = depot.recv::<Returned<MACHINE_3>>().await?;
                depot.recv::<MachineIdle<MACHINE_4>>().await?;
                let _machine_4 = depot.recv::<Returned<MACHINE_4>>().await?;
                depot.send::<DeskStop>(&0).await?;
                let _tool_1 = depot.recv::<Returned<TOOL_1>>().await?;
                let _tool_2 = depot.recv::<Returned<TOOL_2>>().await?;
                let _tool_3 = depot.recv::<Returned<TOOL_3>>().await?;
                let _parts = depot.recv::<Returned<PARTS>>().await?;
                let _batches = depot.recv::<Returned<BATCHES>>().await?;
                depot.send::<DriveStop<DRIVE_A>>(&0).await?;
                depot.send::<DriveStop<DRIVE_B>>(&0).await?;
                depot.send::<DriveStop<DRIVE_C>>(&0).await?;
                depot.send::<DriveStop<DRIVE_D>>(&0).await?;
                depot.send::<Retire>(&()).await?;
                Ok::<(), ShellError>(())
            };
            async {
                worker::<
                    WORKER_A,
                    TERM_A,
                    REQUEST_A,
                    DATA_A,
                    A_AT_1,
                    A_AT_2,
                    A_AT_3,
                    { A_AT_1 + 16 },
                    { A_AT_2 + 16 },
                    { A_AT_3 + 16 },
                >(endpoints_a, a_terminal, (bus, &wash))
                .await
            };
            async {
                worker::<
                    WORKER_B,
                    TERM_B,
                    REQUEST_B,
                    DATA_B,
                    B_AT_2,
                    B_AT_3,
                    B_AT_4,
                    { B_AT_2 + 16 },
                    { B_AT_3 + 16 },
                    { B_AT_4 + 16 },
                >(endpoints_b, b_terminal, (bus, &wash))
                .await
            };
            async {
                worker::<
                    WORKER_C,
                    TERM_C,
                    REQUEST_C,
                    DATA_C,
                    C_AT_3,
                    C_AT_4,
                    C_AT_1,
                    { C_AT_3 + 16 },
                    { C_AT_4 + 16 },
                    { C_AT_1 + 16 },
                >(endpoints_c, c_terminal, (bus, &wash))
                .await
            };
            async {
                worker::<
                    WORKER_D,
                    TERM_D,
                    REQUEST_D,
                    DATA_D,
                    D_AT_4,
                    D_AT_1,
                    D_AT_2,
                    { D_AT_4 + 16 },
                    { D_AT_1 + 16 },
                    { D_AT_2 + 16 },
                >(endpoints_d, d_terminal, (bus, &wash))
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
                    .close_with::<DeliveryRecorded<WORKER_D>>()
                    .file(FILES[9])?;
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
                let mut work_orders = Vec::new();
                let mut work_offset = 0;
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
                    let work = FILES[9];
                    entries[9] = ChoreoFsObject::readable(
                        work.path(),
                        work.object(),
                        work.fd(),
                        &work_orders,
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
                        A_AT_1 => {
                            let received = branch.recv::<Posted<A_AT_1>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<A_AT_1>>(&()).await?;
                        }
                        A_AT_2 => {
                            let received = branch.recv::<Posted<A_AT_2>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<A_AT_2>>(&()).await?;
                        }
                        A_AT_3 => {
                            let received = branch.recv::<Posted<A_AT_3>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<A_AT_3>>(&()).await?;
                        }
                        B_AT_2 => {
                            let received = branch.recv::<Posted<B_AT_2>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<B_AT_2>>(&()).await?;
                        }
                        B_AT_3 => {
                            let received = branch.recv::<Posted<B_AT_3>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<B_AT_3>>(&()).await?;
                        }
                        B_AT_4 => {
                            let received = branch.recv::<Posted<B_AT_4>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<B_AT_4>>(&()).await?;
                        }
                        C_AT_3 => {
                            let received = branch.recv::<Posted<C_AT_3>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<C_AT_3>>(&()).await?;
                        }
                        C_AT_4 => {
                            let received = branch.recv::<Posted<C_AT_4>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<C_AT_4>>(&()).await?;
                        }
                        C_AT_1 => {
                            let received = branch.recv::<Posted<C_AT_1>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<C_AT_1>>(&()).await?;
                        }
                        D_AT_4 => {
                            let received = branch.recv::<Posted<D_AT_4>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<D_AT_4>>(&()).await?;
                        }
                        D_AT_1 => {
                            let received = branch.recv::<Posted<D_AT_1>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<D_AT_1>>(&()).await?;
                        }
                        D_AT_2 => {
                            let received = branch.recv::<Posted<D_AT_2>>().await?;
                            record_order(&mut work_orders, received)?;
                            stockroom.send::<Accepted<D_AT_2>>(&()).await?;
                        }
                        end if end == A_AT_1 + 16 => {
                            branch.recv::<OrdersClosed<{ A_AT_1 + 16 }>>().await?;
                        }
                        end if end == A_AT_2 + 16 => {
                            branch.recv::<OrdersClosed<{ A_AT_2 + 16 }>>().await?;
                        }
                        end if end == A_AT_3 + 16 => {
                            branch.recv::<OrdersClosed<{ A_AT_3 + 16 }>>().await?;
                        }
                        end if end == B_AT_2 + 16 => {
                            branch.recv::<OrdersClosed<{ B_AT_2 + 16 }>>().await?;
                        }
                        end if end == B_AT_3 + 16 => {
                            branch.recv::<OrdersClosed<{ B_AT_3 + 16 }>>().await?;
                        }
                        end if end == B_AT_4 + 16 => {
                            branch.recv::<OrdersClosed<{ B_AT_4 + 16 }>>().await?;
                        }
                        end if end == C_AT_3 + 16 => {
                            branch.recv::<OrdersClosed<{ C_AT_3 + 16 }>>().await?;
                        }
                        end if end == C_AT_4 + 16 => {
                            branch.recv::<OrdersClosed<{ C_AT_4 + 16 }>>().await?;
                        }
                        end if end == C_AT_1 + 16 => {
                            branch.recv::<OrdersClosed<{ C_AT_1 + 16 }>>().await?;
                        }
                        end if end == D_AT_4 + 16 => {
                            branch.recv::<OrdersClosed<{ D_AT_4 + 16 }>>().await?;
                        }
                        end if end == D_AT_1 + 16 => {
                            branch.recv::<OrdersClosed<{ D_AT_1 + 16 }>>().await?;
                        }
                        end if end == D_AT_2 + 16 => {
                            branch.recv::<OrdersClosed<{ D_AT_2 + 16 }>>().await?;
                        }
                        protocol::LABEL_WASI_PATH_OPEN => {
                            let req = branch.recv::<protocol::PathOpenReqMsg>().await?;
                            let result = objects.choreofs().path_open(req).opened_ret();
                            if result.0.errno() == 0 && result.0.fd() == ledger.fd().fd() {
                                offset = 0;
                            }
                            if result.0.errno() == 0 && result.0.fd() == work.fd().fd() {
                                work_offset = 0;
                            }
                            stockroom.send::<protocol::PathOpenRetMsg>(&result).await?;
                        }
                        protocol::LABEL_WASI_FD_READ => {
                            let req = branch.recv::<protocol::FdReadReqMsg>().await?;
                            let read = objects.choreofs().fd_read(req);
                            let position = if read.request().fd() == work.fd().fd() {
                                &mut work_offset
                            } else {
                                &mut offset
                            };
                            let (result, next) = read.read_from(*position)?;
                            if result.0.errno() == 0 {
                                *position = next;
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
                async {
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
                }
                .await?;
                stockroom.send::<Shutdown<STATION_1>>(&0).await?;
                stockroom.send::<Shutdown<STATION_2>>(&0).await?;
                stockroom.send::<Shutdown<STATION_3>>(&0).await?;
                stockroom.send::<Shutdown<STATION_4>>(&0).await?;
                Ok::<(), ShellError>(())
            };
            Ok(())
        }
        .await;
        bus.checkpoint(SESSION, tap.checkpoint());
        result
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    io.finish(bus, result, Some("flexible_production_line"))
        .await
}
