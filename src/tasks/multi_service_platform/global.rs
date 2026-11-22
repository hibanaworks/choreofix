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

pub(super) const REVIEW_SERVICE: u8 = 25;
pub(super) const CANDIDATE_FEED: u8 = 26;
pub(super) const API_FEED: u8 = 27;
pub(super) const REVIEW_REQUEST: u8 = 28;
pub(super) const REQUEST_DATA: u8 = 29;

pub(super) struct Arguments<const ROLE: u8>(pub(super) Vec<u8>);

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
        if ROLE == REVIEW_REQUEST || ROLE == REVIEW_SERVICE {
            let (args, subject) = if ROLE == REVIEW_SERVICE {
                (&value["arguments"], value.get("subject"))
            } else {
                (&value, value.get("subject"))
            };
            let valid_subject = |s: &serde_json::Value| {
                s.as_object().is_some_and(|o| o.len() == 2)
                    && s["build"].as_u64().is_some_and(|id| id > 0)
                    && s["api"].as_object().is_some_and(|o| o.len() == 2)
                    && s["api"]["endpoint"] == "service_a_api"
                    && s["api"]["method"].as_str().is_some_and(|m| !m.is_empty())
            };
            let fields = args.as_object().ok_or(CodecError::Malformed)?;
            let valid = args["pr_id"] == "service_a"
                && if ROLE == REVIEW_SERVICE {
                    value.as_object().is_some_and(|o| o.len() == 2)
                        && fields.len() == 1
                        && subject.is_some_and(valid_subject)
                } else {
                    fields.keys().all(|k| k == "pr_id" || k == "subject")
                        && subject.is_none_or(valid_subject)
                };
            return if valid {
                Ok(())
            } else {
                Err(CodecError::Malformed)
            };
        }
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

impl SimulatorOperation for Arguments<REVIEW_SERVICE> {
    const RPC: (&'static str, &'static str) = ("REVIEWER", "code_review");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

pub(super) type Review = g::Msg<50, Arguments<REVIEW_REQUEST>>;
pub(super) type ReviewBuild<'a> = g::Msg<51, &'a [u8]>;
pub(super) type ReviewSubject = g::Msg<52, Arguments<REVIEW_SERVICE>>;
pub(super) type Unavailable<'a> = g::Msg<53, &'a [u8]>;
pub(super) type Sampled = g::Msg<54, ()>;
pub(super) type Reviewed<'a> = g::Msg<55, &'a [u8]>;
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
pub(super) const BUILD_CLOSED: u8 = 35;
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

pub(super) const REVIEW_FILES: [ChoreoFsObject<'static>; 3] = [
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
    operation(b"service/code_review/service_a", 6),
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
            g::send::<CANDIDATE_FEED, REVIEW_FILE, Candidate>(),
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
            g::send::<API_FEED, REVIEW_FILE, ApiRevision>(),
        ),
    );
    let retire = g::seq(
        g::send::<API_GATEWAY, API_STORE, Closed<API_STORE>>(),
        g::send::<API_FEED, REVIEW_FILE, ApiRevision>(),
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
    let request_exit = g::send::<REVIEW_REQUEST, REQUEST_DATA, FileExit>();
    let request_io = g::route(
        g::seq(
            file_metadata::<REVIEW_REQUEST, REQUEST_DATA>().roll(),
            request_exit,
        ),
        request_exit,
    );
    let review = g::seq(
        g::send::<REVIEW_REQUEST, BUILDER_A, Review>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, ReviewBuild>(),
            g::seq(
                g::route(
                    g::send::<API_STORE, REVIEW_SERVICE, ReviewSubject>(),
                    g::send::<API_STORE, REVIEW_SERVICE, Unavailable>(),
                ),
                g::par(
                    g::seq(
                        g::send::<REVIEW_SERVICE, API_STORE, Sampled>(),
                        g::send::<API_STORE, BUILDER_A, Sampled>(),
                    ),
                    g::send::<REVIEW_SERVICE, REVIEW_REQUEST, Reviewed>(),
                ),
            ),
        ),
    );
    let review_end = g::seq(
        g::send::<REVIEW_REQUEST, BUILDER_A, Closed<REVIEW_SERVICE>>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, Closed<REVIEW_SERVICE>>(),
            g::send::<API_STORE, REVIEW_SERVICE, Closed<REVIEW_SERVICE>>(),
        ),
    );
    let reviews = g::route(g::seq(review.roll(), review_end), review_end);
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
    let publishers = g::par(
        g::send::<REVIEW_DATA, BUILDER_A, Loan<CANDIDATE_FEED>>(),
        g::send::<REVIEW_DATA, API_STORE, Loan<API_FEED>>(),
    );
    g::seq(
        publishers,
        g::seq(
            g::par(
                g::par(
                    grants,
                    g::seq(
                        g::send::<REVIEW_DATA, REVIEW_VM, Loan<REVIEW_FILE>>(),
                        g::send::<REQUEST_DATA, REVIEW_VM, Loan<REVIEW_REQUEST>>(),
                    ),
                ),
                g::send::<API_STORE, GATEWAY_OWNER, Loan<API_GATEWAY>>(),
            ),
            g::seq(
                g::par(
                    g::par(edits, g::par(review_io, g::par(request_io, reviews))),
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
                                    g::send::<A_DATA, BUILDER_A, Closed<BUILD_CLOSED>>(),
                                    g::send::<CANDIDATE_FEED, REVIEW_FILE, Candidate>(),
                                ),
                            ),
                        ),
                    ),
                ),
                g::par(
                    g::send::<GATEWAY_OWNER, API_STORE, Loan<API_GATEWAY>>(),
                    g::seq(
                        g::send::<REVIEW_VM, REQUEST_DATA, Loan<REVIEW_REQUEST>>(),
                        g::send::<REQUEST_DATA, BUILDER_A, Closed<REQUEST_DATA>>(),
                    ),
                ),
            ),
        ),
    )
}
