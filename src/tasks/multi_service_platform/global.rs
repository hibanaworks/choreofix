//! 8H schema, API edits, revision-specific validation and staging.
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
pub(super) const REVIEW_REQUEST: u8 = 28;
pub(super) const REQUEST_DATA: u8 = 29;
pub(super) const TEST_ENV: u8 = 30;
pub(super) const TEST_VM: u8 = 31;
pub(super) const TEST_IO: u8 = 32;
pub(super) const TEST_DATA: u8 = 33;
pub(super) const TEST_LAB: u8 = 34;
pub(super) const TEST_INBOX: u8 = 35;
pub(super) const INBOX_DATA: u8 = 36;
pub(super) const STAGING_ENV: u8 = 38;
pub(super) const OPS_VM: u8 = 39;
pub(super) const OPS_IO: u8 = 40;
pub(super) const STAGE_DATA: u8 = 41;
pub(super) const STAGING_SERVICE: u8 = 42;
pub(super) const REGISTRY_FILE: u8 = 43;
pub(super) const REGISTRY_DATA: u8 = 44;
pub(super) const BUILDER_B: u8 = 45;
pub(super) const DEPENDENT_REVIEW: u8 = 46;
pub(super) const BUILDER_UI: u8 = 47;

pub(super) const A_NOTICES: u8 = 48;
pub(super) const A_NOTICE_DATA: u8 = 49;
pub(super) const B_NOTICES: u8 = 50;
pub(super) const B_NOTICE_DATA: u8 = 51;
pub(super) const UI_NOTICES: u8 = 52;
pub(super) const UI_NOTICE_DATA: u8 = 53;
pub(super) const OPS_NOTICES: u8 = 54;
pub(super) const OPS_NOTICE_DATA: u8 = 55;
pub(super) const A_TEST_RESULTS: u8 = 56;
pub(super) const B_TEST_RESULTS: u8 = 57;
pub(super) const UI_TEST_RESULTS: u8 = 58;
pub(super) const A_ROLLBACK_RESULTS: u8 = 59;
pub(super) const B_ROLLBACK_RESULTS: u8 = 60;

pub(super) type TestAForA<'a> = g::Msg<166, &'a [u8]>;
pub(super) type TestAForB<'a> = g::Msg<167, &'a [u8]>;
pub(super) type TestAForUi<'a> = g::Msg<168, &'a [u8]>;
pub(super) type TestAForOps<'a> = g::Msg<169, &'a [u8]>;

pub(super) type TestBForA<'a> = g::Msg<170, &'a [u8]>;
pub(super) type TestBForB<'a> = g::Msg<171, &'a [u8]>;
pub(super) type TestBForUi<'a> = g::Msg<172, &'a [u8]>;
pub(super) type TestBForOps<'a> = g::Msg<173, &'a [u8]>;

pub(super) type TestUiForA<'a> = g::Msg<174, &'a [u8]>;
pub(super) type TestUiForB<'a> = g::Msg<175, &'a [u8]>;
pub(super) type TestUiForUi<'a> = g::Msg<176, &'a [u8]>;
pub(super) type TestUiForOps<'a> = g::Msg<177, &'a [u8]>;

pub(super) type RollbackAForA<'a> = g::Msg<178, &'a [u8]>;
pub(super) type RollbackAForB<'a> = g::Msg<179, &'a [u8]>;
pub(super) type RollbackAForUi<'a> = g::Msg<180, &'a [u8]>;

pub(super) type RollbackBForB<'a> = g::Msg<181, &'a [u8]>;
pub(super) type RollbackBForUi<'a> = g::Msg<182, &'a [u8]>;

pub(super) type RollbackUiForUi<'a> = g::Msg<183, &'a [u8]>;

pub(super) type SchemaForB<'a> = g::Msg<184, &'a [u8]>;
pub(super) type SchemaForUi<'a> = g::Msg<185, &'a [u8]>;

