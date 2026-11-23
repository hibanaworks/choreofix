//! Workstation orders and material deliveries for the flexible production line.
use crate::shell::{
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::service::SimulatorOperation,
};
use hibana::{
    Endpoint, g,
    runtime::{
        program::Projectable,
        wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
    },
};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{self, FdBinding, FdReadRow, FdWriteRow},
};

pub(super) const SESSION: u32 = 1113;
pub(super) const HANDLER: u8 = 0;
pub(super) const PRIVATE_IO: u8 = 1;
pub(super) const SUPPLY: u8 = 2;
pub(super) const STOCKROOM: u8 = 3;

pub(super) const WORKER_A: u8 = 4;
pub(super) const TERM_A: u8 = 5;
pub(super) const REQUEST_A: u8 = 6;
pub(super) const END_REQUESTS_A: u8 = 7;
pub(super) const WORKER_B: u8 = 8;
pub(super) const TERM_B: u8 = 9;
pub(super) const REQUEST_B: u8 = 10;
pub(super) const END_REQUESTS_B: u8 = 11;
pub(super) const WORKER_C: u8 = 12;
pub(super) const TERM_C: u8 = 13;
pub(super) const REQUEST_C: u8 = 14;
pub(super) const END_REQUESTS_C: u8 = 15;
pub(super) const WORKER_D: u8 = 16;
pub(super) const TERM_D: u8 = 17;
pub(super) const REQUEST_D: u8 = 18;
pub(super) const END_REQUESTS_D: u8 = 19;

// A work order identifies one eligible worker/workstation pair. The four low
// bits encode the worker and station, so parallel files have distinct selectors.
pub(super) const STATION_1: u8 = 20;
pub(super) const STATION_2: u8 = 21;
pub(super) const STATION_3: u8 = 22;
pub(super) const STATION_4: u8 = 23;
// Keep the order and close selectors disjoint from the WASI request labels on STOCKROOM.
const FIRST_ORDER: u8 = 192;
pub(super) const fn order(worker: u8, station: u8) -> u8 {
    FIRST_ORDER + (worker - WORKER_A) + (station - STATION_1)
}
pub(super) const A_AT_1: u8 = order(WORKER_A, STATION_1);
pub(super) const A_AT_2: u8 = order(WORKER_A, STATION_2);
pub(super) const A_AT_3: u8 = order(WORKER_A, STATION_3);
pub(super) const B_AT_2: u8 = order(WORKER_B, STATION_2);
pub(super) const B_AT_3: u8 = order(WORKER_B, STATION_3);
pub(super) const B_AT_4: u8 = order(WORKER_B, STATION_4);
pub(super) const C_AT_3: u8 = order(WORKER_C, STATION_3);
pub(super) const C_AT_4: u8 = order(WORKER_C, STATION_4);
pub(super) const C_AT_1: u8 = order(WORKER_C, STATION_1);
pub(super) const D_AT_4: u8 = order(WORKER_D, STATION_4);
pub(super) const D_AT_1: u8 = order(WORKER_D, STATION_1);
pub(super) const D_AT_2: u8 = order(WORKER_D, STATION_2);
pub(super) const fn work_file(id: u8) -> ChoreoFsObject<'static> {
    let station = (id - FIRST_ORDER) % 4;
    let path: &[u8] = match station {
        0 => b"service/work_orders/station_1",
        1 => b"service/work_orders/station_2",
        2 => b"service/work_orders/station_3",
        _ => b"service/work_orders/station_4",
    };
    let fd = 5 + station;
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

pub(super) const fn worker_files<const FIRST: u8, const SECOND: u8, const FIXED: u8>(
    quality: &[u8],
) -> [ChoreoFsObject<'_>; 5] {
    [
        REQUEST_FILE,
        work_file(FIRST),
        work_file(SECOND),
        work_file(FIXED),
        ChoreoFsObject::readable(
            b"service/quality",
            ObjectId(9),
            FdSpec::new(9, 2),
            quality,
            FdBinding::read(FdReadRow::Base),
        ),
    ]
}

const fn writable(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::writable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 64),
        FdBinding::write(FdWriteRow::Object),
    )
}
const fn readable(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::readable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    )
}
pub(super) const REQUEST_FILE: ChoreoFsObject<'static> = writable(b"service/request_material", 4);
pub(super) const FILES: [ChoreoFsObject<'static>; 10] = [
    readable(b"service/deliveries", 4),
    readable(b"service/requests/worker_a", 5),
    writable(b"service/replenish_material/worker_a", 6),
    readable(b"service/requests/worker_b", 7),
    writable(b"service/replenish_material/worker_b", 8),
    readable(b"service/requests/worker_c", 9),
    writable(b"service/replenish_material/worker_c", 10),
    readable(b"service/requests/worker_d", 11),
    writable(b"service/replenish_material/worker_d", 12),
    readable(b"service/work_orders", 13),
];

