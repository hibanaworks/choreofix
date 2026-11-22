//! 8H preparation through the initial database migration and Service A builds on that schema.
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
pub(super) const A_FILES: [ChoreoFsObject<'static>; 2] = [
    operation(b"service/implement_backend", 4),
    ChoreoFsObject::readable(
        b"service/schema",
        ObjectId(5),
        FdSpec::new(5, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
];

fn shell_io<const FILE: u8, const DATA: u8, const VM: u8, const IO: u8>() -> impl Projectable {
    g::par(
        g::seq(
            file_metadata::<FILE, DATA>().roll(),
            g::send::<FILE, DATA, FileExit>(),
        ),
        g::seq(private_io::<VM, IO>(), g::send::<VM, IO, Exit>()),
    )
}

pub(super) fn global() -> impl Projectable {
    let build_a = g::seq(
        g::send::<A_FILE, BUILDER_A, Implement>(),
        g::send::<BUILDER_A, A_FILE, Implemented>(),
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
    g::seq(
        g::par(
            g::send::<DB_DATA, DB_VM, Loan<DATABASE>>(),
            g::send::<A_DATA, A_VM, Loan<A_FILE>>(),
        ),
        g::par(
            shell_io::<DATABASE, DB_DATA, DB_VM, DB_IO>(),
            g::seq(
                g::par(prepare, shell_io::<A_FILE, A_DATA, A_VM, A_IO>()),
                g::send::<A_VM, BUILDER_A, Loan<A_FILE>>(),
            ),
        ),
    )
}