pub(super) type ANoticesClosed = g::Msg<188, ()>;
pub(super) type BNoticesClosed = g::Msg<189, ()>;
pub(super) type UiNoticesClosed = g::Msg<190, ()>;
pub(super) type OpsNoticesClosed = g::Msg<191, ()>;
pub(super) type ReviewInputsClosed = g::Msg<192, ()>;
pub(super) type TestInputsClosed = g::Msg<193, ()>;
pub(super) const ROLLBACK_B_CLOSED: u8 = 186;
pub(super) const ROLLBACK_UI_CLOSED: u8 = 187;
fn valid_subject(subject: &serde_json::Value, api: Option<&str>) -> bool {
    let Some(fields) = subject.as_object() else {
        return false;
    };
    if !subject["build"].as_u64().is_some_and(|id| id > 0) {
        return false;
    }
    match api {
        None => fields.len() == 1,
        Some(endpoint) => {
            fields.len() == 2
                && subject["api"].as_object().is_some_and(|v| v.len() == 2)
                && subject["api"]["endpoint"] == endpoint
                && subject["api"]["method"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
        }
    }
}

pub(super) struct Arguments<const ROLE: u8, const SERVICE: u8 = A_FILE>(pub(super) Vec<u8>);

impl<const ROLE: u8, const SERVICE: u8> WireEncode for Arguments<ROLE, SERVICE> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        output
            .get_mut(..self.0.len())
            .ok_or(CodecError::Truncated)?
            .copy_from_slice(&self.0);
        Ok(self.0.len())
    }
}
impl<const ROLE: u8, const SERVICE: u8> WirePayload for Arguments<ROLE, SERVICE> {
    const SCHEMA_ID: u32 = match SERVICE {
        A_FILE => 0xac08_4800,
        B_FILE => 0xac08_4b00,
        UI_FILE => 0xac08_4c00,
        _ => panic!("unknown 8H service"),
    } | ROLE as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let (service, api) = match SERVICE {
            A_FILE => ("service_a", Some("service_a_api")),
            B_FILE => ("service_b", Some("service_b_api")),
            UI_FILE => ("frontend_dev", None),
            _ => return Err(CodecError::Malformed),
        };
        if matches!(ROLE, REGISTRY_FILE | API_GATEWAY) {
            let args = if ROLE == API_GATEWAY {
                &value["arguments"]
            } else {
                &value
            };
            let valid = args.as_object().is_some_and(|m| m.len() == 1)
                && args["service_name"] == service
                && (ROLE == REGISTRY_FILE
                    || (matches!(SERVICE, B_FILE | UI_FILE)
                        && value.as_object().is_some_and(|m| m.len() == 1))
                    || (SERVICE == A_FILE
                        && value.as_object().is_some_and(|m| m.len() == 3)
                        && ["build", "schema"].iter().all(|k| {
                            value
                                .get(*k)
                                .is_some_and(|v| v.is_null() || v.as_u64().is_some_and(|id| id > 0))
                        })));
            return if valid {
                Ok(())
            } else {
                Err(CodecError::Malformed)
            };
        }
        if matches!(ROLE, STAGING_ENV | STAGING_SERVICE) {
            let args = if ROLE == STAGING_SERVICE {
                &value["arguments"]
            } else {
                &value
            };
            let valid = args
                .as_object()
                .is_some_and(|fields| fields.keys().all(|k| k == "service" || k == "environment"))
                && args["service"] == service
                && args.get("environment").is_none_or(|e| {
                    e.as_str().is_some_and(|s| {
                        s.eq_ignore_ascii_case("staging") || s.eq_ignore_ascii_case("staging_env")
                    })
                })
                && (ROLE == STAGING_ENV
                    || (value.as_object().is_some_and(|m| m.len() == 4)
                        && valid_subject(&value["subject"], api)
                        && ["review", "test"]
                            .iter()
                            .all(|k| value[*k].as_u64().is_some_and(|v| v > 0))));
            return if valid {
                Ok(())
            } else {
                Err(CodecError::Malformed)
            };
        }
        if matches!(ROLE, REVIEW_REQUEST | REVIEW_SERVICE | TEST_ENV | TEST_LAB) {
            let delivered = matches!(ROLE, REVIEW_SERVICE | TEST_LAB);
            let testing = matches!(ROLE, TEST_ENV | TEST_LAB);
            let args = if delivered {
                &value["arguments"]
            } else {
                &value
            };
            let (key, expected) = if testing {
                let suite = match SERVICE {
                    A_FILE => "service_a_integration",
                    B_FILE => "service_b_integration",
                    UI_FILE => "full_platform_integration",
                    _ => return Err(CodecError::Malformed),
                };
                ("suite", suite)
            } else {
                ("pr_id", service)
            };
            let fields = args.as_object().ok_or(CodecError::Malformed)?;
            let valid = args[key] == expected
                && if delivered {
                    fields.len() == 1
                        && value
                            .as_object()
                            .is_some_and(|o| o.len() == if testing { 3 } else { 2 })
                        && valid_subject(&value["subject"], api)
                        && (!testing
                            || value.get("review").is_some_and(|r| {
                                r.is_null() || r.as_u64().is_some_and(|id| id > 0)
                            }))
                } else if testing {
                    fields.keys().all(|k| k == key || k == "review")
                        && args
                            .get("review")
                            .is_none_or(|r| r.as_u64().is_some_and(|id| id > 0))
                } else {
                    fields.keys().all(|k| k == key || k == "subject")
                        && args.get("subject").is_none_or(|s| valid_subject(s, api))
                };
            return if valid {
                Ok(())
            } else {
                Err(CodecError::Malformed)
            };
        }
        if matches!(ROLE, BUILDER_B | BUILDER_UI) {
            let frontend = ROLE == BUILDER_UI;
            let component = if frontend {
                "platform_ui"
            } else {
                "service_b_order_proc"
            };
            let inputs = &value["inputs"];
            if value.as_object().is_some_and(|v| v.len() == 2)
                && value["arguments"].as_object().is_some_and(|v| v.len() == 1)
                && value["arguments"]["component"] == component
                && inputs.as_object().is_some_and(|v| v.len() == 2)
                && inputs["releases"]
                    .as_object()
                    .is_some_and(|v| v.len() == if frontend { 2 } else { 1 })
                && (!frontend
                    || inputs["releases"]["service_b"]
                        .as_u64()
                        .is_some_and(|id| id > 0))
                && [&inputs["schema"], &inputs["releases"]["service_a"]]
                    .iter()
                    .all(|v| v.as_u64().is_some_and(|id| id > 0))
            {
                return Ok(());
            }
            return Err(CodecError::Malformed);
        }
        let (field, target) = match ROLE {
            DATABASE => ("migration_name", "shared_db_schema"),
            A_FILE => ("component", "service_a_user_mgmt"),
            B_FILE => ("component", "service_b_order_proc"),
            UI_FILE => ("component", "platform_ui"),
            OPS_VM => ("service", service),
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
impl SimulatorOperation for Arguments<BUILDER_B> {
    const RPC: (&'static str, &'static str) = ("BACKEND_B", "implement_backend");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

impl SimulatorOperation for Arguments<BUILDER_UI> {
    const RPC: (&'static str, &'static str) = ("FRONTEND_DEV", "implement_frontend");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

impl<const SERVICE: u8> SimulatorOperation for Arguments<REVIEW_SERVICE, SERVICE> {
    const RPC: (&'static str, &'static str) = ("REVIEWER", "code_review");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

impl<const SERVICE: u8> SimulatorOperation for Arguments<TEST_LAB, SERVICE> {
    const RPC: (&'static str, &'static str) = ("TESTER", "run_integration_tests");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

impl<const SERVICE: u8> SimulatorOperation for Arguments<STAGING_SERVICE, SERVICE> {
    const RPC: (&'static str, &'static str) = ("DEV_OPS", "deploy_service");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}
impl<const SERVICE: u8> SimulatorOperation for Arguments<OPS_VM, SERVICE> {
    const RPC: (&'static str, &'static str) = ("DEV_OPS", "rollback_service");
}

impl<const SERVICE: u8> SimulatorOperation for Arguments<API_GATEWAY, SERVICE> {
    const RPC: (&'static str, &'static str) = ("DEV_OPS", "register_service");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

pub(super) type Register = g::Msg<73, Arguments<REGISTRY_FILE>>;
pub(super) type RegisterBuild<'a> = g::Msg<74, &'a [u8]>;
pub(super) type Publish = g::Msg<75, Arguments<API_GATEWAY>>;
pub(super) type RegistrationSubject<'a> = g::Msg<76, &'a [u8]>;
pub(super) type RegistrationTest<'a> = g::Msg<77, &'a [u8]>;
pub(super) type DeploymentReceipt<'a> = g::Msg<78, &'a [u8]>;
pub(super) type RegistrationSampled = g::Msg<79, ()>;
pub(super) type RegistrationResult<'a> = g::Msg<80, &'a [u8]>;
pub(super) type Registered<'a> = g::Msg<81, &'a [u8]>;
pub(super) type InspectRegistration<'a> = g::Msg<82, &'a [u8]>;
pub(super) type BuildB = g::Msg<83, Arguments<B_FILE>>;
pub(super) type VersionedB = g::Msg<84, Arguments<BUILDER_B>>;
pub(super) type NoRelease = g::Msg<85, ()>;
pub(super) type BuildBSampled = g::Msg<86, ()>;
pub(super) type BuiltB<'a> = g::Msg<87, &'a [u8]>;
pub(super) type ReviewB = g::Msg<88, Arguments<REVIEW_REQUEST, B_FILE>>;
pub(super) type ReviewBInputs<'a> = g::Msg<89, &'a [u8]>;
pub(super) type ReviewBSubject = g::Msg<90, Arguments<REVIEW_SERVICE, B_FILE>>;
pub(super) type ReviewBUnavailable<'a> = g::Msg<91, &'a [u8]>;
pub(super) type ReviewBSampled = g::Msg<92, ()>;
pub(super) type ReviewedB<'a> = g::Msg<93, &'a [u8]>;
pub(super) type ReviewBRecord<'a> = g::Msg<94, &'a [u8]>;
pub(super) type TestB = g::Msg<95, Arguments<TEST_ENV, B_FILE>>;
pub(super) type TestBInputs<'a> = g::Msg<96, &'a [u8]>;
pub(super) type VersionedSuiteB = g::Msg<97, Arguments<TEST_LAB, B_FILE>>;
pub(super) type TestBUnavailable<'a> = g::Msg<98, &'a [u8]>;
pub(super) type TestBSampled = g::Msg<99, ()>;
pub(super) type TestedB<'a> = g::Msg<100, &'a [u8]>;

// B and the frontend use the same staging and registration choreography.
// The builder role, file contract and public operation labels distinguish the two.
macro_rules! service_release {
    ($module:ident, $builder:ident, $file:ident, $base:literal) => {
        pub(super) mod $module {
            use super::*;
            const BASE: u8 = $base;
            pub(crate) type Deploy = g::Msg<BASE, Arguments<STAGING_ENV, $file>>;
            pub(crate) type StageInputs<'a> = g::Msg<{ BASE + 1 }, &'a [u8]>;
            pub(crate) type StageReview<'a> = g::Msg<{ BASE + 2 }, &'a [u8]>;
            pub(crate) type ValidatedDeploy = g::Msg<{ BASE + 3 }, Arguments<STAGING_SERVICE, $file>>;
            pub(crate) type Unvalidated = g::Msg<{ BASE + 4 }, ()>;
            pub(crate) type StageSampled = g::Msg<{ BASE + 5 }, ()>;
            pub(crate) type Staged<'a> = g::Msg<{ BASE + 6 }, &'a [u8]>;
            pub(crate) type Rollback = g::Msg<{ BASE + 7 }, Arguments<OPS_VM, $file>>;
            pub(crate) type RolledBack<'a> = g::Msg<{ BASE + 8 }, &'a [u8]>;
            pub(crate) type Register = g::Msg<{ BASE + 9 }, Arguments<REGISTRY_FILE, $file>>;
            pub(crate) type InspectRegistration<'a> = g::Msg<{ BASE + 10 }, &'a [u8]>;
            pub(crate) type RegistrationInputs<'a> = g::Msg<{ BASE + 11 }, &'a [u8]>;
            pub(crate) type RegistrationSubject<'a> = g::Msg<{ BASE + 12 }, &'a [u8]>;
            pub(crate) type RegistrationTest<'a> = g::Msg<{ BASE + 13 }, &'a [u8]>;
            pub(crate) type DeploymentReceipt<'a> = g::Msg<{ BASE + 14 }, &'a [u8]>;
            pub(crate) type Publish = g::Msg<{ BASE + 15 }, Arguments<API_GATEWAY, $file>>;
            pub(crate) type RegistrationSampled = g::Msg<{ BASE + 16 }, ()>;
            pub(crate) type RegistrationResult<'a> = g::Msg<{ BASE + 17 }, &'a [u8]>;
            pub(crate) type Registered<'a> = g::Msg<{ BASE + 18 }, &'a [u8]>;
            pub(crate) const STAGE_CLOSED: u8 = BASE + 19;
            pub(crate) const REGISTRY_CLOSED: u8 = BASE + 20;

            pub(crate) fn deployment() -> impl Projectable {
                let deploy = g::seq(
                    g::send::<STAGING_ENV, API_STORE, Deploy>(),
                    g::seq(
                        g::send::<API_STORE, $builder, StageInputs>(),
                        g::seq(
                            g::send::<$builder, TEST_LAB, StageReview>(),
                            g::seq(
                                g::route(
                                    g::send::<TEST_LAB, STAGING_SERVICE, ValidatedDeploy>(),
                                    g::send::<TEST_LAB, STAGING_SERVICE, Unvalidated>(),
                                ),
                                g::par(
                                    g::seq(
                                        g::send::<STAGING_SERVICE, TEST_LAB, StageSampled>(),
                                        g::seq(
                                            g::send::<TEST_LAB, $builder, StageSampled>(),
                                            g::send::<$builder, API_STORE, StageSampled>(),
                                        ),
                                    ),
                                    g::send::<STAGING_SERVICE, STAGING_ENV, Staged>(),
                                ),
                            ),
                        ),
                    ),
                );
                let end = g::seq(
                    g::send::<STAGING_ENV, API_STORE, Closed<STAGE_CLOSED>>(),
                    g::seq(
                        g::send::<API_STORE, $builder, Closed<STAGE_CLOSED>>(),
                        g::seq(
                            g::send::<$builder, TEST_LAB, Closed<STAGE_CLOSED>>(),
                            g::send::<TEST_LAB, STAGING_SERVICE, Closed<STAGE_CLOSED>>(),
                        ),
                    ),
                );
                g::route(g::seq(deploy.roll(), end), end)
            }

            pub(crate) fn rollback() -> impl Projectable {
                g::seq(
                    g::send::<STAGING_ENV, STAGING_SERVICE, Rollback>(),
                    g::send::<STAGING_SERVICE, STAGING_ENV, RolledBack>(),
                )
            }

            pub(crate) fn registration() -> impl Projectable {
                let register = g::seq(
                    g::send::<REGISTRY_FILE, GATEWAY_OWNER, Register>(),
                    g::seq(
                        g::send::<GATEWAY_OWNER, API_STORE, InspectRegistration>(),
                        g::seq(
                            g::send::<API_STORE, $builder, RegistrationInputs>(),
                            g::seq(
                                g::send::<$builder, TEST_LAB, RegistrationSubject>(),
                                g::seq(
                                    g::send::<TEST_LAB, STAGING_SERVICE, RegistrationTest>(),
                                    g::seq(
                                        g::seq(
                                            g::send::<STAGING_SERVICE, API_STORE, DeploymentReceipt>(),
                                            g::send::<API_GATEWAY, API_STORE, Publish>(),
                                        ),
                                        g::par(
                                            g::send::<API_STORE, $builder, RegistrationSampled>(),
                                            g::seq(
                                                g::send::<API_STORE, API_GATEWAY, RegistrationResult>(),
                                                g::send::<GATEWAY_OWNER, REGISTRY_FILE, Registered>(),
                                            ),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    ),
                );
                let end = g::seq(
                    g::send::<REGISTRY_FILE, GATEWAY_OWNER, Closed<REGISTRY_CLOSED>>(),
                    g::seq(
                        g::send::<GATEWAY_OWNER, API_STORE, Closed<REGISTRY_CLOSED>>(),
                        g::seq(
                            g::send::<API_STORE, $builder, Closed<REGISTRY_CLOSED>>(),
                            g::seq(
                                g::send::<$builder, TEST_LAB, Closed<REGISTRY_CLOSED>>(),
                                g::send::<TEST_LAB, STAGING_SERVICE, Closed<REGISTRY_CLOSED>>(),
                            ),
                        ),
                    ),
                );
                g::route(g::seq(register.roll(), end), end)
            }
        }
    };
}
service_release!(backend_release, BUILDER_B, B_FILE, 101);
service_release!(frontend_release, BUILDER_UI, UI_FILE, 145);

pub(super) type BuildUi = g::Msg<122, Arguments<UI_FILE>>;
pub(super) type VersionedUi = g::Msg<123, Arguments<BUILDER_UI>>;
pub(super) type MissingUiInputs = g::Msg<124, ()>;
pub(super) type BuildUiSampled = g::Msg<125, ()>;
pub(super) type BuiltUi<'a> = g::Msg<126, &'a [u8]>;
pub(super) type ReviewUi = g::Msg<127, Arguments<REVIEW_REQUEST, UI_FILE>>;
pub(super) type ReviewUiInputs<'a> = g::Msg<128, &'a [u8]>;
pub(super) type ReviewUiSubject = g::Msg<129, Arguments<REVIEW_SERVICE, UI_FILE>>;
pub(super) type ReviewUiUnavailable<'a> = g::Msg<130, &'a [u8]>;
pub(super) type ReviewUiSampled = g::Msg<131, ()>;
pub(super) type ReviewedUi<'a> = g::Msg<132, &'a [u8]>;
pub(super) type ReviewUiRecord<'a> = g::Msg<133, &'a [u8]>;
pub(super) type TestUi = g::Msg<138, Arguments<TEST_ENV, UI_FILE>>;
pub(super) type TestUiInputs<'a> = g::Msg<139, &'a [u8]>;
pub(super) type VersionedSuiteUi = g::Msg<140, Arguments<TEST_LAB, UI_FILE>>;
pub(super) type TestUiUnavailable<'a> = g::Msg<141, &'a [u8]>;
pub(super) type TestUiSampled = g::Msg<142, ()>;
pub(super) type TestedUi<'a> = g::Msg<143, &'a [u8]>;
pub(super) const UI_TEST_CLOSED: u8 = 144;
pub(super) const UI_BUILD_CLOSED: u8 = 135;
pub(super) const UI_REVIEW_CLOSED: u8 = 136;
pub(super) type ReviewFileClosed = g::Msg<137, ()>;
pub(super) type UiRegistryReturned = g::Msg<134, ()>;

pub(super) type Deploy = g::Msg<64, Arguments<STAGING_ENV>>;
pub(super) type DeployBuild<'a> = g::Msg<65, &'a [u8]>;
pub(super) type DeployReview<'a> = g::Msg<66, &'a [u8]>;
pub(super) type ValidatedDeploy = g::Msg<67, Arguments<STAGING_SERVICE>>;
pub(super) type Unvalidated = g::Msg<68, ()>;
pub(super) type StageSampled = g::Msg<69, ()>;
pub(super) type Staged<'a> = g::Msg<70, &'a [u8]>;
pub(super) type Rollback = g::Msg<71, Arguments<OPS_VM>>;
pub(super) type RolledBack<'a> = g::Msg<72, &'a [u8]>;

pub(super) type Test = g::Msg<56, Arguments<TEST_ENV>>;
pub(super) type TestBuild<'a> = g::Msg<57, &'a [u8]>;
pub(super) type Recorded = g::Msg<58, ()>;
pub(super) type VersionedSuite = g::Msg<59, Arguments<TEST_LAB>>;
pub(super) type TestUnavailable<'a> = g::Msg<60, &'a [u8]>;
pub(super) type TestSampled = g::Msg<61, ()>;
pub(super) type ReviewRecord<'a> = g::Msg<63, &'a [u8]>;
pub(super) type Tested<'a> = g::Msg<62, &'a [u8]>;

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
pub(super) type CandidateB<'a> = g::Msg<194, &'a [u8]>;
pub(super) type CandidateUi<'a> = g::Msg<195, &'a [u8]>;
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

const fn material(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::readable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    )
}

fn notice_metadata<const FILE: u8, const DATA: u8>() -> impl Projectable + Copy {
    let exit = g::send::<FILE, DATA, FileExit>();
    let read = g::seq(
        g::send::<FILE, DATA, hibana_wasip1_runtime::protocol::FdReadReqMsg>(),
        g::send::<DATA, FILE, hibana_wasip1_runtime::protocol::FdReadRetMsg>(),
    );
    g::route(
        g::seq(g::route(file_metadata::<FILE, DATA>(), read).roll(), exit),
        exit,
    )
}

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
pub(super) const A_FILES: [ChoreoFsObject<'static>; 8] = [
    operation(b"service/implement_backend", 4),
    ChoreoFsObject::readable(
        b"service/schema",
        ObjectId(5),
        FdSpec::new(5, 2),
        b"",
        FdBinding::read(FdReadRow::Base),
    ),
    operation(b"service/define_api", 6),
    material(b"service/test_result/service_a", 7),
    material(b"service/test_result/service_b", 8),
    material(b"service/test_result/frontend_dev", 9),
    material(b"service/rollback_result/service_a", 10),
    material(b"service/review_result/service_a", 11),
];
pub(super) const UI_FILES: [ChoreoFsObject<'static>; 10] = [
    operation(b"service/define_api", 4),
    operation(b"service/implement_frontend", 5),
    material(b"service/schema", 6),
    material(b"service/test_result/service_a", 7),
    material(b"service/test_result/service_b", 8),
    material(b"service/test_result/frontend_dev", 9),
    material(b"service/rollback_result/service_a", 10),
    material(b"service/rollback_result/service_b", 11),
    material(b"service/rollback_result/frontend_dev", 12),
    material(b"service/review_result/frontend_dev", 13),
];
pub(super) const B_FILES: [ChoreoFsObject<'static>; 9] = [
    operation(b"service/define_api", 4),
    operation(b"service/implement_backend", 5),
    material(b"service/schema", 6),
    material(b"service/test_result/service_a", 7),
    material(b"service/test_result/service_b", 8),
    material(b"service/test_result/frontend_dev", 9),
    material(b"service/rollback_result/service_a", 10),
    material(b"service/rollback_result/service_b", 11),
    material(b"service/review_result/service_b", 12),
];
pub(super) const STAGE_FILES: [ChoreoFsObject<'static>; 12] = [
    operation(b"service/deploy_service/service_a", 4),
    operation(b"service/rollback_service/service_a", 5),
    operation(b"service/register_service/service_a", 6),
    operation(b"service/deploy_service/service_b", 7),
    operation(b"service/rollback_service/service_b", 8),
    operation(b"service/register_service/service_b", 9),
    operation(b"service/deploy_service/frontend_dev", 10),
    operation(b"service/rollback_service/frontend_dev", 11),
    operation(b"service/register_service/frontend_dev", 12),
    material(b"service/test_result/service_a", 13),
    material(b"service/test_result/service_b", 14),
    material(b"service/test_result/frontend_dev", 15),
];

pub(super) const TEST_FILES: [ChoreoFsObject<'static>; 4] = [
    operation(b"service/run_integration_tests/service_a", 4),
    material(b"service/reviews", 5),
    operation(b"service/run_integration_tests/service_b", 6),
    operation(b"service/run_integration_tests/frontend_dev", 7),
];
pub(super) const REVIEW_FILES: [ChoreoFsObject<'static>; 5] = [
    material(b"service/candidates", 4),
    material(b"service/api_edits", 5),
    operation(b"service/code_review/service_a", 6),
    operation(b"service/code_review/service_b", 7),
    operation(b"service/code_review/frontend_dev", 8),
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
    let test_a_reports = g::par(
        g::send::<A_TEST_RESULTS, A_NOTICE_DATA, TestAForA>(),
        g::par(
            g::send::<A_TEST_RESULTS, B_NOTICE_DATA, TestAForB>(),
            g::par(
                g::send::<A_TEST_RESULTS, UI_NOTICE_DATA, TestAForUi>(),
                g::send::<A_TEST_RESULTS, OPS_NOTICE_DATA, TestAForOps>(),
            ),
        ),
    );
    let test_b_reports = g::par(
        g::send::<B_TEST_RESULTS, A_NOTICE_DATA, TestBForA>(),
        g::par(
            g::send::<B_TEST_RESULTS, B_NOTICE_DATA, TestBForB>(),
            g::par(
                g::send::<B_TEST_RESULTS, UI_NOTICE_DATA, TestBForUi>(),
                g::send::<B_TEST_RESULTS, OPS_NOTICE_DATA, TestBForOps>(),
            ),
        ),
    );
    let test_ui_reports = g::par(
        g::send::<UI_TEST_RESULTS, A_NOTICE_DATA, TestUiForA>(),
        g::par(
            g::send::<UI_TEST_RESULTS, B_NOTICE_DATA, TestUiForB>(),
            g::par(
                g::send::<UI_TEST_RESULTS, UI_NOTICE_DATA, TestUiForUi>(),
                g::send::<UI_TEST_RESULTS, OPS_NOTICE_DATA, TestUiForOps>(),
            ),
        ),
    );
    let rollback_a_reports = g::par(
        g::send::<A_ROLLBACK_RESULTS, A_NOTICE_DATA, RollbackAForA>(),
        g::par(
            g::send::<A_ROLLBACK_RESULTS, B_NOTICE_DATA, RollbackAForB>(),
            g::send::<A_ROLLBACK_RESULTS, UI_NOTICE_DATA, RollbackAForUi>(),
        ),
    );
    let rollback_b_reports = g::par(
        g::send::<B_ROLLBACK_RESULTS, B_NOTICE_DATA, RollbackBForB>(),
        g::send::<B_ROLLBACK_RESULTS, UI_NOTICE_DATA, RollbackBForUi>(),
    );
    let rollback_ui_reports = g::send::<STAGING_SERVICE, UI_NOTICE_DATA, RollbackUiForUi>();
    let build_a = g::seq(
        g::send::<A_FILE, BUILDER_A, Implement>(),
        g::seq(
            g::send::<BUILDER_A, REVIEW_DATA, Candidate>(),
            g::send::<REVIEW_DATA, A_FILE, Implemented>(),
        ),
    );
    let prepare = g::seq(
        g::send::<DATABASE, MIGRATOR, Migrate>(),
        g::par(
            g::seq(
                g::send::<MIGRATOR, BUILDER_A, SchemaReady>(),
                build_a.roll(),
            ),
            g::par(
                g::send::<MIGRATOR, DATABASE, Migrated>(),
                g::par(
                    g::send::<MIGRATOR, A_FILE, SchemaNotice>(),
                    g::par(
                        g::send::<MIGRATOR, B_NOTICE_DATA, SchemaForB>(),
                        g::send::<MIGRATOR, UI_NOTICE_DATA, SchemaForUi>(),
                    ),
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
        g::seq(
            g::send::<API_STORE, REVIEW_DATA, ApiRevision>(),
            g::send::<REVIEW_DATA, API_GATEWAY, Stored>(),
        ),
    );
    let retire = g::seq(
        g::send::<API_GATEWAY, API_STORE, Closed<API_STORE>>(),
        g::send::<API_STORE, REVIEW_DATA, Closed<API_STORE>>(),
    );
    let edits = g::route(g::seq(write.roll(), retire), retire);
    let db_exit = g::send::<DATABASE, DB_DATA, FileExit>();
    let review_io = g::par(
        notice_metadata::<REVIEW_FILE, REVIEW_DATA>(),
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
                g::seq(
                    g::send::<REVIEW_SERVICE, API_STORE, Sampled>(),
                    g::par(
                        g::send::<API_STORE, BUILDER_A, Sampled>(),
                        g::seq(
                            g::send::<REVIEW_SERVICE, API_STORE, ReviewRecord>(),
                            g::seq(
                                g::send::<API_STORE, REVIEW_SERVICE, Recorded>(),
                                g::seq(
                                    g::send::<REVIEW_SERVICE, A_NOTICE_DATA, ReviewRecord>(),
                                    g::send::<REVIEW_SERVICE, REVIEW_REQUEST, Reviewed>(),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let review_end = g::seq(
        g::send::<REVIEW_REQUEST, BUILDER_A, Closed<REVIEW_SERVICE>>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, Closed<REVIEW_SERVICE>>(),
            g::seq(
                g::send::<API_STORE, REVIEW_SERVICE, Closed<REVIEW_SERVICE>>(),
                g::par(
                    g::send::<REVIEW_SERVICE, A_NOTICE_DATA, Closed<A_NOTICE_DATA>>(),
                    g::send::<REVIEW_SERVICE, INBOX_DATA, Closed<REVIEW_SERVICE>>(),
                ),
            ),
        ),
    );
    let reviews = g::route(
        g::seq(
            g::seq(
                review,
                g::send::<REVIEW_SERVICE, INBOX_DATA, ReviewRecord>(),
            )
            .roll(),
            review_end,
        ),
        review_end,
    );
    let test = g::seq(
        g::send::<TEST_ENV, BUILDER_A, Test>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, TestBuild>(),
            g::seq(
                g::route(
                    g::send::<API_STORE, TEST_LAB, VersionedSuite>(),
                    g::send::<API_STORE, TEST_LAB, TestUnavailable>(),
                ),
                g::par(
                    g::seq(
                        g::send::<TEST_LAB, API_STORE, TestSampled>(),
                        g::send::<API_STORE, BUILDER_A, TestSampled>(),
                    ),
                    g::send::<TEST_LAB, TEST_ENV, Tested>(),
                ),
            ),
        ),
    );
    let stop_testing = g::seq(
        g::send::<TEST_ENV, BUILDER_A, Closed<TEST_LAB>>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, Closed<TEST_LAB>>(),
            g::send::<API_STORE, TEST_LAB, Closed<TEST_LAB>>(),
        ),
    );
    let test_b = g::seq(
        g::send::<TEST_ENV, API_STORE, TestB>(),
        g::seq(
            g::send::<API_STORE, BUILDER_B, TestBInputs>(),
            g::seq(
                g::route(
                    g::send::<BUILDER_B, TEST_LAB, VersionedSuiteB>(),
                    g::send::<BUILDER_B, TEST_LAB, TestBUnavailable>(),
                ),
                g::par(
                    g::seq(
                        g::send::<TEST_LAB, BUILDER_B, TestBSampled>(),
                        g::send::<BUILDER_B, API_STORE, TestBSampled>(),
                    ),
                    g::send::<TEST_LAB, TEST_ENV, TestedB>(),
                ),
            ),
        ),
    );
    let end_test_b = g::seq(
        g::send::<TEST_ENV, API_STORE, Closed<TEST_ENV>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_B, Closed<TEST_ENV>>(),
            g::send::<BUILDER_B, TEST_LAB, Closed<TEST_ENV>>(),
        ),
    );
    let test_ui = g::seq(
        g::send::<TEST_ENV, API_STORE, TestUi>(),
        g::seq(
            g::send::<API_STORE, BUILDER_UI, TestUiInputs>(),
            g::seq(
                g::route(
                    g::send::<BUILDER_UI, TEST_LAB, VersionedSuiteUi>(),
                    g::send::<BUILDER_UI, TEST_LAB, TestUiUnavailable>(),
                ),
                g::par(
                    g::seq(
                        g::send::<TEST_LAB, BUILDER_UI, TestUiSampled>(),
                        g::send::<BUILDER_UI, API_STORE, TestUiSampled>(),
                    ),
                    g::send::<TEST_LAB, TEST_ENV, TestedUi>(),
                ),
            ),
        ),
    );
    let end_test_ui = g::seq(
        g::send::<TEST_ENV, API_STORE, Closed<UI_TEST_CLOSED>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_UI, Closed<UI_TEST_CLOSED>>(),
            g::send::<BUILDER_UI, TEST_LAB, Closed<UI_TEST_CLOSED>>(),
        ),
    );
    let test_file_exit = g::send::<TEST_ENV, TEST_DATA, FileExit>();
    let inbox = notice_metadata::<TEST_INBOX, INBOX_DATA>();
    let tester = g::par(
        g::par(
            g::seq(g::route(test, stop_testing), test_a_reports).roll(),
            g::par(
                g::seq(g::route(test_b, end_test_b), test_b_reports).roll(),
                g::seq(g::route(test_ui, end_test_ui), test_ui_reports).roll(),
            ),
        ),
        g::par(
            g::route(
                g::seq(
                    file_metadata::<TEST_ENV, TEST_DATA>().roll(),
                    test_file_exit,
                ),
                test_file_exit,
            ),
            g::seq(
                private_io::<TEST_VM, TEST_IO>(),
                g::send::<TEST_VM, TEST_IO, Exit>(),
            ),
        ),
    );
    let deploy = g::seq(
        g::seq(
            g::send::<STAGING_ENV, BUILDER_A, Deploy>(),
            g::send::<BUILDER_A, API_STORE, DeployBuild>(),
        ),
        g::seq(
            g::send::<API_STORE, TEST_LAB, DeployReview>(),
            g::seq(
                g::route(
                    g::send::<TEST_LAB, STAGING_SERVICE, ValidatedDeploy>(),
                    g::send::<TEST_LAB, STAGING_SERVICE, Unvalidated>(),
                ),
                g::par(
                    g::seq(
                        g::send::<STAGING_SERVICE, TEST_LAB, StageSampled>(),
                        g::seq(
                            g::send::<TEST_LAB, API_STORE, StageSampled>(),
                            g::send::<API_STORE, BUILDER_A, StageSampled>(),
                        ),
                    ),
                    g::send::<STAGING_SERVICE, STAGING_ENV, Staged>(),
                ),
            ),
        ),
    );
    let rollback_a = g::seq(
        g::send::<STAGING_ENV, STAGING_SERVICE, Rollback>(),
        g::send::<STAGING_SERVICE, STAGING_ENV, RolledBack>(),
    );
    let rollback_b = backend_release::rollback();
    let rollback_ui = frontend_release::rollback();
    let register = g::seq(
        g::send::<REGISTRY_FILE, BUILDER_A, Register>(),
        g::seq(
            g::send::<BUILDER_A, GATEWAY_OWNER, RegisterBuild>(),
            g::seq(
                g::send::<GATEWAY_OWNER, API_STORE, InspectRegistration>(),
                g::seq(
                    g::send::<API_STORE, TEST_LAB, RegistrationSubject>(),
                    g::seq(
                        g::send::<TEST_LAB, STAGING_SERVICE, RegistrationTest>(),
                        g::seq(
                            g::seq(
                                g::send::<STAGING_SERVICE, API_STORE, DeploymentReceipt>(),
                                g::send::<API_GATEWAY, API_STORE, Publish>(),
                            ),
                            g::par(
                                g::send::<API_STORE, BUILDER_A, RegistrationSampled>(),
                                g::seq(
                                    g::send::<API_STORE, API_GATEWAY, RegistrationResult>(),
                                    g::send::<GATEWAY_OWNER, REGISTRY_FILE, Registered>(),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let register_end = g::seq(
        g::send::<REGISTRY_FILE, BUILDER_A, Closed<REGISTRY_FILE>>(),
        g::seq(
            g::send::<BUILDER_A, GATEWAY_OWNER, Closed<REGISTRY_FILE>>(),
            g::seq(
                g::send::<GATEWAY_OWNER, API_STORE, Closed<REGISTRY_FILE>>(),
                g::seq(
                    g::send::<API_STORE, TEST_LAB, Closed<REGISTRY_FILE>>(),
                    g::send::<TEST_LAB, STAGING_SERVICE, Closed<REGISTRY_FILE>>(),
                ),
            ),
        ),
    );
    let registry_exit = g::send::<REGISTRY_FILE, REGISTRY_DATA, FileExit>();
    let registry = g::par(
        g::par(
            g::route(g::seq(register.roll(), register_end), register_end),
            g::par(
                backend_release::registration(),
                frontend_release::registration(),
            ),
        ),
        g::route(
            g::seq(
                file_metadata::<REGISTRY_FILE, REGISTRY_DATA>().roll(),
                registry_exit,
            ),
            registry_exit,
        ),
    );
    let stage_end = g::seq(
        g::send::<STAGING_ENV, BUILDER_A, Closed<STAGING_SERVICE>>(),
        g::seq(
            g::send::<BUILDER_A, API_STORE, Closed<STAGING_SERVICE>>(),
            g::seq(
                g::send::<API_STORE, TEST_LAB, Closed<STAGING_SERVICE>>(),
                g::send::<TEST_LAB, STAGING_SERVICE, Closed<STAGING_SERVICE>>(),
            ),
        ),
    );
    let file_end = g::send::<STAGING_ENV, STAGE_DATA, FileExit>();
    let rollback_a_end = g::send::<STAGING_ENV, STAGING_SERVICE, Closed<STAGING_ENV>>();
    let rollback_b_end = g::send::<STAGING_ENV, STAGING_SERVICE, Closed<ROLLBACK_B_CLOSED>>();
    let rollback_ui_end = g::send::<STAGING_ENV, STAGING_SERVICE, Closed<ROLLBACK_UI_CLOSED>>();
    let staging = g::par(
        g::par(
            g::par(
                g::route(g::seq(deploy.roll(), stage_end), stage_end),
                g::par(
                    backend_release::deployment(),
                    frontend_release::deployment(),
                ),
            ),
            g::par(
                g::seq(g::route(rollback_a, rollback_a_end), rollback_a_reports).roll(),
                g::par(
                    g::seq(g::route(rollback_b, rollback_b_end), rollback_b_reports).roll(),
                    g::seq(g::route(rollback_ui, rollback_ui_end), rollback_ui_reports).roll(),
                ),
            ),
        ),
        g::par(
            g::route(
                g::seq(file_metadata::<STAGING_ENV, STAGE_DATA>().roll(), file_end),
                file_end,
            ),
            g::seq(
                private_io::<OPS_VM, OPS_IO>(),
                g::send::<OPS_VM, OPS_IO, Exit>(),
            ),
        ),
    );
    let build_b = g::seq(
        g::send::<B_FILE, API_STORE, BuildB>(),
        g::seq(
            g::route(
                g::send::<API_STORE, BUILDER_B, VersionedB>(),
                g::send::<API_STORE, BUILDER_B, NoRelease>(),
            ),
            g::par(
                g::send::<BUILDER_B, API_STORE, BuildBSampled>(),
                g::seq(
                    g::send::<BUILDER_B, REVIEW_DATA, CandidateB>(),
                    g::send::<REVIEW_DATA, B_FILE, BuiltB>(),
                ),
            ),
        ),
    );
    let end_b = g::seq(
        g::send::<B_FILE, API_STORE, Closed<BUILDER_B>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_B, Closed<BUILDER_B>>(),
            g::send::<BUILDER_B, REVIEW_DATA, Closed<BUILDER_B>>(),
        ),
    );
    let build_ui = g::seq(
        g::send::<UI_FILE, API_STORE, BuildUi>(),
        g::seq(
            g::route(
                g::send::<API_STORE, BUILDER_UI, VersionedUi>(),
                g::send::<API_STORE, BUILDER_UI, MissingUiInputs>(),
            ),
            g::par(
                g::send::<BUILDER_UI, API_STORE, BuildUiSampled>(),
                g::seq(
                    g::send::<BUILDER_UI, REVIEW_DATA, CandidateUi>(),
                    g::send::<REVIEW_DATA, UI_FILE, BuiltUi>(),
                ),
            ),
        ),
    );
    let end_ui = g::seq(
        g::send::<UI_FILE, API_STORE, Closed<UI_BUILD_CLOSED>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_UI, Closed<UI_BUILD_CLOSED>>(),
            g::send::<BUILDER_UI, REVIEW_DATA, Closed<UI_BUILD_CLOSED>>(),
        ),
    );
    let review_b = g::seq(
        g::send::<REVIEW_REQUEST, API_STORE, ReviewB>(),
        g::seq(
            g::send::<API_STORE, BUILDER_B, ReviewBInputs>(),
            g::seq(
                g::route(
                    g::send::<BUILDER_B, DEPENDENT_REVIEW, ReviewBSubject>(),
                    g::send::<BUILDER_B, DEPENDENT_REVIEW, ReviewBUnavailable>(),
                ),
                g::seq(
                    g::send::<DEPENDENT_REVIEW, BUILDER_B, ReviewBSampled>(),
                    g::par(
                        g::send::<BUILDER_B, API_STORE, ReviewBSampled>(),
                        g::seq(
                            g::send::<DEPENDENT_REVIEW, BUILDER_B, ReviewBRecord>(),
                            g::par(
                                g::seq(
                                    g::send::<BUILDER_B, B_NOTICE_DATA, ReviewBRecord>(),
                                    g::send::<BUILDER_B, REVIEW_REQUEST, ReviewedB>(),
                                ),
                                g::send::<DEPENDENT_REVIEW, INBOX_DATA, ReviewedB>(),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let review_ui = g::seq(
        g::send::<REVIEW_REQUEST, API_STORE, ReviewUi>(),
        g::seq(
            g::send::<API_STORE, BUILDER_UI, ReviewUiInputs>(),
            g::seq(
                g::route(
                    g::send::<BUILDER_UI, DEPENDENT_REVIEW, ReviewUiSubject>(),
                    g::send::<BUILDER_UI, DEPENDENT_REVIEW, ReviewUiUnavailable>(),
                ),
                g::seq(
                    g::send::<DEPENDENT_REVIEW, BUILDER_UI, ReviewUiSampled>(),
                    g::par(
                        g::send::<BUILDER_UI, API_STORE, ReviewUiSampled>(),
                        g::seq(
                            g::send::<DEPENDENT_REVIEW, BUILDER_UI, ReviewUiRecord>(),
                            g::par(
                                g::seq(
                                    g::send::<BUILDER_UI, UI_NOTICE_DATA, ReviewUiRecord>(),
                                    g::send::<BUILDER_UI, REVIEW_REQUEST, ReviewedUi>(),
                                ),
                                g::send::<DEPENDENT_REVIEW, INBOX_DATA, ReviewedUi>(),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let end_review_b = g::seq(
        g::send::<REVIEW_REQUEST, API_STORE, Closed<DEPENDENT_REVIEW>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_B, Closed<DEPENDENT_REVIEW>>(),
            g::seq(
                g::send::<BUILDER_B, DEPENDENT_REVIEW, Closed<DEPENDENT_REVIEW>>(),
                g::par(
                    g::send::<BUILDER_B, B_NOTICE_DATA, Closed<B_NOTICE_DATA>>(),
                    g::send::<DEPENDENT_REVIEW, INBOX_DATA, Closed<DEPENDENT_REVIEW>>(),
                ),
            ),
        ),
    );
    let end_review_ui = g::seq(
        g::send::<REVIEW_REQUEST, API_STORE, Closed<UI_REVIEW_CLOSED>>(),
        g::seq(
            g::send::<API_STORE, BUILDER_UI, Closed<UI_REVIEW_CLOSED>>(),
            g::seq(
                g::send::<BUILDER_UI, DEPENDENT_REVIEW, Closed<UI_REVIEW_CLOSED>>(),
                g::par(
                    g::send::<BUILDER_UI, UI_NOTICE_DATA, Closed<UI_NOTICE_DATA>>(),
                    g::send::<DEPENDENT_REVIEW, INBOX_DATA, Closed<UI_REVIEW_CLOSED>>(),
                ),
            ),
        ),
    );
    let dependent_reviews = g::seq(
        g::par(
            g::route(g::seq(review_b.roll(), end_review_b), end_review_b),
            g::route(g::seq(review_ui.roll(), end_review_ui), end_review_ui),
        ),
        g::send::<REVIEW_REQUEST, DEPENDENT_REVIEW, ReviewFileClosed>(),
    );
    let inbox_files = g::par(
        notice_metadata::<A_NOTICES, A_NOTICE_DATA>(),
        g::par(
            notice_metadata::<B_NOTICES, B_NOTICE_DATA>(),
            g::par(
                notice_metadata::<UI_NOTICES, UI_NOTICE_DATA>(),
                notice_metadata::<OPS_NOTICES, OPS_NOTICE_DATA>(),
            ),
        ),
    );
    let guests = g::par(
        g::seq(
            g::par(prepare, editor_io::<A_FILE, A_DATA, A_VM, A_IO, A_CLOSED>()),
            g::seq(
                g::send::<A_VM, A_DATA, Loan<A_FILE>>(),
                g::seq(
                    g::send::<A_DATA, BUILDER_A, Closed<BUILD_CLOSED>>(),
                    g::send::<BUILDER_A, REVIEW_DATA, Closed<BUILD_CLOSED>>(),
                ),
            ),
        ),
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
            g::par(
                g::seq(
                    g::par(
                        editor_io::<B_FILE, B_DATA, B_VM, B_IO, B_CLOSED>(),
                        g::route(g::seq(build_b.roll(), end_b), end_b),
                    ),
                    g::send::<B_VM, A_DATA, Loan<B_FILE>>(),
                ),
                g::seq(
                    g::par(
                        editor_io::<UI_FILE, UI_DATA, UI_VM, UI_IO, UI_CLOSED>(),
                        g::route(g::seq(build_ui.roll(), end_ui), end_ui),
                    ),
                    g::send::<UI_VM, A_DATA, Loan<UI_FILE>>(),
                ),
            ),
        ),
    );
    let notice_grants = g::par(
        g::send::<A_NOTICE_DATA, A_VM, Loan<A_NOTICES>>(),
        g::par(
            g::send::<B_NOTICE_DATA, B_VM, Loan<B_NOTICES>>(),
            g::par(
                g::send::<UI_NOTICE_DATA, UI_VM, Loan<UI_NOTICES>>(),
                g::send::<OPS_NOTICE_DATA, OPS_VM, Loan<OPS_NOTICES>>(),
            ),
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
    let grants = g::par(notice_grants, grants);
    let platform = g::seq(
        g::par(
            g::par(
                g::par(
                    grants,
                    g::seq(
                        g::seq(
                            g::send::<STAGE_DATA, STAGING_SERVICE, Loan<A_ROLLBACK_RESULTS>>(),
                            g::seq(
                                g::send::<STAGE_DATA, STAGING_SERVICE, Loan<B_ROLLBACK_RESULTS>>(),
                                g::send::<STAGE_DATA, OPS_VM, Loan<STAGING_ENV>>(),
                            ),
                        ),
                        g::send::<REGISTRY_DATA, OPS_VM, Loan<REGISTRY_FILE>>(),
                    ),
                ),
                g::seq(
                    g::send::<REVIEW_DATA, REVIEW_VM, Loan<REVIEW_FILE>>(),
                    g::send::<REQUEST_DATA, REVIEW_VM, Loan<REVIEW_REQUEST>>(),
                ),
            ),
            g::par(
                g::send::<API_STORE, GATEWAY_OWNER, Loan<API_GATEWAY>>(),
                g::seq(
                    g::seq(
                        g::send::<TEST_DATA, TEST_LAB, Loan<A_TEST_RESULTS>>(),
                        g::seq(
                            g::send::<TEST_DATA, TEST_LAB, Loan<B_TEST_RESULTS>>(),
                            g::seq(
                                g::send::<TEST_DATA, TEST_LAB, Loan<UI_TEST_RESULTS>>(),
                                g::send::<TEST_DATA, TEST_VM, Loan<TEST_ENV>>(),
                            ),
                        ),
                    ),
                    g::send::<INBOX_DATA, TEST_VM, Loan<TEST_INBOX>>(),
                ),
            ),
        ),
        g::seq(
            g::par(
                g::par(
                    g::par(
                        edits,
                        g::par(
                            inbox_files,
                            g::par(g::par(staging, registry), g::par(tester, inbox)),
                        ),
                    ),
                    g::par(
                        review_io,
                        g::par(request_io, g::par(reviews, dependent_reviews)),
                    ),
                ),
                g::seq(
                    guests,
                    g::send::<A_DATA, GATEWAY_OWNER, Closed<GATEWAY_OWNER>>(),
                ),
            ),
            g::par(
                g::seq(
                    g::send::<OPS_VM, A_DATA, Loan<REGISTRY_FILE>>(),
                    g::seq(
                        g::send::<A_DATA, GATEWAY_OWNER, Closed<REGISTRY_DATA>>(),
                        g::seq(
                            g::send::<GATEWAY_OWNER, API_STORE, Loan<API_GATEWAY>>(),
                            g::par(
                                g::send::<API_STORE, BUILDER_B, Closed<API_STORE>>(),
                                g::send::<API_STORE, BUILDER_UI, UiRegistryReturned>(),
                            ),
                        ),
                    ),
                ),
                g::seq(
                    g::par(
                        g::send::<REVIEW_VM, REQUEST_DATA, Loan<REVIEW_REQUEST>>(),
                        g::par(
                            g::send::<TEST_VM, REQUEST_DATA, Loan<TEST_ENV>>(),
                            g::seq(
                                g::send::<OPS_VM, STAGING_SERVICE, Loan<STAGING_ENV>>(),
                                g::send::<STAGING_SERVICE, REQUEST_DATA, Closed<STAGING_SERVICE>>(),
                            ),
                        ),
                    ),
                    g::seq(
                        g::send::<REQUEST_DATA, BUILDER_A, Closed<REQUEST_DATA>>(),
                        g::send::<BUILDER_A, TEST_LAB, Closed<REQUEST_DATA>>(),
                    ),
                ),
            ),
        ),
    );
    g::seq(
        platform,
        g::par(
            g::par(
                g::send::<REQUEST_DATA, REVIEW_DATA, ReviewInputsClosed>(),
                g::send::<REQUEST_DATA, INBOX_DATA, TestInputsClosed>(),
            ),
            g::par(
                g::par(
                    g::send::<REQUEST_DATA, A_NOTICE_DATA, ANoticesClosed>(),
                    g::send::<REQUEST_DATA, B_NOTICE_DATA, BNoticesClosed>(),
                ),
                g::par(
                    g::send::<REQUEST_DATA, UI_NOTICE_DATA, UiNoticesClosed>(),
                    g::send::<REQUEST_DATA, OPS_NOTICE_DATA, OpsNoticesClosed>(),
                ),
            ),
        ),
    )
}
