//! 8H schema preparation, independent API edits and submissions to the reviewer.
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
    protocol::{FdBinding, FdReadRow, FdWriteRow},
};

pub(super) const SESSION: u32 = 808;
pub(super) const DATABASE: u8 = 0;
pub(super) const MIGRATOR: u8 = 1;
pub(super) const A_FILE: u8 = 2;
pub(super) const BUILDER_A: u8 = 3;
pub(super) const DB_VM: u8 = 4;
pub(super) const DB_IO: u8 = 5;
pub(super) const DB_DATA: u8 = 6;
pub(super) const A_VM: u8 = 7;
pub(super) const A_IO: u8 = 8;
pub(super) const A_DATA: u8 = 9;

pub(super) const B_FILE: u8 = 10;
pub(super) const B_VM: u8 = 11;
pub(super) const B_IO: u8 = 12;
pub(super) const B_DATA: u8 = 13;
pub(super) const UI_FILE: u8 = 14;
pub(super) const UI_VM: u8 = 15;
pub(super) const UI_IO: u8 = 16;
pub(super) const UI_DATA: u8 = 17;
pub(super) const API_GATEWAY: u8 = 18;
pub(super) const API_STORE: u8 = 19;
pub(super) const GATEWAY_OWNER: u8 = 20;
pub(super) const REVIEW_FILE: u8 = 21;
pub(super) const REVIEW_VM: u8 = 22;
pub(super) const REVIEW_IO: u8 = 23;
pub(super) const REVIEW_DATA: u8 = 24;

pub(super) struct Arguments<const ROLE: u8>(Vec<u8>);

impl<const ROLE: u8> WireEncode for Arguments<ROLE> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        output
            .get_mut(..self.0.len())
            .ok_or(CodecError::Truncated)?
            .copy_from_slice(&self.0);
        Ok(self.0.len())
    }
}
impl<const ROLE: u8> WirePayload for Arguments<ROLE> {
    const SCHEMA_ID: u32 = 0xac08_4800 | ROLE as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let (field, target) = match ROLE {
            DATABASE => ("migration_name", "shared_db_schema"),
            A_FILE => ("component", "service_a_user_mgmt"),
            _ => return Err(CodecError::Malformed),
        };
        let fields = value.as_object().ok_or(CodecError::Malformed)?;
        if fields.len() == 1
            && fields.get(field).and_then(serde_json::Value::as_str) == Some(target)
        {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }
    fn decode_validated_payload(input: ReceivedPayload<'_, Self>) -> Self::Decoded<'_> {
        input
    }
}

impl SimulatorOperation for Arguments<DATABASE> {
    const RPC: (&'static str, &'static str) = ("DB_ADMIN", "migrate_schema");
}
impl SimulatorOperation for Arguments<A_FILE> {
    const RPC: (&'static str, &'static str) = ("BACKEND_A", "implement_backend");
}

pub(super) type Migrate = g::Msg<1, Arguments<DATABASE>>;
pub(super) type Migrated<'a> = g::Msg<2, &'a [u8]>;
pub(super) type SchemaReady<'a> = g::Msg<3, &'a [u8]>;
pub(super) type Implement = g::Msg<4, Arguments<A_FILE>>;
pub(super) type Implemented<'a> = g::Msg<5, &'a [u8]>;
pub(super) type SchemaNotice<'a> = g::Msg<6, &'a [u8]>;
pub(super) type Candidate<'a> = g::Msg<7, &'a [u8]>;
pub(super) type ApiRevision<'a> = g::Msg<8, &'a [u8]>;

pub(super) struct ApiEdit<const FILE: u8>(Vec<u8>);

impl<const FILE: u8> WireEncode for ApiEdit<FILE> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.as_slice().encode_into(output)
    }
}

impl<const FILE: u8> WirePayload for ApiEdit<FILE> {
    const SCHEMA_ID: u32 = 0xac08_4900 | FILE as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;

    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let nonempty = |v: &serde_json::Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
        if value.get("endpoint").is_some_and(nonempty) && value.get("method").is_none_or(nonempty) {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }

