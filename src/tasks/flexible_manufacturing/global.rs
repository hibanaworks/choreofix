//! Raw-material deliveries for the flexible production line.
use crate::shell::{
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::service::SimulatorOperation,
};
use hibana::{
    g,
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
pub(super) const WORKER_IO: u8 = 5;
pub(super) const WORKER_REQUEST: u8 = 6;
pub(super) const WORKER_DATA: u8 = 7;
pub(super) const REQUEST_FILE: ChoreoFsObject<'static> = ChoreoFsObject::writable(
    b"service/request_material",
    ObjectId(4),
    FdSpec::new(4, 64),
    FdBinding::write(FdWriteRow::Object),
);
pub(super) const FILES: [ChoreoFsObject<'static>; 3] = [
    ChoreoFsObject::writable(
        b"service/replenish_material",
        ObjectId(4),
        FdSpec::new(4, 64),
        FdBinding::write(FdWriteRow::Object),
    ),
    ChoreoFsObject::readable(
        b"service/deliveries",
        ObjectId(5),
        FdSpec::new(5, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
    ChoreoFsObject::readable(
        b"service/requests",
        ObjectId(6),
        FdSpec::new(6, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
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
pub(super) type Replenish = g::Msg<REPLENISH, RawMaterial<REPLENISH>>;
pub(super) type NeedMaterial = g::Msg<NEED_MATERIAL, RawMaterial<NEED_MATERIAL>>;
pub(super) type RequestsClosed = g::Msg<33, ()>;
pub(super) type SupplyClosed = g::Msg<34, ()>;
pub(super) type DeliveryRecorded = g::Msg<31, ()>;

pub(super) fn global() -> impl Projectable {
    let replenish = g::seq(
        g::send::<SUPPLY, STOCKROOM, Replenish>(),
        g::send::<STOCKROOM, SUPPLY, DeliveryRecorded>(),
    );
    let read = g::seq(
        g::send::<SUPPLY, STOCKROOM, protocol::FdReadReqMsg>(),
        g::send::<STOCKROOM, SUPPLY, protocol::FdReadRetMsg>(),
    );
    let metadata = g::route(read, file_metadata::<SUPPLY, STOCKROOM>());
    let end_files = g::send::<SUPPLY, STOCKROOM, FileExit>();
    let end_request_file = g::send::<WORKER_REQUEST, WORKER_DATA, FileExit>();
    let delivery = g::seq(g::send::<WORKER_REQUEST, SUPPLY, NeedMaterial>(), replenish);
    let end = g::seq(
        g::send::<WORKER_REQUEST, SUPPLY, RequestsClosed>(),
        g::send::<SUPPLY, STOCKROOM, SupplyClosed>(),
    );
    g::seq(
        g::par(
            g::send::<STOCKROOM, HANDLER, Loan<SUPPLY>>(),
            g::send::<STOCKROOM, WORKER_A, Loan<WORKER_REQUEST>>(),
        ),
        g::seq(
            g::par(
                g::route(g::seq(delivery.roll(), end), end),
                g::par(
                    g::par(
                        g::route(g::seq(metadata.roll(), end_files), end_files),
                        g::route(
                            g::seq(
                                file_metadata::<WORKER_REQUEST, WORKER_DATA>().roll(),
                                end_request_file,
                            ),
                            end_request_file,
                        ),
                    ),
                    g::par(
                        g::seq(
                            private_io::<HANDLER, PRIVATE_IO>(),
                            g::send::<HANDLER, PRIVATE_IO, Exit>(),
                        ),
                        g::seq(
                            private_io::<WORKER_A, WORKER_IO>(),
                            g::send::<WORKER_A, WORKER_IO, Exit>(),
                        ),
                    ),
                ),
            ),
            g::send::<WORKER_A, STOCKROOM, Loan<WORKER_REQUEST>>(),
        ),
    )
}
