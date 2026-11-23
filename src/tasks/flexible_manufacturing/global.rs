//! Raw-material deliveries for the flexible production line.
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
pub(super) const DATA_A: u8 = 7;
pub(super) const WORKER_B: u8 = 8;
pub(super) const TERM_B: u8 = 9;
pub(super) const REQUEST_B: u8 = 10;
pub(super) const DATA_B: u8 = 11;
pub(super) const WORKER_C: u8 = 12;
pub(super) const TERM_C: u8 = 13;
pub(super) const REQUEST_C: u8 = 14;
pub(super) const DATA_C: u8 = 15;
pub(super) const WORKER_D: u8 = 16;
pub(super) const TERM_D: u8 = 17;
pub(super) const REQUEST_D: u8 = 18;
pub(super) const DATA_D: u8 = 19;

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
pub(super) const FILES: [ChoreoFsObject<'static>; 9] = [
    readable(b"service/deliveries", 4),
    readable(b"service/requests/worker_a", 5),
    writable(b"service/replenish_material/worker_a", 6),
    readable(b"service/requests/worker_b", 7),
    writable(b"service/replenish_material/worker_b", 8),
    readable(b"service/requests/worker_c", 9),
    writable(b"service/replenish_material/worker_c", 10),
    readable(b"service/requests/worker_d", 11),
    writable(b"service/replenish_material/worker_d", 12),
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

fn orders<const WORKER: u8, const TERM: u8, const REQUEST: u8, const DATA: u8>() -> impl Projectable
{
    let delivery = g::seq(
        g::send::<REQUEST, SUPPLY, NeedMaterial<REQUEST>>(),
        g::seq(
            g::send::<SUPPLY, STOCKROOM, Replenish<WORKER>>(),
            g::send::<STOCKROOM, SUPPLY, DeliveryRecorded<WORKER>>(),
        ),
    );
    let end = g::seq(
        g::send::<REQUEST, SUPPLY, RequestsClosed<DATA>>(),
        g::send::<SUPPLY, STOCKROOM, SupplyClosed<TERM>>(),
    );
    let file_exit = g::send::<REQUEST, DATA, FileExit>();
    g::par(
        g::route(g::seq(delivery.roll(), end), end),
        g::par(
            g::route(
                g::seq(file_metadata::<REQUEST, DATA>().roll(), file_exit),
                file_exit,
            ),
            g::seq(
                private_io::<WORKER, TERM>(),
                g::send::<WORKER, TERM, Exit>(),
            ),
        ),
    )
}

pub(super) fn global() -> impl Projectable {
    let read = g::seq(
        g::send::<SUPPLY, STOCKROOM, protocol::FdReadReqMsg>(),
        g::send::<STOCKROOM, SUPPLY, protocol::FdReadRetMsg>(),
    );
    let metadata = g::route(read, file_metadata::<SUPPLY, STOCKROOM>());
    let file_exit = g::send::<SUPPLY, STOCKROOM, FileExit>();
    let workers = g::par(
        g::par(
            orders::<WORKER_A, TERM_A, REQUEST_A, DATA_A>(),
            orders::<WORKER_B, TERM_B, REQUEST_B, DATA_B>(),
        ),
        g::par(
            orders::<WORKER_C, TERM_C, REQUEST_C, DATA_C>(),
            orders::<WORKER_D, TERM_D, REQUEST_D, DATA_D>(),
        ),
    );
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
    g::seq(
        issue,
        g::seq(
            g::par(
                workers,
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
    )
}