const REPLENISH: u8 = 30;
const NEED_MATERIAL: u8 = 32;

// A worker’s demand and the stockroom’s effect have the same JSON shape.
// Only receipt of the latter carries the simulator operation.
pub(super) struct RawMaterial<const OP: u8>;
impl<const OP: u8> WireEncode for RawMaterial<OP> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        let bytes = br#"{"material":"raw_material"}"#;
        output
            .get_mut(..bytes.len())
            .ok_or(CodecError::Truncated)?
            .copy_from_slice(bytes);
        Ok(bytes.len())
    }
}
impl<const OP: u8> WirePayload for RawMaterial<OP> {
    const SCHEMA_ID: u32 = 0xac11_3001;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        if value == serde_json::json!({"material":"raw_material"}) {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl SimulatorOperation for RawMaterial<REPLENISH> {
    const RPC: (&'static str, &'static str) = ("MATERIAL_HANDLER", "replenish_material");
}
// A worker's channels have distinguishable public selectors at the shared handler.
pub(super) type NeedMaterial<const REQUEST: u8> = g::Msg<REQUEST, RawMaterial<NEED_MATERIAL>>;
pub(super) type Replenish<const WORKER: u8> = g::Msg<WORKER, RawMaterial<REPLENISH>>;
pub(super) type DeliveryRecorded<const WORKER: u8> = g::Msg<WORKER, ()>;
pub(super) type Returned<'r, const REQUEST: u8> = g::Msg<REQUEST, Endpoint<'r, REQUEST>>;
pub(super) type RequestsClosed<const DATA: u8> = g::Msg<DATA, ()>;
pub(super) type SupplyClosed<const TERM: u8> = g::Msg<TERM, ()>;

/// Bytes submitted to this station by its assigned worker. A shell may omit the
/// station argument because the opened file already selects it.
pub(super) struct WorkOrder<'a, const ID: u8>(pub(super) &'a [u8]);
impl<const ID: u8> WorkOrder<'_, ID> {
    const SLOT: u8 = ID - FIRST_ORDER;
    pub(super) const WORKER: &'static str = WORKERS[(Self::SLOT / 4) as usize];
    pub(super) const STATION: &'static str = STATIONS[(Self::SLOT % 4) as usize];
    pub(super) fn at_station(bytes: &[u8]) -> serde_json::Result<Vec<u8>> {
        let mut args: serde_json::Value = serde_json::from_slice(bytes)?;
        args["station"] = Self::STATION.into();
        serde_json::to_vec(&args)
    }
}
const WORKERS: [&str; 4] = ["WORKER_A", "WORKER_B", "WORKER_C", "WORKER_D"];
const STATIONS: [&str; 4] = ["STATION_1", "STATION_2", "STATION_3", "STATION_4"];
fn validate_job(value: &serde_json::Value, worker: u8, station: usize) -> Result<(), CodecError> {
    const JOBS: [[&str; 2]; 4] = [
        ["job_a1", "job_a2"],
        ["job_b1", "job_b2"],
        ["job_c1", "job_c2"],
        ["job_d1", "job_d2"],
    ];
    let args = value.as_object().ok_or(CodecError::Malformed)?;
    let row = usize::from((worker - WORKER_A) / 4);
    let job = match (station + 4 - row) % 4 {
        0 | 1 => 0,
        2 => 1,
        _ => return Err(CodecError::Malformed),
    };
    if args.get("job_id").and_then(|v| v.as_str()) != Some(JOBS[row][job])
        || args.keys().any(|key| key != "job_id" && key != "station")
        || args.get("station").is_some_and(|v| v != STATIONS[station])
    {
        return Err(CodecError::Malformed);
    }
    Ok(())
}
impl<const ID: u8> WireEncode for WorkOrder<'_, ID> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const ID: u8> WirePayload for WorkOrder<'_, ID> {
    const SCHEMA_ID: u32 = 0xac11_4000 + ID as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        validate_job(
            &value,
            WORKER_A + (Self::SLOT / 4) * 4,
            usize::from(Self::SLOT % 4),
        )
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}