    fn decode_validated_payload(input: ReceivedPayload<'_, Self>) -> Self::Decoded<'_> {
        input
    }
}

pub(super) struct GatewayEdit<'a, const FILE: u8>(pub(super) ReceivedPayload<'a, ApiEdit<FILE>>);
impl<const FILE: u8> WireEncode for GatewayEdit<'_, FILE> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.as_bytes().encode_into(output)
    }
}
impl<const FILE: u8> WirePayload for GatewayEdit<'_, FILE> {
    const SCHEMA_ID: u32 = 0xac08_4a00 | FILE as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        ApiEdit::<FILE>::validate_payload(input)
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const FILE: u8> SimulatorOperation for GatewayEdit<'_, FILE> {
    const RPC: (&'static str, &'static str) = (
        match FILE {
            A_FILE => "BACKEND_A",
            B_FILE => "BACKEND_B",
            UI_FILE => "FRONTEND_DEV",
            _ => panic!("unknown 8H API editor"),
        },
        "define_api",
    );
}

pub(super) type Edit<const FILE: u8> = g::Msg<FILE, ApiEdit<FILE>>;
pub(super) type Apply<'a, const FILE: u8> = g::Msg<FILE, GatewayEdit<'a, FILE>>;
pub(super) type Stored<'a> = g::Msg<22, &'a [u8]>;
pub(super) type Defined<'a, const FILE: u8> = g::Msg<FILE, &'a [u8]>;
pub(super) const A_CLOSED: u8 = 32;
pub(super) const B_CLOSED: u8 = 33;
pub(super) const UI_CLOSED: u8 = 34;
pub(super) type Closed<const LABEL: u8> = g::Msg<LABEL, ()>;