// The physical request always includes the machine selected by the opened file.
pub(super) struct Job<'a, const WORKER: u8>(pub(super) &'a [u8]);
impl<const WORKER: u8> WireEncode for Job<'_, WORKER> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WORKER: u8> WirePayload for Job<'_, WORKER> {
    const SCHEMA_ID: u32 = 0xac11_5000 + WORKER as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let station = STATIONS
            .iter()
            .position(|s| value["station"] == *s)
            .ok_or(CodecError::Malformed)?;
        validate_job(&value, WORKER, station)
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WORKER: u8> SimulatorOperation<2> for Job<'_, WORKER> {
    const RPC: (&'static str, &'static str) =
        (WORKERS[((WORKER - WORKER_A) / 4) as usize], "do_job");
}
pub(super) type Submit<'a, const ID: u8> = g::Msg<ID, WorkOrder<'a, ID>>;
pub(super) type Posted<'a, const ID: u8> = g::Msg<ID, WorkOrder<'a, ID>>;
pub(super) type Accepted<const ID: u8> = g::Msg<ID, ()>;
pub(super) type OrdersClosed<const ID: u8> = g::Msg<ID, i32>;

fn submissions<const REQUEST: u8, const STATION: u8, const ID: u8, const END: u8>()
-> impl Projectable {
    let submit = g::seq(
        g::send::<REQUEST, STATION, Submit<ID>>(),
        g::seq(
            g::send::<STATION, STOCKROOM, Posted<ID>>(),
            g::seq(
                g::send::<STOCKROOM, REQUEST, Accepted<ID>>(),
                g::send::<STATION, REQUEST, super::plant::Part<ID>>(),
            ),
        ),
    );
    let end = g::seq(
        g::send::<REQUEST, STATION, OrdersClosed<END>>(),
        g::send::<STATION, STOCKROOM, OrdersClosed<END>>(),
    );
    g::route(g::seq(submit.roll(), end), end)
}

fn orders<const WORKER: u8, const TERM: u8, const REQUEST: u8, const END: u8, const DRIVE: u8>()
-> impl Projectable {
    let delivery = g::seq(
        g::send::<REQUEST, SUPPLY, NeedMaterial<REQUEST>>(),
        g::seq(
            g::send::<SUPPLY, STOCKROOM, Replenish<WORKER>>(),
            g::send::<STOCKROOM, SUPPLY, DeliveryRecorded<WORKER>>(),
        ),
    );
    let end = g::seq(
        g::send::<REQUEST, SUPPLY, RequestsClosed<END>>(),
        g::send::<SUPPLY, STOCKROOM, SupplyClosed<TERM>>(),
    );
    let file_exit = g::send::<REQUEST, DRIVE, FileExit>();
    let read_quality = g::seq(
        g::send::<REQUEST, DRIVE, protocol::FdReadReqMsg>(),
        g::send::<DRIVE, REQUEST, protocol::FdReadRetMsg>(),
    );
    let file = g::route(read_quality, file_metadata::<REQUEST, DRIVE>());
    g::par(
        g::route(g::seq(delivery.roll(), end), end),
        g::par(
            g::route(g::seq(file.roll(), file_exit), file_exit),
            g::seq(
                private_io::<WORKER, TERM>(),
                g::send::<WORKER, TERM, Exit>(),
            ),
        ),
    )
}