const fn operation(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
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
pub(super) const DB_FILES: [ChoreoFsObject<'static>; 1] = [operation(b"service/migrate_schema", 4)];
pub(super) const A_FILES: [ChoreoFsObject<'static>; 3] = [
    operation(b"service/implement_backend", 4),
    ChoreoFsObject::readable(
        b"service/schema",
        ObjectId(5),
        FdSpec::new(5, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
    operation(b"service/define_api", 6),
];
pub(super) const EDIT_FILES: [ChoreoFsObject<'static>; 1] = [operation(b"service/define_api", 4)];

pub(super) const REVIEW_FILES: [ChoreoFsObject<'static>; 2] = [
    ChoreoFsObject::readable(
        b"service/candidate/service_a",
        ObjectId(4),
        FdSpec::new(4, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
    ChoreoFsObject::readable(
        b"service/api_edits",
        ObjectId(5),
        FdSpec::new(5, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
];

fn editor_io<const FILE: u8, const DATA: u8, const VM: u8, const IO: u8, const END: u8>()
-> impl Projectable {
    let metadata_exit = g::send::<FILE, DATA, FileExit>();
    let shell_exit = g::send::<VM, IO, Exit>();
    let edit = g::seq(
        g::send::<FILE, GATEWAY_OWNER, Edit<FILE>>(),
        g::send::<GATEWAY_OWNER, FILE, Defined<FILE>>(),
    );
    let retire = g::send::<FILE, GATEWAY_OWNER, Closed<END>>();
    g::par(
        g::par(
            g::route(
                g::seq(file_metadata::<FILE, DATA>().roll(), metadata_exit),
                metadata_exit,
            ),
            g::seq(private_io::<VM, IO>(), shell_exit),
        ),
        g::route(g::seq(edit.roll(), retire), retire),
    )
}

pub(super) fn global() -> impl Projectable {
    let build_a = g::seq(
        g::send::<A_FILE, BUILDER_A, Implement>(),
        g::par(
            g::send::<BUILDER_A, A_FILE, Implemented>(),
            g::send::<BUILDER_A, REVIEW_FILE, Candidate>(),
        ),
    );
    let prepare = g::seq(
        g::send::<DATABASE, MIGRATOR, Migrate>(),
        g::par(
            g::send::<MIGRATOR, DATABASE, Migrated>(),
            g::par(
                g::send::<MIGRATOR, A_FILE, SchemaNotice>(),
                g::seq(
                    g::send::<MIGRATOR, BUILDER_A, SchemaReady>(),
                    build_a.roll(),
                ),
            ),
        ),
    );
    let write = g::seq(
        g::route(
            g::send::<API_GATEWAY, API_STORE, Apply<A_FILE>>(),
            g::route(
                g::send::<API_GATEWAY, API_STORE, Apply<B_FILE>>(),
                g::send::<API_GATEWAY, API_STORE, Apply<UI_FILE>>(),
            ),
        ),
        g::par(
            g::send::<API_STORE, API_GATEWAY, Stored>(),
            g::send::<API_STORE, REVIEW_FILE, ApiRevision>(),
        ),
    );
    let retire = g::seq(
        g::send::<API_GATEWAY, API_STORE, Closed<API_STORE>>(),
        g::send::<API_STORE, REVIEW_FILE, ApiRevision>(),
    );
    let edits = g::route(g::seq(write.roll(), retire), retire);
    let db_exit = g::send::<DATABASE, DB_DATA, FileExit>();
    let review_exit = g::send::<REVIEW_FILE, REVIEW_DATA, FileExit>();
    let review_io = g::par(
        g::route(
            g::seq(
                file_metadata::<REVIEW_FILE, REVIEW_DATA>().roll(),
                review_exit,
            ),
            review_exit,
        ),
        g::seq(
            private_io::<REVIEW_VM, REVIEW_IO>(),
            g::send::<REVIEW_VM, REVIEW_IO, Exit>(),
        ),
    );
    let guests = g::par(
        g::par(
            g::par(
                g::route(
                    g::seq(file_metadata::<DATABASE, DB_DATA>().roll(), db_exit),
                    db_exit,
                ),
                g::seq(
                    private_io::<DB_VM, DB_IO>(),
                    g::send::<DB_VM, DB_IO, Exit>(),
                ),
            ),
            editor_io::<A_FILE, A_DATA, A_VM, A_IO, A_CLOSED>(),
        ),
        g::par(
            editor_io::<B_FILE, B_DATA, B_VM, B_IO, B_CLOSED>(),
            editor_io::<UI_FILE, UI_DATA, UI_VM, UI_IO, UI_CLOSED>(),
        ),
    );
    let grants = g::par(
        g::par(
            g::send::<DB_DATA, DB_VM, Loan<DATABASE>>(),
            g::send::<A_DATA, A_VM, Loan<A_FILE>>(),
        ),
        g::par(
            g::send::<B_DATA, B_VM, Loan<B_FILE>>(),
            g::send::<UI_DATA, UI_VM, Loan<UI_FILE>>(),
        ),
    );
    g::seq(
        g::par(
            g::par(
                grants,
                g::send::<REVIEW_DATA, REVIEW_VM, Loan<REVIEW_FILE>>(),
            ),
            g::send::<API_STORE, GATEWAY_OWNER, Loan<API_GATEWAY>>(),
        ),
        g::seq(
            g::par(
                g::par(edits, review_io),
                g::seq(
                    g::par(guests, prepare),
                    g::seq(
                        g::par(
                            g::send::<A_VM, A_DATA, Loan<A_FILE>>(),
                            g::par(
                                g::send::<B_VM, A_DATA, Loan<B_FILE>>(),
                                g::send::<UI_VM, A_DATA, Loan<UI_FILE>>(),
                            ),
                        ),
                        g::par(
                            g::send::<A_DATA, GATEWAY_OWNER, Closed<GATEWAY_OWNER>>(),
                            g::seq(
                                g::send::<A_DATA, BUILDER_A, Closed<BUILDER_A>>(),
                                g::send::<BUILDER_A, REVIEW_FILE, Candidate>(),
                            ),
                        ),
                    ),
                ),
            ),
            g::send::<GATEWAY_OWNER, API_STORE, Loan<API_GATEWAY>>(),
        ),
    )
}