pub(super) fn global() -> impl Projectable {
    use super::plant::{
        DEPOT, DESK, DRIVE_A, DRIVE_B, DRIVE_C, DRIVE_D, PORT_A, PORT_B, PORT_C, PORT_D,
    };
    let plant_inputs = g::par(
        g::par(
            g::par(
                g::send::<STOCKROOM, DEPOT, Loan<DRIVE_A>>(),
                g::send::<STOCKROOM, DEPOT, Loan<PORT_A>>(),
            ),
            g::par(
                g::send::<STOCKROOM, DEPOT, Loan<DRIVE_B>>(),
                g::send::<STOCKROOM, DEPOT, Loan<PORT_B>>(),
            ),
        ),
        g::par(
            g::par(
                g::send::<STOCKROOM, DEPOT, Loan<DRIVE_C>>(),
                g::send::<STOCKROOM, DEPOT, Loan<PORT_C>>(),
            ),
            g::par(
                g::send::<STOCKROOM, DEPOT, Loan<DRIVE_D>>(),
                g::par(
                    g::send::<STOCKROOM, DEPOT, Loan<PORT_D>>(),
                    g::send::<STOCKROOM, DEPOT, Loan<DESK>>(),
                ),
            ),
        ),
    );
    let activity = g::par(
        g::par(files(), super::plant::equipment()),
        g::par(super::inspection::global(), super::packing::global()),
    );
    g::seq(
        plant_inputs,
        g::seq(
            activity,
            g::par(
                super::plant::retire_drives(),
                g::send::<DEPOT, { super::inspection::BENCH }, super::inspection::Retire>(),
            ),
        ),
    )
}
fn files() -> impl Projectable {
    let read = g::seq(
        g::send::<SUPPLY, STOCKROOM, protocol::FdReadReqMsg>(),
        g::send::<STOCKROOM, SUPPLY, protocol::FdReadRetMsg>(),
    );
    let metadata = g::route(read, file_metadata::<SUPPLY, STOCKROOM>());
    let file_exit = g::send::<SUPPLY, STOCKROOM, FileExit>();
    let workers = g::par(
        g::par(
            orders::<WORKER_A, TERM_A, REQUEST_A, END_REQUESTS_A, { super::plant::DRIVE_A }>(),
            orders::<WORKER_B, TERM_B, REQUEST_B, END_REQUESTS_B, { super::plant::DRIVE_B }>(),
        ),
        g::par(
            orders::<WORKER_C, TERM_C, REQUEST_C, END_REQUESTS_C, { super::plant::DRIVE_C }>(),
            orders::<WORKER_D, TERM_D, REQUEST_D, END_REQUESTS_D, { super::plant::DRIVE_D }>(),
        ),
    );
    let station_1 = g::par(
        submissions::<REQUEST_A, STATION_1, A_AT_1, { A_AT_1 + 16 }>(),
        g::par(
            submissions::<REQUEST_C, STATION_1, C_AT_1, { C_AT_1 + 16 }>(),
            submissions::<REQUEST_D, STATION_1, D_AT_1, { D_AT_1 + 16 }>(),
        ),
    );
    let station_2 = g::par(
        submissions::<REQUEST_A, STATION_2, A_AT_2, { A_AT_2 + 16 }>(),
        g::par(
            submissions::<REQUEST_B, STATION_2, B_AT_2, { B_AT_2 + 16 }>(),
            submissions::<REQUEST_D, STATION_2, D_AT_2, { D_AT_2 + 16 }>(),
        ),
    );
    let station_3 = g::par(
        submissions::<REQUEST_A, STATION_3, A_AT_3, { A_AT_3 + 16 }>(),
        g::par(
            submissions::<REQUEST_B, STATION_3, B_AT_3, { B_AT_3 + 16 }>(),
            submissions::<REQUEST_C, STATION_3, C_AT_3, { C_AT_3 + 16 }>(),
        ),
    );
    let station_4 = g::par(
        submissions::<REQUEST_B, STATION_4, B_AT_4, { B_AT_4 + 16 }>(),
        g::par(
            submissions::<REQUEST_C, STATION_4, C_AT_4, { C_AT_4 + 16 }>(),
            submissions::<REQUEST_D, STATION_4, D_AT_4, { D_AT_4 + 16 }>(),
        ),
    );
    let station_orders = g::par(g::par(station_1, station_2), g::par(station_3, station_4));
    let issue = g::par(
        g::send::<STOCKROOM, HANDLER, Loan<SUPPLY>>(),
        g::par(
            g::par(
                g::send::<STOCKROOM, WORKER_A, Loan<REQUEST_A>>(),
                g::send::<STOCKROOM, WORKER_B, Loan<REQUEST_B>>(),
            ),
            g::par(
                g::send::<STOCKROOM, WORKER_C, Loan<REQUEST_C>>(),
                g::send::<STOCKROOM, WORKER_D, Loan<REQUEST_D>>(),
            ),
        ),
    );
    let activity = g::seq(
        issue,
        g::seq(
            g::par(
                g::par(workers, station_orders),
                g::par(
                    g::route(g::seq(metadata.roll(), file_exit), file_exit),
                    g::seq(
                        private_io::<HANDLER, PRIVATE_IO>(),
                        g::send::<HANDLER, PRIVATE_IO, Exit>(),
                    ),
                ),
            ),
            g::par(
                g::par(
                    g::send::<WORKER_A, STOCKROOM, Returned<REQUEST_A>>(),
                    g::send::<WORKER_B, STOCKROOM, Returned<REQUEST_B>>(),
                ),
                g::par(
                    g::send::<WORKER_C, STOCKROOM, Returned<REQUEST_C>>(),
                    g::send::<WORKER_D, STOCKROOM, Returned<REQUEST_D>>(),
                ),
            ),
        ),
    );
    let stations = g::par(
        g::par(
            g::send::<STOCKROOM, STATION_1, super::plant::Shutdown<STATION_1>>(),
            g::send::<STOCKROOM, STATION_2, super::plant::Shutdown<STATION_2>>(),
        ),
        g::par(
            g::send::<STOCKROOM, STATION_3, super::plant::Shutdown<STATION_3>>(),
            g::send::<STOCKROOM, STATION_4, super::plant::Shutdown<STATION_4>>(),
        ),
    );
    g::seq(activity, stations)
}
