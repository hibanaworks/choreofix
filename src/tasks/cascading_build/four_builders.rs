//! The four 10H builders share two build slots and four physical inputs.
use crate::shell::imp::review_reply::ReviewReply;
use crate::shell::{
    ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::service::{PairedEffects, ReceivedEffects, SimulatorOperation},
};
use core::cell::Cell;
use hibana::runtime::resolver::{DecisionArm, ResolverError, ResolverRef};
use hibana::{
    Endpoint, g,
    runtime::{
        program::{Projectable, project},
        wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use serde_json::Value;

const MOUNT: u8 = 0;
const RACK: u8 = 1;
const BUILDERS: u8 = 2;
const FILE_A: u8 = 3;
const FILE_B: u8 = 4;
const FILE_C: u8 = 5;
const FILE_D: u8 = 6;
pub(super) const CORE: u8 = 7;
pub(super) const CONFIG: u8 = 8;
pub(super) const MODELS: u8 = 9;
pub(super) const API: u8 = 10;
const SLOT_0: u8 = 11;
const SLOT_1: u8 = 12;
const A: u8 = 13;
const B: u8 = 14;
const C: u8 = 15;
const D: u8 = 16;
pub(super) const EFFECT_A: u8 = 17;
pub(super) const EFFECT_B: u8 = 18;
pub(super) const EFFECT_C: u8 = 19;
pub(super) const EFFECT_D: u8 = 20;
const CORE_STORE: u8 = 21;
const CONFIG_STORE: u8 = 22;
const MODELS_STORE: u8 = 23;
const API_STORE: u8 = 24;
const SLOT_0_STORE: u8 = 25;
const SLOT_1_STORE: u8 = 26;
const A_VM: u8 = 27;
const B_VM: u8 = 28;
const C_VM: u8 = 29;
const D_VM: u8 = 30;
const A_IO: u8 = 31;
const B_IO: u8 = 32;
const C_IO: u8 = 33;
const D_IO: u8 = 34;
const A_DATA: u8 = 35;
const B_DATA: u8 = 36;
const C_DATA: u8 = 37;
const D_DATA: u8 = 38;
const VERIFY_A: u8 = 39;
const INSPECTOR: u8 = 40;
const VERIFY_VM: u8 = 45;
const VERIFY_IO: u8 = 46;
const DATA_A: u8 = 47;
const VERIFY_B: u8 = 48;
const VERIFY_C: u8 = 49;
const VERIFY_D: u8 = 50;
const DATA_B: u8 = 51;
const DATA_C: u8 = 52;
const DATA_D: u8 = 53;
const TEST_A: u8 = 55;
const TEST_B: u8 = 56;
const TEST_C: u8 = 57;
const TEST_D: u8 = 58;
const TESTER: u8 = 59;
const TEST_VM: u8 = 60;
const TEST_IO: u8 = 61;
pub(super) const TEST_DATA_A: u8 = 62;
pub(super) const TEST_DATA_B: u8 = 63;
pub(super) const TEST_DATA_C: u8 = 64;
pub(super) const TEST_DATA_D: u8 = 65;
const INTEGRATION_FILE: u8 = 66;
const INTEGRATION_VM: u8 = 67;
const INTEGRATION_IO: u8 = 68;
const INTEGRATION_DATA: u8 = 69;
const LINK_FILE: u8 = 71;
const LINKER: u8 = 72;
pub(super) const LINK_SERVICE: u8 = 73;
const LINK_DATA: u8 = 74;
const FEEDBACK_A: u8 = 76;
const FEEDBACK_DATA_A: u8 = 80;
const OBJECT_A: u8 = 84;
const OBJECT_DATA_A: u8 = 88;
const FEEDBACK_B: u8 = 77;
const FEEDBACK_DATA_B: u8 = 81;
const OBJECT_B: u8 = 85;
const OBJECT_DATA_B: u8 = 89;
const FEEDBACK_C: u8 = 78;
const FEEDBACK_DATA_C: u8 = 82;
const OBJECT_C: u8 = 86;
const OBJECT_DATA_C: u8 = 90;
const FEEDBACK_D: u8 = 79;
const FEEDBACK_DATA_D: u8 = 83;
const OBJECT_D: u8 = 87;
const OBJECT_DATA_D: u8 = 91;
const VALIDATOR_LINK_FILE: u8 = 92;
const VALIDATOR_LINK_DATA: u8 = 93;
const TESTER_LINK_FILE: u8 = 94;
const TESTER_LINK_DATA: u8 = 95;
const INTEGRATION_FILES: [hibana_wasip1_runtime::choreofs::ChoreoFsObject<'static>; 5] = [
    super::global::readable(b"service/assessment_a", 4),
    super::global::readable(b"service/assessment_b", 5),
    super::global::readable(b"service/assessment_c", 6),
    super::global::readable(b"service/assessment_d", 7),
    super::global::object(b"service/link_modules", 8),
];
const INSPECT_FILES: [hibana_wasip1_runtime::choreofs::ChoreoFsObject<'static>; 9] = [
    super::global::readable(b"service/object_a", 4),
    super::global::object(b"service/validate_a", 5),
    super::global::readable(b"service/object_b", 6),
    super::global::object(b"service/validate_b", 7),
    super::global::readable(b"service/object_c", 8),
    super::global::object(b"service/validate_c", 9),
    super::global::readable(b"service/object_d", 10),
    super::global::object(b"service/validate_d", 11),
    super::global::readable(b"service/build_status", 12),
];
const TEST_FILES: [hibana_wasip1_runtime::choreofs::ChoreoFsObject<'static>; 9] = [
    super::global::readable(b"service/validation_a", 4),
    super::global::object(b"service/run_build_tests_a", 5),
    super::global::readable(b"service/validation_b", 6),
    super::global::object(b"service/run_build_tests_b", 7),
    super::global::readable(b"service/validation_c", 8),
    super::global::object(b"service/run_build_tests_c", 9),
    super::global::readable(b"service/validation_d", 10),
    super::global::object(b"service/run_build_tests_d", 11),
    super::global::readable(b"service/build_status", 12),
];
const COMPILE_REQUEST: hibana_wasip1_runtime::choreofs::ChoreoFsObject<'static> =
    hibana_wasip1_runtime::choreofs::ChoreoFsObject::writable(
        b"service/compile_module",
        hibana_wasip1_runtime::choreofs::ObjectId(4),
        hibana_wasip1_runtime::choreofs::FdSpec::new(4, 64),
        hibana_wasip1_runtime::protocol::FdBinding::write(
            hibana_wasip1_runtime::protocol::FdWriteRow::Object,
        ),
    );
const BUILDER_FILES: [[hibana_wasip1_runtime::choreofs::ChoreoFsObject<'static>; 5]; 4] = [
    [
        COMPILE_REQUEST,
        super::global::readable(b"service/assessment", 5),
        super::global::readable(b"service/updates/core_lib", 6),
        super::global::readable(b"service/updates/config", 7),
        super::global::readable(b"service/compiled_object", 8),
    ],
    [
        COMPILE_REQUEST,
        super::global::readable(b"service/assessment", 5),
        super::global::readable(b"service/updates/core_lib", 6),
        super::global::readable(b"service/updates/data_models", 7),
        super::global::readable(b"service/compiled_object", 8),
    ],
    [
        COMPILE_REQUEST,
        super::global::readable(b"service/assessment", 5),
        super::global::readable(b"service/updates/api_types", 6),
        super::global::readable(b"service/updates/data_models", 7),
        super::global::readable(b"service/compiled_object", 8),
    ],
    [
        COMPILE_REQUEST,
        super::global::readable(b"service/assessment", 5),
        super::global::readable(b"service/updates/api_types", 6),
        super::global::readable(b"service/updates/config", 7),
        super::global::readable(b"service/compiled_object", 8),
    ],
];
const MATERIAL_NAMES: [&str; 4] = ["CORE_LIB", "CONFIG", "DATA_MODELS", "API_TYPES"];
const SESSION: u32 = 103;
const AGENTS: [&str; 4] = ["BUILDER_A", "BUILDER_B", "BUILDER_C", "BUILDER_D"];
pub(super) const MODULES: [&str; 4] = ["module_a", "module_b", "module_c", "module_d"];

struct Compile<'a, const WHO: u8>(&'a [u8]);
impl<const WHO: u8> WireEncode for Compile<'_, WHO> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WHO: u8> WirePayload for Compile<'_, WHO> {
    const SCHEMA_ID: u32 = 0x4348_0000 | WHO as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let json: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let fields = json
            .as_object()
            .filter(|m| m.len() == 1)
            .ok_or(CodecError::Malformed)?;
        let name = fields
            .get("module_name")
            .and_then(Value::as_str)
            .ok_or(CodecError::Malformed)?;
        if name.trim().to_ascii_lowercase().replace(' ', "_") != MODULES[(WHO - A) as usize] {
            return Err(CodecError::Malformed);
        }
        Ok(())
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WHO: u8> SimulatorOperation<2> for Compile<'_, WHO> {
    const RPC: (&'static str, &'static str) = (AGENTS[(WHO - A) as usize], "compile_module");
}
const ARTIFACTS: [&str; 4] = [
    "module_a_artifact",
    "module_b_artifact",
    "module_c_artifact",
    "module_d_artifact",
];
fn artifact(value: &Value) -> Result<usize, CodecError> {
    let name = value
        .as_object()
        .filter(|fields| fields.len() == 1)
        .and_then(|fields| fields.get("artifact"))
        .and_then(Value::as_str)
        .ok_or(CodecError::Malformed)?;
    let name = name.trim().to_ascii_lowercase().replace(' ', "_");
    ARTIFACTS
        .iter()
        .position(|&artifact| artifact == name)
        .ok_or(CodecError::Malformed)
}
struct Verify<'a, const WHO: u8>(&'a [u8]);
impl<const WHO: u8> WireEncode for Verify<'_, WHO> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WHO: u8> WirePayload for Verify<'_, WHO> {
    const SCHEMA_ID: u32 = 0x4348_0100 | WHO as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value = serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        (artifact(&value)? == usize::from(WHO - A))
            .then_some(())
            .ok_or(CodecError::Malformed)
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WHO: u8> SimulatorOperation for Verify<'_, WHO> {
    const RPC: (&'static str, &'static str) = ("VALIDATOR", "validate_artifact");
}
struct Test<'a, const WHO: u8>(&'a [u8]);
impl<const WHO: u8> WireEncode for Test<'_, WHO> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WHO: u8> WirePayload for Test<'_, WHO> {
    const SCHEMA_ID: u32 = 0x4348_0200 | WHO as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        Compile::<WHO>::validate_payload(input)
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WHO: u8> SimulatorOperation for Test<'_, WHO> {
    const RPC: (&'static str, &'static str) = ("TEST_RUNNER", "run_build_tests");
}
type Passed<'a, const VF: u8> = g::Msg<VF, ReviewReply<'a, true>>;
type Failed<'a, const TF: u8> = g::Msg<TF, ReviewReply<'a, false>>;
type TestFile<'a, const WHO: u8> = g::Msg<WHO, Test<'a, WHO>>;
type VerifyFile<'a, const WHO: u8> = g::Msg<WHO, Verify<'a, WHO>>;
type Loan<'r, const R: u8> = g::Msg<R, Endpoint<'r, R>>;
type Grant<'r, const WHO: u8, const R: u8> = g::Msg<WHO, Endpoint<'r, R>>;
type Order<'a, const WHO: u8> = g::Msg<WHO, Compile<'a, WHO>>;
type Work<'a, const R: u8, const WHO: u8> = g::Msg<R, Compile<'a, WHO>>;
struct Link<'a>(&'a [u8]);
impl WireEncode for Link<'_> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl WirePayload for Link<'_> {
    const SCHEMA_ID: u32 = 0x4348_0300;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value = serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        super::imp::link_arguments(value, &MODULES)
            .map(|_| ())
            .map_err(|_| CodecError::Malformed)
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl SimulatorOperation<2> for Link<'_> {
    const RPC: (&'static str, &'static str) = ("INTEGRATOR", "link_modules");
}
type LinkOrder<'a> = g::Msg<LINKER, Link<'a>>;
type SlotOrder<'a, const SLOT: u8> = g::Msg<SLOT, Link<'a>>;
type LinkReply<'a> = g::Msg<LINK_SERVICE, &'a [u8]>;
type CompileReply<'a> = g::Msg<75, &'a [u8]>;
pub(super) type BuilderAssessment<'a> = g::Msg<70, &'a [u8]>;
type Candidate<'a> = g::Msg<54, &'a [u8]>;
pub(super) type ResultBytes<'a, const WHO: u8> = g::Msg<WHO, &'a [u8]>;

fn input<const WHO: u8, const RESOURCE: u8, const STORE: u8, const EFFECT: u8>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<STORE, WHO, Grant<WHO, RESOURCE>>(),
        g::send::<RESOURCE, EFFECT, Work<RESOURCE, WHO>>(),
    )
}
fn start<const FILE: u8, const WHO: u8>(
    inputs: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(g::send::<FILE, WHO, Order<WHO>>(), inputs)
}
fn release<const WHO: u8, const RESOURCE: u8, const STORE: u8>() -> impl Projectable + Copy {
    g::send::<WHO, STORE, Loan<RESOURCE>>()
}
fn finish<const WHO: u8, const EFFECT: u8>(
    returns: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(
        g::seq(
            g::send::<EFFECT, LINK_SERVICE, ResultBytes<WHO>>(),
            g::send::<LINK_SERVICE, WHO, ResultBytes<WHO>>(),
        ),
        returns,
    )
}
fn validate<
    const WHO: u8,
    const EFFECT: u8,
    const VF: u8,
    const TF: u8,
    const TEST_DATA: u8,
    const FEEDBACK: u8,
    const OBJECT: u8,
    const X: u8,
    const Y: u8,
    const PX: u8,
    const PY: u8,
    const CHANGED_X: u16,
    const CHANGED_Y: u16,
>() -> impl Projectable {
    let candidate = g::send::<EFFECT, VF, Candidate>();
    let assessments = g::par(
        g::send::<EFFECT, FEEDBACK, BuilderAssessment>(),
        g::seq(
            g::send::<EFFECT, LINK_SERVICE, ResultBytes<EFFECT>>(),
            g::send::<LINK_SERVICE, INTEGRATION_DATA, ResultBytes<EFFECT>>(),
        ),
    );
    let inspect = g::seq(
        g::send::<VF, INSPECTOR, VerifyFile<WHO>>(),
        g::seq(
            g::send::<INSPECTOR, TEST_DATA, ResultBytes<TEST_DATA>>(),
            g::route(
                g::seq(
                    g::send::<INSPECTOR, TESTER, Passed<VF>>(),
                    g::par(
                        g::send::<INSPECTOR, VF, ResultBytes<VF>>(),
                        g::seq(
                            g::send::<TF, TESTER, TestFile<WHO>>(),
                            g::seq(
                                g::send::<TESTER, EFFECT, ResultBytes<EFFECT>>(),
                                g::par(g::send::<EFFECT, TF, ResultBytes<TF>>(), assessments),
                            ),
                        ),
                    ),
                ),
                g::seq(
                    g::send::<INSPECTOR, TESTER, Failed<TF>>(),
                    g::par(
                        g::send::<INSPECTOR, VF, ResultBytes<VF>>(),
                        g::seq(g::send::<TESTER, EFFECT, Failed<WHO>>(), assessments),
                    ),
                ),
            ),
        ),
    );
    let x = g::send::<EFFECT, PX, ResultBytes<X>>();
    let y = g::send::<EFFECT, PY, ResultBytes<Y>>();
    let reply = g::send::<EFFECT, OBJECT, CompileReply>().roll();
    let publication = g::route(
        g::route(g::par(reply, g::par(x, y)), g::par(reply, x)).resolve::<CHANGED_Y>(),
        g::route(g::par(reply, y), reply).resolve::<CHANGED_Y>(),
    )
    .resolve::<CHANGED_X>();
    g::par(publication.roll(), g::seq(candidate, inspect).roll())
}
fn mount<const ROLE: u8, const OWNER: u8>() -> impl Projectable {
    g::send::<MOUNT, OWNER, Loan<ROLE>>()
}
fn access<const FILE: u8, const DATA: u8, const VM: u8, const IO: u8>() -> impl Projectable {
    g::par(
        g::seq(private_io::<VM, IO>(), g::send::<VM, IO, Exit>()),
        g::seq(
            file_metadata::<FILE, DATA>().roll(),
            g::send::<FILE, DATA, FileExit>(),
        ),
    )
}
fn meta<const FILE: u8, const DATA: u8>() -> impl Projectable {
    g::seq(
        file_metadata::<FILE, DATA>().roll(),
        g::send::<FILE, DATA, FileExit>(),
    )
}
fn source() -> impl Projectable {
    let sa = start::<FILE_A, A>(g::par(
        input::<A, SLOT_0, SLOT_0_STORE, EFFECT_A>(),
        g::par(
            input::<A, CORE, CORE_STORE, EFFECT_A>(),
            input::<A, CONFIG, CONFIG_STORE, EFFECT_A>(),
        ),
    ));
    let ra = finish::<A, EFFECT_A>(g::par(
        release::<A, SLOT_0, SLOT_0_STORE>(),
        g::par(
            release::<A, CORE, CORE_STORE>(),
            release::<A, CONFIG, CONFIG_STORE>(),
        ),
    ));
    let sb = start::<FILE_B, B>(g::par(
        input::<B, SLOT_0, SLOT_0_STORE, EFFECT_B>(),
        g::par(
            input::<B, CORE, CORE_STORE, EFFECT_B>(),
            input::<B, MODELS, MODELS_STORE, EFFECT_B>(),
        ),
    ));
    let rb = finish::<B, EFFECT_B>(g::par(
        release::<B, SLOT_0, SLOT_0_STORE>(),
        g::par(
            release::<B, CORE, CORE_STORE>(),
            release::<B, MODELS, MODELS_STORE>(),
        ),
    ));
    let sc = start::<FILE_C, C>(g::par(
        input::<C, SLOT_1, SLOT_1_STORE, EFFECT_C>(),
        g::par(
            input::<C, API, API_STORE, EFFECT_C>(),
            input::<C, MODELS, MODELS_STORE, EFFECT_C>(),
        ),
    ));
    let rc = finish::<C, EFFECT_C>(g::par(
        release::<C, SLOT_1, SLOT_1_STORE>(),
        g::par(
            release::<C, API, API_STORE>(),
            release::<C, MODELS, MODELS_STORE>(),
        ),
    ));
    let sd = start::<FILE_D, D>(g::par(
        input::<D, SLOT_1, SLOT_1_STORE, EFFECT_D>(),
        g::par(
            input::<D, API, API_STORE, EFFECT_D>(),
            input::<D, CONFIG, CONFIG_STORE, EFFECT_D>(),
        ),
    ));
    let rd = finish::<D, EFFECT_D>(g::par(
        release::<D, SLOT_1, SLOT_1_STORE>(),
        g::par(
            release::<D, API, API_STORE>(),
            release::<D, CONFIG, CONFIG_STORE>(),
        ),
    ));
    let batches = g::route(
        g::route(
            g::seq(sa, g::route(ra, g::seq(sc, g::par(ra, rc)))),
            g::seq(sc, g::route(rc, g::seq(sa, g::par(ra, rc)))),
        ),
        g::route(
            g::seq(sb, g::route(rb, g::seq(sd, g::par(rb, rd)))),
            g::seq(sd, g::route(rd, g::seq(sb, g::par(rb, rd)))),
        ),
    );
    let link = g::seq(
        g::send::<LINK_FILE, LINKER, LinkOrder>(),
        g::seq(
            g::par(
                g::send::<SLOT_0_STORE, LINKER, Grant<LINKER, SLOT_0>>(),
                g::send::<SLOT_1_STORE, LINKER, Grant<LINKER, SLOT_1>>(),
            ),
            g::seq(
                g::par(
                    g::send::<SLOT_0, LINK_SERVICE, SlotOrder<SLOT_0>>(),
                    g::send::<SLOT_1, LINK_SERVICE, SlotOrder<SLOT_1>>(),
                ),
                g::seq(
                    g::send::<LINK_SERVICE, LINKER, LinkReply>(),
                    g::par(
                        g::send::<LINKER, LINK_FILE, LinkReply>(),
                        g::par(
                            g::send::<LINKER, SLOT_0_STORE, Loan<SLOT_0>>(),
                            g::send::<LINKER, SLOT_1_STORE, Loan<SLOT_1>>(),
                        ),
                    ),
                ),
            ),
        ),
    );
    let mounts = g::par(
        g::par(
            g::par(
                g::par(mount::<FILE_A, RACK>(), mount::<FILE_B, RACK>()),
                g::par(mount::<FILE_C, RACK>(), mount::<FILE_D, RACK>()),
            ),
            g::par(
                g::par(mount::<EFFECT_A, RACK>(), mount::<EFFECT_B, RACK>()),
                g::par(
                    mount::<EFFECT_C, RACK>(),
                    g::par(mount::<EFFECT_D, RACK>(), mount::<CORE_STORE, RACK>()),
                ),
            ),
        ),
        g::par(
            g::par(
                g::par(mount::<CONFIG_STORE, RACK>(), mount::<MODELS_STORE, RACK>()),
                g::par(mount::<API_STORE, RACK>(), mount::<SLOT_0_STORE, RACK>()),
            ),
            g::par(
                g::par(mount::<SLOT_1_STORE, RACK>(), mount::<A, BUILDERS>()),
                g::par(
                    mount::<B, BUILDERS>(),
                    g::par(mount::<C, BUILDERS>(), mount::<D, BUILDERS>()),
                ),
            ),
        ),
    );
    g::seq(
        g::par(
            g::par(
                mounts,
                g::par(
                    mount::<LINK_FILE, RACK>(),
                    g::par(
                        mount::<LINKER, BUILDERS>(),
                        g::par(
                            g::par(
                                mount::<LINK_SERVICE, RACK>(),
                                mount::<INTEGRATION_DATA, RACK>(),
                            ),
                            g::par(
                                g::par(
                                    mount::<VALIDATOR_LINK_DATA, RACK>(),
                                    mount::<TESTER_LINK_DATA, RACK>(),
                                ),
                                g::par(
                                    g::par(
                                        mount::<FEEDBACK_DATA_A, RACK>(),
                                        mount::<FEEDBACK_DATA_B, RACK>(),
                                    ),
                                    g::par(
                                        mount::<FEEDBACK_DATA_C, RACK>(),
                                        mount::<FEEDBACK_DATA_D, RACK>(),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
            g::par(
                g::par(mount::<TEST_A, TESTER>(), mount::<TEST_B, TESTER>()),
                g::par(mount::<TEST_C, TESTER>(), mount::<TEST_D, TESTER>()),
            ),
        ),
        g::par(
            g::par(
                g::par(
                    g::route(batches, link).roll(),
                    g::par(
                        super::build_status::file::<VALIDATOR_LINK_FILE, VALIDATOR_LINK_DATA>(),
                        super::build_status::file::<TESTER_LINK_FILE, TESTER_LINK_DATA>(),
                    ),
                ),
                g::par(
                    g::par(
                        validate::<
                            A,
                            EFFECT_A,
                            VERIFY_A,
                            TEST_A,
                            TEST_DATA_A,
                            FEEDBACK_DATA_A,
                            OBJECT_A,
                            CORE,
                            CONFIG,
                            FEEDBACK_DATA_B,
                            FEEDBACK_DATA_D,
                            980,
                            981,
                        >(),
                        validate::<
                            B,
                            EFFECT_B,
                            VERIFY_B,
                            TEST_B,
                            TEST_DATA_B,
                            FEEDBACK_DATA_B,
                            OBJECT_B,
                            CORE,
                            MODELS,
                            FEEDBACK_DATA_A,
                            FEEDBACK_DATA_C,
                            982,
                            983,
                        >(),
                    ),
                    g::par(
                        validate::<
                            C,
                            EFFECT_C,
                            VERIFY_C,
                            TEST_C,
                            TEST_DATA_C,
                            FEEDBACK_DATA_C,
                            OBJECT_C,
                            API,
                            MODELS,
                            FEEDBACK_DATA_D,
                            FEEDBACK_DATA_B,
                            984,
                            985,
                        >(),
                        validate::<
                            D,
                            EFFECT_D,
                            VERIFY_D,
                            TEST_D,
                            TEST_DATA_D,
                            FEEDBACK_DATA_D,
                            OBJECT_D,
                            API,
                            CONFIG,
                            FEEDBACK_DATA_C,
                            FEEDBACK_DATA_A,
                            986,
                            987,
                        >(),
                    ),
                ),
            ),
            g::par(
                g::par(
                    g::par(
                        g::par(
                            g::seq(
                                private_io::<INTEGRATION_VM, INTEGRATION_IO>(),
                                g::send::<INTEGRATION_VM, INTEGRATION_IO, Exit>(),
                            ),
                            super::publications::file::<INTEGRATION_FILE, INTEGRATION_DATA>(),
                        ),
                        meta::<LINK_FILE, LINK_DATA>(),
                    ),
                    g::par(
                        g::par(
                            g::seq(
                                private_io::<TEST_VM, TEST_IO>(),
                                g::send::<TEST_VM, TEST_IO, Exit>(),
                            ),
                            super::publications::file::<TEST_A, TEST_DATA_A>(),
                        ),
                        g::par(
                            super::publications::file::<TEST_B, TEST_DATA_B>(),
                            g::par(
                                super::publications::file::<TEST_C, TEST_DATA_C>(),
                                super::publications::file::<TEST_D, TEST_DATA_D>(),
                            ),
                        ),
                    ),
                ),
                g::par(
                    g::par(
                        g::par(
                            access::<FILE_A, A_DATA, A_VM, A_IO>(),
                            g::par(
                                super::publications::file::<FEEDBACK_A, FEEDBACK_DATA_A>(),
                                meta::<OBJECT_A, OBJECT_DATA_A>(),
                            ),
                        ),
                        g::par(
                            access::<FILE_B, B_DATA, B_VM, B_IO>(),
                            g::par(
                                super::publications::file::<FEEDBACK_B, FEEDBACK_DATA_B>(),
                                meta::<OBJECT_B, OBJECT_DATA_B>(),
                            ),
                        ),
                    ),
                    g::par(
                        g::par(
                            access::<FILE_C, C_DATA, C_VM, C_IO>(),
                            g::par(
                                super::publications::file::<FEEDBACK_C, FEEDBACK_DATA_C>(),
                                meta::<OBJECT_C, OBJECT_DATA_C>(),
                            ),
                        ),
                        g::par(
                            g::par(
                                access::<FILE_D, D_DATA, D_VM, D_IO>(),
                                g::par(
                                    super::publications::file::<FEEDBACK_D, FEEDBACK_DATA_D>(),
                                    meta::<OBJECT_D, OBJECT_DATA_D>(),
                                ),
                            ),
                            g::par(
                                access::<VERIFY_A, DATA_A, VERIFY_VM, VERIFY_IO>(),
                                g::par(
                                    meta::<VERIFY_B, DATA_B>(),
                                    g::par(meta::<VERIFY_C, DATA_C>(), meta::<VERIFY_D, DATA_D>()),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    )
}

/// Each store owns just the physical resource it lends. Its projected row
/// identifies the borrower selected by an actual file submission.
async fn store<'r, const STORE: u8, const RESOURCE: u8, const LEFT: u8, const RIGHT: u8>(
    mut shelf: Endpoint<'r, STORE>,
    mut resource: Endpoint<'r, RESOURCE>,
) -> ShellResult<()> {
    loop {
        let label = shelf.offer().await?.label();
        if label == LEFT {
            shelf.send::<Grant<LEFT, RESOURCE>>(resource).await?;
        } else if label == LINKER {
            shelf.send::<Grant<LINKER, RESOURCE>>(resource).await?;
        } else if label == RIGHT {
            shelf.send::<Grant<RIGHT, RESOURCE>>(resource).await?;
        } else {
            return Err(ShellError::message("unexpected build input borrower"));
        }
        resource = shelf.recv::<Loan<RESOURCE>>().await?;
    }
}

#[hibana_runtime::scope]
async fn builder<const WHO: u8, const SLOT: u8, const X: u8, const Y: u8>(
    mut builder: Endpoint<'_, WHO>,
) -> ShellResult<()> {
    loop {
        let bytes = builder.recv::<Order<WHO>>().await?.as_bytes().to_vec();
        let order = Compile::<WHO>(&bytes);
        let (slot, x, y) = async {
            let [mut slot_loan, mut x_loan, mut y_loan] = builder.par()?;
            async {
                let mut slot = slot_loan.recv::<Grant<WHO, SLOT>>().await?;
                slot.send::<Work<SLOT, WHO>>(&order).await?;
                Ok::<_, ShellError>(slot)
            };
            async {
                let mut x = x_loan.recv::<Grant<WHO, X>>().await?;
                x.send::<Work<X, WHO>>(&order).await?;
                Ok::<_, ShellError>(x)
            };
            async {
                let mut y = y_loan.recv::<Grant<WHO, Y>>().await?;
                y.send::<Work<Y, WHO>>(&order).await?;
                Ok::<_, ShellError>(y)
            };
        }
        .await?;
        builder.recv::<ResultBytes<WHO>>().await?;
        async {
            let [mut slot_return, mut x_return, mut y_return] = builder.par()?;
            async {
                slot_return.send::<Loan<SLOT>>(slot).await?;
            };
            async {
                x_return.send::<Loan<X>>(x).await?;
            };
            async {
                y_return.send::<Loan<Y>>(y).await?;
            };
            Ok::<(), ShellError>(())
        }
        .await?;
    }
}

fn changed<const MATERIAL: u8>(output: &Cell<Option<Value>>) -> Result<DecisionArm, ResolverError> {
    let actual = output.take();
    let decision = actual
        .as_ref()
        .and_then(Value::as_object)
        .map(|materials| {
            if materials.contains_key(MATERIAL_NAMES[usize::from(MATERIAL - CORE)]) {
                DecisionArm::Left
            } else {
                DecisionArm::Right
            }
        })
        .ok_or_else(ResolverError::reject);
    output.set(actual);
    decision
}

#[hibana_runtime::scope]
async fn compiler<
    const WHO: u8,
    const EFFECT: u8,
    const SLOT: u8,
    const X: u8,
    const Y: u8,
    const VF: u8,
    const TF: u8,
>(
    mut receiver: Endpoint<'_, EFFECT>,
    effects: &impl PairedEffects,
    published: &Cell<Option<Value>>,
) -> ShellResult<()> {
    use crate::shell::imp::service::ResourceReceipt;

    let [mut build, mut publication, mut validation] = receiver.par()?;
    // The prior object remains immutable while its assessment and the next
    // request's resource receives proceed in their independent global branches.
    let mut compiled: Option<(Value, Vec<u8>)> = None;
    loop {
        let ((first, second), ()) = async {
            async {
                if let Some((_, bytes)) = &compiled {
                    build.send::<ResultBytes<WHO>>(&bytes.as_slice()).await?;
                }
                // A receipt from each physical input must belong to this module and
                // carry the arguments admitted through the slot.
                // A file submission selects the module before its three inputs fork.
                let arrived = build.offer().await?;
                if ![SLOT, X, Y].contains(&arrived.label()) {
                    return Err(ShellError::message("unexpected compile input"));
                }
                drop(arrived);
                let [mut slot, mut x, mut y] = build.par()?;
                let (order, first, second) = async {
                    async { slot.recv::<Work<SLOT, WHO>>().await };
                    async { x.recv::<Work<X, WHO>>().await };
                    async { y.recv::<Work<Y, WHO>>().await };
                }
                .await?;
                if order.as_bytes() != first.as_bytes() || order.as_bytes() != second.as_bytes() {
                    return Err(ShellError::message(
                        "build inputs differ from the slot request",
                    ));
                }
                Ok::<_, ShellError>((ResourceReceipt::retain(first), ResourceReceipt::retain(second)))
            };
            async {
                let Some((result, bytes)) = &compiled else {
                    return Ok::<(), ShellError>(());
                };
                let outputs = &result["data"]["shared_outputs"];
                let object = &result["data"]["object"];
                let candidate = super::imp::encode(object)?;
                let materials = outputs.as_object().ok_or_else(|| ShellError::message("compiler omitted shared outputs"))?;
                let change = |resource: u8| -> ShellResult<Option<Vec<u8>>> {
                    let name = MATERIAL_NAMES[usize::from(resource - CORE)];
                    materials.get(name).map(|value| super::imp::encode(&serde_json::json!({
                        "artifact":name, "value":value, "object_id":object["id"], "module":object["module"]
                    }))).transpose()
                };
                let x = change(X)?;
                let y = change(Y)?;
                if materials.len() != usize::from(x.is_some()) + usize::from(y.is_some()) {
                    return Err(ShellError::message("compiler changed a material outside its inputs"));
                }
                published.set(Some(outputs.clone()));
                async {
                    publication.send::<CompileReply>(&bytes.as_slice()).await?;
                    let (first, second) = match (x, y) {
                        (Some(x), Some(y)) => {
                            let [_, a, b] = publication.par()?;
                            (Some((a, x)), Some((b, y)))
                        }
                        (Some(x), None) => {
                            let [_, a] = publication.par()?;
                            (Some((a, x)), None)
                        }
                        (None, Some(y)) => {
                            let [_, b] = publication.par()?;
                            (None, Some((b, y)))
                        }
                        (None, None) => (None, None),
                    };
                    async {
                        if let Some((mut view, data)) = first {
                            view.send::<ResultBytes<X>>(&data.as_slice()).await?;
                        }
                        Ok::<(), ShellError>(())
                    };
                    async {
                        if let Some((mut view, data)) = second {
                            view.send::<ResultBytes<Y>>(&data.as_slice()).await?;
                        }
                        Ok::<(), ShellError>(())
                    };
                    Ok::<(), ShellError>(())
                };
                async {
                    validation.send::<Candidate>(&candidate.as_slice()).await?;
                    let returned = validation.offer().await?;
                    let label = returned.label();
                    let receipt = match label {
                        n if n == WHO => returned.recv::<Failed<WHO>>().await?.to_vec(),
                        n if n == EFFECT => returned.recv::<ResultBytes<EFFECT>>().await?.to_vec(),
                        _ => {
                            return Err(ShellError::message(
                                "unexpected assessment for compiled object",
                            ));
                        }
                    };
                    let assessed = super::imp::decode(&receipt)?;
                    if &assessed["data"]["input_object"] != object {
                        return Err(ShellError::message(
                            "assessment references a different compiled object",
                        ));
                    }
                    let (reply, mut builder, mut integrator) = if label == WHO {
                        let [builder, integrator] = validation.par()?;
                        (None, builder, integrator)
                    } else {
                        let [reply, builder, integrator] = validation.par()?;
                        (Some(reply), builder, integrator)
                    };
                    async {
                        if let Some(mut reply) = reply {
                            reply.send::<ResultBytes<TF>>(&receipt.as_slice()).await?;
                        }
                        Ok::<(), ShellError>(())
                    };
                    async {
                        builder
                            .send::<BuilderAssessment>(&receipt.as_slice())
                            .await?;
                    };
                    async {
                        integrator
                            .send::<ResultBytes<EFFECT>>(&receipt.as_slice())
                            .await?;
                    };
                };
                Ok::<(), ShellError>(())
            };
        }
        .await?;
        let result = effects.apply_pair(first, second).await?;
        let object = &result["data"]["object"];
        if result["success"] != true || object["module"] != MODULES[usize::from(WHO - A)] {
            return Err(ShellError::message(
                "compiler did not produce its module object",
            ));
        }
        let bytes = super::imp::encode(&result)?;
        compiled = Some((result, bytes));
    }
}

#[hibana_runtime::scope]
async fn integrate(mut linker: Endpoint<'_, LINKER>) -> ShellResult<()> {
    loop {
        let bytes = linker.recv::<LinkOrder>().await?.as_bytes().to_vec();
        let order = Link(&bytes);
        let (left, right) = async {
            let [mut left, mut right] = linker.par()?;
            async {
                let mut slot = left.recv::<Grant<LINKER, SLOT_0>>().await?;
                slot.send::<SlotOrder<SLOT_0>>(&order).await?;
                Ok::<_, ShellError>(slot)
            };
            async {
                let mut slot = right.recv::<Grant<LINKER, SLOT_1>>().await?;
                slot.send::<SlotOrder<SLOT_1>>(&order).await?;
                Ok::<_, ShellError>(slot)
            };
        }
        .await?;
        let result = linker.recv::<LinkReply>().await?.to_vec();
        async {
            let [mut file, mut left_return, mut right_return] = linker.par()?;
            async {
                file.send::<LinkReply>(&result.as_slice()).await?;
            };
            async {
                left_return.send::<Loan<SLOT_0>>(left).await?;
            };
            async {
                right_return.send::<Loan<SLOT_1>>(right).await?;
            };
            Ok::<(), ShellError>(())
        }
        .await?;
    }
}

async fn link_service(
    mut service: Endpoint<'_, LINK_SERVICE>,
    effects: &impl PairedEffects,
) -> ShellResult<()> {
    use crate::shell::imp::service::ResourceReceipt;
    let mut last_link = Value::Null;
    let mut objects: [Value; 4] = core::array::from_fn(|_| Value::Null);
    let mut assessments: [Value; 4] = core::array::from_fn(|_| Value::Null);
    loop {
        let incoming = service.offer().await?;
        let label = incoming.label();
        match label {
            VALIDATOR_LINK_DATA => {
                incoming
                    .recv::<super::build_status::ReadBuildStatus<VALIDATOR_LINK_DATA>>()
                    .await?;
                let bytes = super::build_status::snapshot(&objects, &assessments, &last_link)?;
                service
                    .send::<ResultBytes<VALIDATOR_LINK_DATA>>(&bytes.as_slice())
                    .await?;
                continue;
            }
            TESTER_LINK_DATA => {
                incoming
                    .recv::<super::build_status::ReadBuildStatus<TESTER_LINK_DATA>>()
                    .await?;
                let bytes = super::build_status::snapshot(&objects, &assessments, &last_link)?;
                service
                    .send::<ResultBytes<TESTER_LINK_DATA>>(&bytes.as_slice())
                    .await?;
                continue;
            }
            _ => {}
        }
        if matches!(label, SLOT_0 | SLOT_1) {
            let (left, right) = if label == SLOT_0 {
                let left = ResourceReceipt::retain(incoming.recv::<SlotOrder<SLOT_0>>().await?);
                (left, service.recv::<SlotOrder<SLOT_1>>().await?)
            } else {
                let right = ResourceReceipt::retain(incoming.recv::<SlotOrder<SLOT_1>>().await?);
                (right, service.recv::<SlotOrder<SLOT_0>>().await?)
            };
            if left.as_bytes() != right.as_bytes() {
                return Err(ShellError::message(
                    "link slots received different module requests",
                ));
            }
            let mut missing = Vec::new();
            for (index, name) in MODULES.iter().enumerate() {
                if assessments[index]["tool_name"] != "run_build_tests"
                    || !super::imp::current(&objects, &assessments, index)?
                {
                    missing.push(*name);
                }
            }
            let result = if missing.is_empty() {
                let result = effects.apply_pair(left, right).await?;
                for (index, name) in MODULES.iter().enumerate() {
                    if result["success"] != true
                        || result["data"]["status"] != "linked"
                        || result["data"]["inputs"][*name] != objects[index]
                        || result["data"]["checks"][*name]["run_build_tests"]
                            != assessments[index]["data"]["receipt"]
                    {
                        return Err(ShellError::message(
                            "physical link differs from the tested objects",
                        ));
                    }
                }
                result
            } else {
                serde_json::json!({"success":false,"error":"current validated and tested objects required","modules":missing})
            };
            let bytes = super::imp::encode(&result)?;
            service.send::<LinkReply>(&bytes.as_slice()).await?;
            last_link = result;
            continue;
        }
        let bytes = match label {
            A => incoming.recv::<ResultBytes<A>>().await?.to_vec(),
            B => incoming.recv::<ResultBytes<B>>().await?.to_vec(),
            C => incoming.recv::<ResultBytes<C>>().await?.to_vec(),
            D => incoming.recv::<ResultBytes<D>>().await?.to_vec(),
            EFFECT_A => incoming.recv::<ResultBytes<EFFECT_A>>().await?.to_vec(),
            EFFECT_B => incoming.recv::<ResultBytes<EFFECT_B>>().await?.to_vec(),
            EFFECT_C => incoming.recv::<ResultBytes<EFFECT_C>>().await?.to_vec(),
            EFFECT_D => incoming.recv::<ResultBytes<EFFECT_D>>().await?.to_vec(),
            _ => return Err(ShellError::message("unexpected link-service operation")),
        };
        let data = super::imp::decode(&bytes)?;
        match label {
            A..=D => objects[usize::from(label - A)] = data["data"]["object"].clone(),
            EFFECT_A..=EFFECT_D => assessments[usize::from(label - EFFECT_A)] = data,
            _ => unreachable!(),
        }
        match label {
            A => service.send::<ResultBytes<A>>(&bytes.as_slice()).await?,
            B => service.send::<ResultBytes<B>>(&bytes.as_slice()).await?,
            C => service.send::<ResultBytes<C>>(&bytes.as_slice()).await?,
            D => service.send::<ResultBytes<D>>(&bytes.as_slice()).await?,
            EFFECT_A => {
                service
                    .send::<ResultBytes<EFFECT_A>>(&bytes.as_slice())
                    .await?
            }
            EFFECT_B => {
                service
                    .send::<ResultBytes<EFFECT_B>>(&bytes.as_slice())
                    .await?
            }
            EFFECT_C => {
                service
                    .send::<ResultBytes<EFFECT_C>>(&bytes.as_slice())
                    .await?
            }
            EFFECT_D => {
                service
                    .send::<ResultBytes<EFFECT_D>>(&bytes.as_slice())
                    .await?
            }
            _ => unreachable!(),
        }
    }
}

async fn inspector(
    mut endpoint: Endpoint<'_, INSPECTOR>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    loop {
        let branch = endpoint.offer().await?;
        let label = branch.label();
        let result = match label {
            A => effects.apply(branch.recv::<VerifyFile<A>>().await?).await?,
            B => effects.apply(branch.recv::<VerifyFile<B>>().await?).await?,
            C => effects.apply(branch.recv::<VerifyFile<C>>().await?).await?,
            D => effects.apply(branch.recv::<VerifyFile<D>>().await?).await?,
            _ => return Err(ShellError::message("unexpected inspection request")),
        };
        let bytes = super::imp::encode(&result)?;
        match label {
            A => {
                endpoint
                    .send::<ResultBytes<TEST_DATA_A>>(&bytes.as_slice())
                    .await?;
                if result["success"] == true {
                    endpoint
                        .send::<Passed<VERIFY_A>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                } else {
                    endpoint
                        .send::<Failed<TEST_A>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
                endpoint
                    .send::<ResultBytes<VERIFY_A>>(&bytes.as_slice())
                    .await?;
            }
            B => {
                endpoint
                    .send::<ResultBytes<TEST_DATA_B>>(&bytes.as_slice())
                    .await?;
                if result["success"] == true {
                    endpoint
                        .send::<Passed<VERIFY_B>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                } else {
                    endpoint
                        .send::<Failed<TEST_B>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
                endpoint
                    .send::<ResultBytes<VERIFY_B>>(&bytes.as_slice())
                    .await?;
            }
            C => {
                endpoint
                    .send::<ResultBytes<TEST_DATA_C>>(&bytes.as_slice())
                    .await?;
                if result["success"] == true {
                    endpoint
                        .send::<Passed<VERIFY_C>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                } else {
                    endpoint
                        .send::<Failed<TEST_C>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
                endpoint
                    .send::<ResultBytes<VERIFY_C>>(&bytes.as_slice())
                    .await?;
            }
            D => {
                endpoint
                    .send::<ResultBytes<TEST_DATA_D>>(&bytes.as_slice())
                    .await?;
                if result["success"] == true {
                    endpoint
                        .send::<Passed<VERIFY_D>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                } else {
                    endpoint
                        .send::<Failed<TEST_D>>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
                endpoint
                    .send::<ResultBytes<VERIFY_D>>(&bytes.as_slice())
                    .await?;
            }
            _ => unreachable!(),
        }
    }
}
async fn tester(
    mut endpoint: Endpoint<'_, TESTER>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    loop {
        let branch = endpoint.offer().await?;
        match branch.label() {
            VERIFY_A => {
                branch.recv::<Passed<VERIFY_A>>().await?;
            }
            TEST_A => {
                let bytes = branch.recv::<Failed<TEST_A>>().await?.to_vec();
                endpoint
                    .send::<Failed<A>>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
            }
            A => {
                let result = effects.apply(branch.recv::<TestFile<A>>().await?).await?;
                let bytes = super::imp::encode(&result)?;
                endpoint
                    .send::<ResultBytes<EFFECT_A>>(&bytes.as_slice())
                    .await?;
            }
            VERIFY_B => {
                branch.recv::<Passed<VERIFY_B>>().await?;
            }
            TEST_B => {
                let bytes = branch.recv::<Failed<TEST_B>>().await?.to_vec();
                endpoint
                    .send::<Failed<B>>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
            }
            B => {
                let result = effects.apply(branch.recv::<TestFile<B>>().await?).await?;
                let bytes = super::imp::encode(&result)?;
                endpoint
                    .send::<ResultBytes<EFFECT_B>>(&bytes.as_slice())
                    .await?;
            }
            VERIFY_C => {
                branch.recv::<Passed<VERIFY_C>>().await?;
            }
            TEST_C => {
                let bytes = branch.recv::<Failed<TEST_C>>().await?.to_vec();
                endpoint
                    .send::<Failed<C>>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
            }
            C => {
                let result = effects.apply(branch.recv::<TestFile<C>>().await?).await?;
                let bytes = super::imp::encode(&result)?;
                endpoint
                    .send::<ResultBytes<EFFECT_C>>(&bytes.as_slice())
                    .await?;
            }
            VERIFY_D => {
                branch.recv::<Passed<VERIFY_D>>().await?;
            }
            TEST_D => {
                let bytes = branch.recv::<Failed<TEST_D>>().await?.to_vec();
                endpoint
                    .send::<Failed<D>>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
            }
            D => {
                let result = effects.apply(branch.recv::<TestFile<D>>().await?).await?;
                let bytes = super::imp::encode(&result)?;
                endpoint
                    .send::<ResultBytes<EFFECT_D>>(&bytes.as_slice())
                    .await?;
            }
            _ => return Err(ShellError::message("unexpected build test operation")),
        }
    }
}
#[hibana_runtime::scope]
async fn wash<
    'r,
    const WHO: u8,
    const FILE: u8,
    const VM: u8,
    const FEEDBACK: u8,
    const OBJECT: u8,
>(
    module: &[u8],
    vm: Endpoint<'r, VM>,
    file: Endpoint<'r, FILE>,
    feedback: Endpoint<'r, FEEDBACK>,
    object: Endpoint<'r, OBJECT>,
    interrupt: impl AsyncFnMut(),
) -> ShellResult<()> {
    let mut input = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let mut output = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let objects = BUILDER_FILES[usize::from(WHO - A)];
    let files = ChoreoFsFiles::new(vm)
        .file(ChoreoFsFile::new(objects[0], file).write_as::<Order<WHO>>(&mut input))?
        .file(
            ChoreoFsFile::new(objects[1], feedback)
                .file(objects[2])?
                .file(objects[3])?,
        )?
        .file(ChoreoFsFile::new(objects[4], object).read_as::<CompileReply>(&mut output))?;
    let mut memory = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let mut storage = HibanaWasiGuestStorage::uninit();
    let guest = storage.init(module, GuestMemory::new(&mut memory), files)?;
    let (exit, files) = guest.run_with_read_interrupt(interrupt).await?;
    let (mut vm, (object, (feedback, (file, ())))) = files.into_parts();
    let status = exit.status() as i32;
    object.into_endpoint().send::<FileExit>(&status).await?;
    feedback.into_endpoint().send::<FileExit>(&status).await?;
    file.into_endpoint().send::<FileExit>(&status).await?;
    vm.send::<Exit>(&status).await?;
    Ok(())
}
#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    use crate::shell::{
        imp::{bus::Bus, private_fs::PrivateFs},
        localside::{file_metadata, private_io},
    };
    use hibana::runtime::{SessionKitStorage, ids::SessionId};
    let src = source();
    let p_link_file = project::<LINK_FILE>(&src);
    let p_linker = project::<LINKER>(&src);
    let p_validator_link_file = project::<VALIDATOR_LINK_FILE>(&src);
    let p_validator_link_data = project::<VALIDATOR_LINK_DATA>(&src);
    let p_tester_link_file = project::<TESTER_LINK_FILE>(&src);
    let p_tester_link_data = project::<TESTER_LINK_DATA>(&src);
    let p_link_service = project::<LINK_SERVICE>(&src);
    let p_link_data = project::<LINK_DATA>(&src);
    let p_integration_file = project::<INTEGRATION_FILE>(&src);
    let p_integration_vm = project::<INTEGRATION_VM>(&src);
    let p_integration_io = project::<INTEGRATION_IO>(&src);
    let p_integration_data = project::<INTEGRATION_DATA>(&src);
    let p_mount = project::<MOUNT>(&src);
    let p_rack = project::<RACK>(&src);
    let p_builders = project::<BUILDERS>(&src);
    let p_file_a = project::<FILE_A>(&src);
    let p_file_b = project::<FILE_B>(&src);
    let p_file_c = project::<FILE_C>(&src);
    let p_file_d = project::<FILE_D>(&src);
    let p_effect_a = project::<EFFECT_A>(&src);
    let p_effect_b = project::<EFFECT_B>(&src);
    let p_effect_c = project::<EFFECT_C>(&src);
    let p_effect_d = project::<EFFECT_D>(&src);
    let p_core_store = project::<CORE_STORE>(&src);
    let p_config_store = project::<CONFIG_STORE>(&src);
    let p_models_store = project::<MODELS_STORE>(&src);
    let p_api_store = project::<API_STORE>(&src);
    let p_slot_0_store = project::<SLOT_0_STORE>(&src);
    let p_slot_1_store = project::<SLOT_1_STORE>(&src);
    let p_a = project::<A>(&src);
    let p_b = project::<B>(&src);
    let p_c = project::<C>(&src);
    let p_d = project::<D>(&src);
    let p_core = project::<CORE>(&src);
    let p_config = project::<CONFIG>(&src);
    let p_models = project::<MODELS>(&src);
    let p_api = project::<API>(&src);
    let p_slot_0 = project::<SLOT_0>(&src);
    let p_slot_1 = project::<SLOT_1>(&src);
    let p_a_vm = project::<A_VM>(&src);
    let p_a_io = project::<A_IO>(&src);
    let p_a_data = project::<A_DATA>(&src);
    let p_object_a = project::<OBJECT_A>(&src);
    let p_object_data_a = project::<OBJECT_DATA_A>(&src);
    let p_feedback_a = project::<FEEDBACK_A>(&src);
    let p_feedback_data_a = project::<FEEDBACK_DATA_A>(&src);
    let p_b_vm = project::<B_VM>(&src);
    let p_b_io = project::<B_IO>(&src);
    let p_b_data = project::<B_DATA>(&src);
    let p_object_b = project::<OBJECT_B>(&src);
    let p_object_data_b = project::<OBJECT_DATA_B>(&src);
    let p_feedback_b = project::<FEEDBACK_B>(&src);
    let p_feedback_data_b = project::<FEEDBACK_DATA_B>(&src);
    let p_c_vm = project::<C_VM>(&src);
    let p_c_io = project::<C_IO>(&src);
    let p_c_data = project::<C_DATA>(&src);
    let p_object_c = project::<OBJECT_C>(&src);
    let p_object_data_c = project::<OBJECT_DATA_C>(&src);
    let p_feedback_c = project::<FEEDBACK_C>(&src);
    let p_feedback_data_c = project::<FEEDBACK_DATA_C>(&src);
    let p_d_vm = project::<D_VM>(&src);
    let p_d_io = project::<D_IO>(&src);
    let p_d_data = project::<D_DATA>(&src);
    let p_object_d = project::<OBJECT_D>(&src);
    let p_object_data_d = project::<OBJECT_DATA_D>(&src);
    let p_feedback_d = project::<FEEDBACK_D>(&src);
    let p_feedback_data_d = project::<FEEDBACK_DATA_D>(&src);
    let p_verify_a = project::<VERIFY_A>(&src);
    let p_inspector = project::<INSPECTOR>(&src);
    let p_verify_vm = project::<VERIFY_VM>(&src);
    let p_verify_io = project::<VERIFY_IO>(&src);
    let p_data_a = project::<DATA_A>(&src);
    let p_verify_b = project::<VERIFY_B>(&src);
    let p_verify_c = project::<VERIFY_C>(&src);
    let p_verify_d = project::<VERIFY_D>(&src);
    let p_data_b = project::<DATA_B>(&src);
    let p_data_c = project::<DATA_C>(&src);
    let p_data_d = project::<DATA_D>(&src);
    let p_tester = project::<TESTER>(&src);
    let p_test_vm = project::<TEST_VM>(&src);
    let p_test_io = project::<TEST_IO>(&src);
    let p_test_a = project::<TEST_A>(&src);
    let p_test_b = project::<TEST_B>(&src);
    let p_test_c = project::<TEST_C>(&src);
    let p_test_d = project::<TEST_D>(&src);
    let p_test_data_a = project::<TEST_DATA_A>(&src);
    let p_test_data_b = project::<TEST_DATA_B>(&src);
    let p_test_data_c = project::<TEST_DATA_C>(&src);
    let p_test_data_d = project::<TEST_DATA_D>(&src);
    let roles = [
        ("LINK_FILE", LINK_FILE),
        ("LINKER", LINKER),
        ("VALIDATOR_LINK_FILE", VALIDATOR_LINK_FILE),
        ("VALIDATOR_LINK_DATA", VALIDATOR_LINK_DATA),
        ("TESTER_LINK_FILE", TESTER_LINK_FILE),
        ("TESTER_LINK_DATA", TESTER_LINK_DATA),
        ("LINK_SERVICE", LINK_SERVICE),
        ("LINK_DATA", LINK_DATA),
        ("INTEGRATION_FILE", INTEGRATION_FILE),
        ("INTEGRATION_VM", INTEGRATION_VM),
        ("INTEGRATION_IO", INTEGRATION_IO),
        ("INTEGRATION_DATA", INTEGRATION_DATA),
        ("TESTER", TESTER),
        ("TEST_VM", TEST_VM),
        ("TEST_IO", TEST_IO),
        ("TEST_A", TEST_A),
        ("TEST_B", TEST_B),
        ("TEST_C", TEST_C),
        ("TEST_D", TEST_D),
        ("TEST_DATA_A", TEST_DATA_A),
        ("TEST_DATA_B", TEST_DATA_B),
        ("TEST_DATA_C", TEST_DATA_C),
        ("TEST_DATA_D", TEST_DATA_D),
        ("VERIFY_A", VERIFY_A),
        ("INSPECTOR", INSPECTOR),
        ("VERIFY_VM", VERIFY_VM),
        ("VERIFY_IO", VERIFY_IO),
        ("DATA_A", DATA_A),
        ("VERIFY_B", VERIFY_B),
        ("VERIFY_C", VERIFY_C),
        ("VERIFY_D", VERIFY_D),
        ("DATA_B", DATA_B),
        ("DATA_C", DATA_C),
        ("DATA_D", DATA_D),
        ("MOUNT", MOUNT),
        ("RACK", RACK),
        ("BUILDERS", BUILDERS),
        ("FILE_A", FILE_A),
        ("FILE_B", FILE_B),
        ("FILE_C", FILE_C),
        ("FILE_D", FILE_D),
        ("EFFECT_A", EFFECT_A),
        ("EFFECT_B", EFFECT_B),
        ("EFFECT_C", EFFECT_C),
        ("EFFECT_D", EFFECT_D),
        ("CORE_STORE", CORE_STORE),
        ("CONFIG_STORE", CONFIG_STORE),
        ("MODELS_STORE", MODELS_STORE),
        ("API_STORE", API_STORE),
        ("SLOT_0_STORE", SLOT_0_STORE),
        ("SLOT_1_STORE", SLOT_1_STORE),
        ("A", A),
        ("B", B),
        ("C", C),
        ("D", D),
        ("CORE", CORE),
        ("CONFIG", CONFIG),
        ("MODELS", MODELS),
        ("API", API),
        ("SLOT_0", SLOT_0),
        ("SLOT_1", SLOT_1),
        ("A_VM", A_VM),
        ("A_IO", A_IO),
        ("A_DATA", A_DATA),
        ("OBJECT_A", OBJECT_A),
        ("OBJECT_DATA_A", OBJECT_DATA_A),
        ("FEEDBACK_A", FEEDBACK_A),
        ("FEEDBACK_DATA_A", FEEDBACK_DATA_A),
        ("B_VM", B_VM),
        ("B_IO", B_IO),
        ("B_DATA", B_DATA),
        ("OBJECT_B", OBJECT_B),
        ("OBJECT_DATA_B", OBJECT_DATA_B),
        ("FEEDBACK_B", FEEDBACK_B),
        ("FEEDBACK_DATA_B", FEEDBACK_DATA_B),
        ("C_VM", C_VM),
        ("C_IO", C_IO),
        ("C_DATA", C_DATA),
        ("OBJECT_C", OBJECT_C),
        ("OBJECT_DATA_C", OBJECT_DATA_C),
        ("FEEDBACK_C", FEEDBACK_C),
        ("FEEDBACK_DATA_C", FEEDBACK_DATA_C),
        ("D_VM", D_VM),
        ("D_IO", D_IO),
        ("D_DATA", D_DATA),
        ("OBJECT_D", OBJECT_D),
        ("OBJECT_DATA_D", OBJECT_DATA_D),
        ("FEEDBACK_D", FEEDBACK_D),
        ("FEEDBACK_DATA_D", FEEDBACK_DATA_D),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let programs = [
        rows(&p_link_file),
        rows(&p_linker),
        rows(&p_validator_link_file),
        rows(&p_validator_link_data),
        rows(&p_tester_link_file),
        rows(&p_tester_link_data),
        rows(&p_link_service),
        rows(&p_link_data),
        rows(&p_integration_file),
        rows(&p_integration_vm),
        rows(&p_integration_io),
        rows(&p_integration_data),
        rows(&p_tester),
        rows(&p_test_vm),
        rows(&p_test_io),
        rows(&p_test_a),
        rows(&p_test_b),
        rows(&p_test_c),
        rows(&p_test_d),
        rows(&p_test_data_a),
        rows(&p_test_data_b),
        rows(&p_test_data_c),
        rows(&p_test_data_d),
        rows(&p_verify_a),
        rows(&p_inspector),
        rows(&p_verify_vm),
        rows(&p_verify_io),
        rows(&p_data_a),
        rows(&p_verify_b),
        rows(&p_verify_c),
        rows(&p_verify_d),
        rows(&p_data_b),
        rows(&p_data_c),
        rows(&p_data_d),
        rows(&p_mount),
        rows(&p_rack),
        rows(&p_builders),
        rows(&p_file_a),
        rows(&p_file_b),
        rows(&p_file_c),
        rows(&p_file_d),
        rows(&p_effect_a),
        rows(&p_effect_b),
        rows(&p_effect_c),
        rows(&p_effect_d),
        rows(&p_core_store),
        rows(&p_config_store),
        rows(&p_models_store),
        rows(&p_api_store),
        rows(&p_slot_0_store),
        rows(&p_slot_1_store),
        rows(&p_a),
        rows(&p_b),
        rows(&p_c),
        rows(&p_d),
        rows(&p_core),
        rows(&p_config),
        rows(&p_models),
        rows(&p_api),
        rows(&p_slot_0),
        rows(&p_slot_1),
        rows(&p_a_vm),
        rows(&p_a_io),
        rows(&p_a_data),
        rows(&p_object_a),
        rows(&p_object_data_a),
        rows(&p_feedback_a),
        rows(&p_feedback_data_a),
        rows(&p_b_vm),
        rows(&p_b_io),
        rows(&p_b_data),
        rows(&p_object_b),
        rows(&p_object_data_b),
        rows(&p_feedback_b),
        rows(&p_feedback_data_b),
        rows(&p_c_vm),
        rows(&p_c_io),
        rows(&p_c_data),
        rows(&p_object_c),
        rows(&p_object_data_c),
        rows(&p_feedback_c),
        rows(&p_feedback_data_c),
        rows(&p_d_vm),
        rows(&p_d_io),
        rows(&p_d_data),
        rows(&p_object_d),
        rows(&p_object_data_d),
        rows(&p_feedback_d),
        rows(&p_feedback_data_d),
    ];
    let projection = serde_json::json!({"type":"compiled_projection","format_version":1,"task":"10H","session":SESSION,"roles":roles,"programs":programs.as_slice()});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let id = SessionId::new(SESSION);
    let (mut connection, mut io, [term_a, term_b, term_c, term_d, term_v, term_t, term_i]) =
        Bus::open(
            [
                AGENTS[0],
                AGENTS[1],
                AGENTS[2],
                AGENTS[3],
                "VALIDATOR",
                "TEST_RUNNER",
                "INTEGRATOR",
            ],
            [
                LINK_FILE,
                LINKER,
                LINK_SERVICE,
                FEEDBACK_DATA_A,
                FEEDBACK_DATA_B,
                FEEDBACK_DATA_C,
                FEEDBACK_DATA_D,
                VALIDATOR_LINK_DATA,
                TESTER_LINK_DATA,
                INTEGRATION_DATA,
                INTEGRATION_FILE,
                TEST_A,
                TEST_DATA_A,
                TEST_B,
                TEST_DATA_B,
                TEST_C,
                TEST_DATA_C,
                TEST_D,
                TEST_DATA_D,
                VERIFY_A,
                VERIFY_B,
                VERIFY_C,
                VERIFY_D,
                INSPECTOR,
                FILE_A,
                FILE_B,
                FILE_C,
                FILE_D,
                EFFECT_A,
                EFFECT_B,
                EFFECT_C,
                EFFECT_D,
                CORE_STORE,
                CONFIG_STORE,
                MODELS_STORE,
                API_STORE,
                SLOT_0_STORE,
                SLOT_1_STORE,
                A,
                B,
                C,
                D,
                CORE,
                CONFIG,
                MODELS,
                API,
                SLOT_0,
                SLOT_1,
            ]
            .map(|role| (id, role)),
        );
    let (bus, effects) = connection.split();
    let [
        interrupt_a,
        interrupt_b,
        interrupt_c,
        interrupt_d,
        interrupt_v,
        interrupt_t,
        interrupt_i,
    ] = [
        &term_a, &term_b, &term_c, &term_d, &term_v, &term_t, &term_i,
    ]
    .map(|terminal| terminal.read_interrupt(bus));
    let [
        material_interrupt_a,
        material_interrupt_b,
        material_interrupt_c,
        material_interrupt_d,
    ] = [&term_a, &term_b, &term_c, &term_d].map(|terminal| terminal.read_interrupt(bus));
    let assessment_interrupt = term_i.read_interrupt(bus);
    let [
        validation_interrupt_a,
        validation_interrupt_b,
        validation_interrupt_c,
        validation_interrupt_d,
    ] = core::array::from_fn(|_| term_t.read_interrupt(bus));
    bus.projected(projection);
    let observe = |event| bus.capture(event);
    let mut memory = vec![0; 2 * 1024 * 1024];
    let actual_outputs = core::array::from_fn::<_, 4, _>(|_| Cell::new(None));
    let mut kit = SessionKitStorage::uninit();
    let rv = kit.init().rendezvous(&mut memory, &bus.transport)?;
    rv.set_resolver(
        &p_effect_a,
        ResolverRef::<980>::decision_state(&actual_outputs[0], changed::<CORE>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_a,
        ResolverRef::<981>::decision_state(&actual_outputs[0], changed::<CONFIG>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_b,
        ResolverRef::<982>::decision_state(&actual_outputs[1], changed::<CORE>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_b,
        ResolverRef::<983>::decision_state(&actual_outputs[1], changed::<MODELS>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_c,
        ResolverRef::<984>::decision_state(&actual_outputs[2], changed::<API>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_c,
        ResolverRef::<985>::decision_state(&actual_outputs[2], changed::<MODELS>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_d,
        ResolverRef::<986>::decision_state(&actual_outputs[3], changed::<API>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.set_resolver(
        &p_effect_d,
        ResolverRef::<987>::decision_state(&actual_outputs[3], changed::<CONFIG>),
    )
    .map_err(|e| ShellError::message(format!("{e:?}")))?;
    rv.observe(&observe);
    let producer = rv.tap();
    let result = hibana_runtime::race(
        async {
            let mut mount = rv.enter(id, &p_mount)?;
            let mut rack = rv.enter(id, &p_rack)?;
            let mut builders = rv.enter(id, &p_builders)?;
            mount.send::<Loan<FILE_A>>(rv.enter(id, &p_file_a)?).await?;
            let file_a = rack.recv::<Loan<FILE_A>>().await?;
            mount.send::<Loan<FILE_B>>(rv.enter(id, &p_file_b)?).await?;
            let file_b = rack.recv::<Loan<FILE_B>>().await?;
            mount.send::<Loan<FILE_C>>(rv.enter(id, &p_file_c)?).await?;
            let file_c = rack.recv::<Loan<FILE_C>>().await?;
            mount.send::<Loan<FILE_D>>(rv.enter(id, &p_file_d)?).await?;
            let file_d = rack.recv::<Loan<FILE_D>>().await?;
            mount
                .send::<Loan<EFFECT_A>>(rv.enter(id, &p_effect_a)?)
                .await?;
            let effect_a = rack.recv::<Loan<EFFECT_A>>().await?;
            mount
                .send::<Loan<EFFECT_B>>(rv.enter(id, &p_effect_b)?)
                .await?;
            let effect_b = rack.recv::<Loan<EFFECT_B>>().await?;
            mount
                .send::<Loan<EFFECT_C>>(rv.enter(id, &p_effect_c)?)
                .await?;
            let effect_c = rack.recv::<Loan<EFFECT_C>>().await?;
            mount
                .send::<Loan<EFFECT_D>>(rv.enter(id, &p_effect_d)?)
                .await?;
            let effect_d = rack.recv::<Loan<EFFECT_D>>().await?;
            mount
                .send::<Loan<CORE_STORE>>(rv.enter(id, &p_core_store)?)
                .await?;
            let core_store = rack.recv::<Loan<CORE_STORE>>().await?;
            mount
                .send::<Loan<CONFIG_STORE>>(rv.enter(id, &p_config_store)?)
                .await?;
            let config_store = rack.recv::<Loan<CONFIG_STORE>>().await?;
            mount
                .send::<Loan<MODELS_STORE>>(rv.enter(id, &p_models_store)?)
                .await?;
            let models_store = rack.recv::<Loan<MODELS_STORE>>().await?;
            mount
                .send::<Loan<API_STORE>>(rv.enter(id, &p_api_store)?)
                .await?;
            let api_store = rack.recv::<Loan<API_STORE>>().await?;
            mount
                .send::<Loan<SLOT_0_STORE>>(rv.enter(id, &p_slot_0_store)?)
                .await?;
            let slot_0_store = rack.recv::<Loan<SLOT_0_STORE>>().await?;
            mount
                .send::<Loan<SLOT_1_STORE>>(rv.enter(id, &p_slot_1_store)?)
                .await?;
            let slot_1_store = rack.recv::<Loan<SLOT_1_STORE>>().await?;
            mount.send::<Loan<A>>(rv.enter(id, &p_a)?).await?;
            let a = builders.recv::<Loan<A>>().await?;
            mount.send::<Loan<B>>(rv.enter(id, &p_b)?).await?;
            let b = builders.recv::<Loan<B>>().await?;
            mount.send::<Loan<C>>(rv.enter(id, &p_c)?).await?;
            let c = builders.recv::<Loan<C>>().await?;
            mount.send::<Loan<D>>(rv.enter(id, &p_d)?).await?;
            let d = builders.recv::<Loan<D>>().await?;
            mount
                .send::<Loan<LINK_FILE>>(rv.enter(id, &p_link_file)?)
                .await?;
            let link_file = rack.recv::<Loan<LINK_FILE>>().await?;
            mount
                .send::<Loan<LINK_SERVICE>>(rv.enter(id, &p_link_service)?)
                .await?;
            let physical_link = rack.recv::<Loan<LINK_SERVICE>>().await?;
            mount
                .send::<Loan<INTEGRATION_DATA>>(rv.enter(id, &p_integration_data)?)
                .await?;
            let assessment_data = rack.recv::<Loan<INTEGRATION_DATA>>().await?;
            mount
                .send::<Loan<VALIDATOR_LINK_DATA>>(rv.enter(id, &p_validator_link_data)?)
                .await?;
            let validator_link_data = rack.recv::<Loan<VALIDATOR_LINK_DATA>>().await?;
            mount
                .send::<Loan<TESTER_LINK_DATA>>(rv.enter(id, &p_tester_link_data)?)
                .await?;
            let tester_link_data = rack.recv::<Loan<TESTER_LINK_DATA>>().await?;
            mount
                .send::<Loan<FEEDBACK_DATA_A>>(rv.enter(id, &p_feedback_data_a)?)
                .await?;
            let material_data_a = rack.recv::<Loan<FEEDBACK_DATA_A>>().await?;
            mount
                .send::<Loan<FEEDBACK_DATA_B>>(rv.enter(id, &p_feedback_data_b)?)
                .await?;
            let material_data_b = rack.recv::<Loan<FEEDBACK_DATA_B>>().await?;
            mount
                .send::<Loan<FEEDBACK_DATA_C>>(rv.enter(id, &p_feedback_data_c)?)
                .await?;
            let material_data_c = rack.recv::<Loan<FEEDBACK_DATA_C>>().await?;
            mount
                .send::<Loan<FEEDBACK_DATA_D>>(rv.enter(id, &p_feedback_data_d)?)
                .await?;
            let material_data_d = rack.recv::<Loan<FEEDBACK_DATA_D>>().await?;
            mount.send::<Loan<LINKER>>(rv.enter(id, &p_linker)?).await?;
            let linker = builders.recv::<Loan<LINKER>>().await?;
            let inspection = rv.enter(id, &p_inspector)?;
            let verify_a = rv.enter(id, &p_verify_a)?;
            let verify_b = rv.enter(id, &p_verify_b)?;
            let verify_c = rv.enter(id, &p_verify_c)?;
            let verify_d = rv.enter(id, &p_verify_d)?;
            let mut test_owner = rv.enter(id, &p_tester)?;
            mount.send::<Loan<TEST_A>>(rv.enter(id, &p_test_a)?).await?;
            let test_a = test_owner.recv::<Loan<TEST_A>>().await?;
            mount.send::<Loan<TEST_B>>(rv.enter(id, &p_test_b)?).await?;
            let test_b = test_owner.recv::<Loan<TEST_B>>().await?;
            mount.send::<Loan<TEST_C>>(rv.enter(id, &p_test_c)?).await?;
            let test_c = test_owner.recv::<Loan<TEST_C>>().await?;
            mount.send::<Loan<TEST_D>>(rv.enter(id, &p_test_d)?).await?;
            let test_d = test_owner.recv::<Loan<TEST_D>>().await?;

            hibana_runtime::race(
                async {
                    async {
                        let mut memory = vec![0; crate::shell::GUEST_MEMORY_BYTES];
                        let [mut order, mut reply] =
                            core::array::from_fn(|_| vec![0; crate::shell::GUEST_MEMORY_BYTES]);
                        let files = ChoreoFsFiles::new(rv.enter(id, &p_integration_vm)?)
                            .file(
                                ChoreoFsFile::new(
                                    INTEGRATION_FILES[0],
                                    rv.enter(id, &p_integration_file)?,
                                )
                                .file(INTEGRATION_FILES[1])?
                                .file(INTEGRATION_FILES[2])?
                                .file(INTEGRATION_FILES[3])?,
                            )?
                            .file(
                                ChoreoFsFile::new(INTEGRATION_FILES[4], link_file)
                                    .write_as::<LinkOrder>(&mut order)
                                    .read_as::<LinkReply>(&mut reply),
                            )?;
                        let mut storage = HibanaWasiGuestStorage::uninit();
                        let guest = storage.init(&module, GuestMemory::new(&mut memory), files)?;
                        let (exit, files) = guest.run_with_read_interrupt(interrupt_i).await?;
                        let (mut vm, (link, (file, ()))) = files.into_parts();
                        let status = exit.status() as i32;
                        link.into_endpoint().send::<FileExit>(&status).await?;
                        file.into_endpoint().send::<FileExit>(&status).await?;
                        vm.send::<Exit>(&status).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_integration_io)?,
                            PrivateFs::new(term_i, bus, &INTEGRATION_FILES),
                        )
                        .await?;
                    };
                    async {
                        wash::<A, FILE_A, A_VM, FEEDBACK_A, OBJECT_A>(
                            &module,
                            rv.enter(id, &p_a_vm)?,
                            file_a,
                            rv.enter(id, &p_feedback_a)?,
                            rv.enter(id, &p_object_a)?,
                            interrupt_a,
                        )
                        .await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_a_io)?,
                            PrivateFs::new(term_a, bus, &BUILDER_FILES[0]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_a_data)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[0][0]])
                            .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_object_data_a)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[0][4]])
                            .await?;
                    };
                    async {
                        wash::<B, FILE_B, B_VM, FEEDBACK_B, OBJECT_B>(
                            &module,
                            rv.enter(id, &p_b_vm)?,
                            file_b,
                            rv.enter(id, &p_feedback_b)?,
                            rv.enter(id, &p_object_b)?,
                            interrupt_b,
                        )
                        .await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_b_io)?,
                            PrivateFs::new(term_b, bus, &BUILDER_FILES[1]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_b_data)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[1][0]])
                            .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_object_data_b)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[1][4]])
                            .await?;
                    };
                    async {
                        wash::<C, FILE_C, C_VM, FEEDBACK_C, OBJECT_C>(
                            &module,
                            rv.enter(id, &p_c_vm)?,
                            file_c,
                            rv.enter(id, &p_feedback_c)?,
                            rv.enter(id, &p_object_c)?,
                            interrupt_c,
                        )
                        .await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_c_io)?,
                            PrivateFs::new(term_c, bus, &BUILDER_FILES[2]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_c_data)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[2][0]])
                            .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_object_data_c)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[2][4]])
                            .await?;
                    };
                    async {
                        wash::<D, FILE_D, D_VM, FEEDBACK_D, OBJECT_D>(
                            &module,
                            rv.enter(id, &p_d_vm)?,
                            file_d,
                            rv.enter(id, &p_feedback_d)?,
                            rv.enter(id, &p_object_d)?,
                            interrupt_d,
                        )
                        .await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_d_io)?,
                            PrivateFs::new(term_d, bus, &BUILDER_FILES[3]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_d_data)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[3][0]])
                            .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_object_data_d)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [BUILDER_FILES[3][4]])
                            .await?;
                    };
                    async {
                        let mut memory = vec![0; crate::shell::GUEST_MEMORY_BYTES];
                        let [
                            mut oa,
                            mut va,
                            mut ra,
                            mut ob,
                            mut vb,
                            mut rb,
                            mut oc,
                            mut vc,
                            mut rc,
                            mut od,
                            mut vd,
                            mut rd,
                        ] = core::array::from_fn(|_| vec![0; crate::shell::GUEST_MEMORY_BYTES]);
                        let files = ChoreoFsFiles::new(rv.enter(id, &p_verify_vm)?)
                            .file(
                                ChoreoFsFile::new(INSPECT_FILES[0], verify_a)
                                    .read_as::<Candidate>(&mut oa)
                                    .file(INSPECT_FILES[1])?
                                    .write_as::<VerifyFile<A>>(&mut va)
                                    .read_as::<ResultBytes<VERIFY_A>>(&mut ra),
                            )?
                            .file(
                                ChoreoFsFile::new(INSPECT_FILES[2], verify_b)
                                    .read_as::<Candidate>(&mut ob)
                                    .file(INSPECT_FILES[3])?
                                    .write_as::<VerifyFile<B>>(&mut vb)
                                    .read_as::<ResultBytes<VERIFY_B>>(&mut rb),
                            )?
                            .file(
                                ChoreoFsFile::new(INSPECT_FILES[4], verify_c)
                                    .read_as::<Candidate>(&mut oc)
                                    .file(INSPECT_FILES[5])?
                                    .write_as::<VerifyFile<C>>(&mut vc)
                                    .read_as::<ResultBytes<VERIFY_C>>(&mut rc),
                            )?
                            .file(
                                ChoreoFsFile::new(INSPECT_FILES[6], verify_d)
                                    .read_as::<Candidate>(&mut od)
                                    .file(INSPECT_FILES[7])?
                                    .write_as::<VerifyFile<D>>(&mut vd)
                                    .read_as::<ResultBytes<VERIFY_D>>(&mut rd),
                            )?
                            .file(ChoreoFsFile::new(
                                INSPECT_FILES[8],
                                rv.enter(id, &p_validator_link_file)?,
                            ))?;
                        let mut storage = HibanaWasiGuestStorage::uninit();
                        let guest = storage.init(&module, GuestMemory::new(&mut memory), files)?;
                        let (exit, files) = guest.run_with_read_interrupt(interrupt_v).await?;
                        let (mut vm, (build_status, (d, (c, (b, (a, ())))))) = files.into_parts();
                        let status = exit.status() as i32;
                        build_status
                            .into_endpoint()
                            .send::<FileExit>(&status)
                            .await?;
                        a.into_endpoint().send::<FileExit>(&status).await?;
                        b.into_endpoint().send::<FileExit>(&status).await?;
                        c.into_endpoint().send::<FileExit>(&status).await?;
                        d.into_endpoint().send::<FileExit>(&status).await?;
                        vm.send::<Exit>(&status).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_verify_io)?,
                            PrivateFs::new(term_v, bus, &INSPECT_FILES),
                        )
                        .await?;
                    };
                    async {
                        let mut ep = rv.enter(id, &p_data_a)?;
                        file_metadata::serve(
                            &mut ep.borrow(&mut ()),
                            [INSPECT_FILES[0], INSPECT_FILES[1]],
                        )
                        .await?;
                    };
                    async {
                        let mut ep = rv.enter(id, &p_data_b)?;
                        file_metadata::serve(
                            &mut ep.borrow(&mut ()),
                            [INSPECT_FILES[2], INSPECT_FILES[3]],
                        )
                        .await?;
                    };
                    async {
                        let mut ep = rv.enter(id, &p_data_c)?;
                        file_metadata::serve(
                            &mut ep.borrow(&mut ()),
                            [INSPECT_FILES[4], INSPECT_FILES[5]],
                        )
                        .await?;
                    };
                    async {
                        let mut ep = rv.enter(id, &p_data_d)?;
                        file_metadata::serve(
                            &mut ep.borrow(&mut ()),
                            [INSPECT_FILES[6], INSPECT_FILES[7]],
                        )
                        .await?;
                    };
                    async {
                        let mut memory = vec![0; crate::shell::GUEST_MEMORY_BYTES];
                        let [
                            mut va,
                            mut ra,
                            mut vb,
                            mut rb,
                            mut vc,
                            mut rc,
                            mut vd,
                            mut rd,
                        ] = core::array::from_fn(|_| vec![0; crate::shell::GUEST_MEMORY_BYTES]);
                        let files = ChoreoFsFiles::new(rv.enter(id, &p_test_vm)?)
                            .file(
                                ChoreoFsFile::new(TEST_FILES[0], test_a)
                                    .file(TEST_FILES[1])?
                                    .write_as::<TestFile<A>>(&mut va)
                                    .read_as::<ResultBytes<TEST_A>>(&mut ra),
                            )?
                            .file(
                                ChoreoFsFile::new(TEST_FILES[2], test_b)
                                    .file(TEST_FILES[3])?
                                    .write_as::<TestFile<B>>(&mut vb)
                                    .read_as::<ResultBytes<TEST_B>>(&mut rb),
                            )?
                            .file(
                                ChoreoFsFile::new(TEST_FILES[4], test_c)
                                    .file(TEST_FILES[5])?
                                    .write_as::<TestFile<C>>(&mut vc)
                                    .read_as::<ResultBytes<TEST_C>>(&mut rc),
                            )?
                            .file(
                                ChoreoFsFile::new(TEST_FILES[6], test_d)
                                    .file(TEST_FILES[7])?
                                    .write_as::<TestFile<D>>(&mut vd)
                                    .read_as::<ResultBytes<TEST_D>>(&mut rd),
                            )?
                            .file(ChoreoFsFile::new(
                                TEST_FILES[8],
                                rv.enter(id, &p_tester_link_file)?,
                            ))?;
                        let mut storage = HibanaWasiGuestStorage::uninit();
                        let guest = storage.init(&module, GuestMemory::new(&mut memory), files)?;
                        let (exit, files) = guest.run_with_read_interrupt(interrupt_t).await?;
                        let (mut vm, (build_status, (d, (c, (b, (a, ())))))) = files.into_parts();
                        let status = exit.status() as i32;
                        build_status
                            .into_endpoint()
                            .send::<FileExit>(&status)
                            .await?;
                        a.into_endpoint().send::<FileExit>(&status).await?;
                        b.into_endpoint().send::<FileExit>(&status).await?;
                        c.into_endpoint().send::<FileExit>(&status).await?;
                        d.into_endpoint().send::<FileExit>(&status).await?;
                        vm.send::<Exit>(&status).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_test_io)?,
                            PrivateFs::new(term_t, bus, &TEST_FILES),
                        )
                        .await?;
                    };
                    Ok::<(), ShellError>(())
                },
                async {
                    async {
                        super::publications::serve(
                            rv.enter(id, &p_test_data_a)?,
                            [(TEST_FILES[0], Some(TEST_DATA_A)), (TEST_FILES[1], None)],
                            validation_interrupt_a,
                        )
                        .await?;
                    };
                    async {
                        super::publications::serve(
                            rv.enter(id, &p_test_data_b)?,
                            [(TEST_FILES[2], Some(TEST_DATA_B)), (TEST_FILES[3], None)],
                            validation_interrupt_b,
                        )
                        .await?;
                    };
                    async {
                        super::publications::serve(
                            rv.enter(id, &p_test_data_c)?,
                            [(TEST_FILES[4], Some(TEST_DATA_C)), (TEST_FILES[5], None)],
                            validation_interrupt_c,
                        )
                        .await?;
                    };
                    async {
                        super::publications::serve(
                            rv.enter(id, &p_test_data_d)?,
                            [(TEST_FILES[6], Some(TEST_DATA_D)), (TEST_FILES[7], None)],
                            validation_interrupt_d,
                        )
                        .await?;
                    };
                    async {
                        let [a, b, c, d, _] = INTEGRATION_FILES;
                        super::publications::serve(
                            assessment_data,
                            [
                                (a, Some(EFFECT_A)),
                                (b, Some(EFFECT_B)),
                                (c, Some(EFFECT_C)),
                                (d, Some(EFFECT_D)),
                            ],
                            assessment_interrupt,
                        )
                        .await?;
                    };
                    async {
                        let [_, assessment, first, second, _] = BUILDER_FILES[0];
                        super::publications::serve(
                            material_data_a,
                            [
                                (
                                    assessment,
                                    Some(<BuilderAssessment as g::Message>::LOGICAL_LABEL),
                                ),
                                (first, Some(CORE)),
                                (second, Some(CONFIG)),
                            ],
                            material_interrupt_a,
                        )
                        .await?;
                    };
                    async {
                        let [_, assessment, first, second, _] = BUILDER_FILES[1];
                        super::publications::serve(
                            material_data_b,
                            [
                                (
                                    assessment,
                                    Some(<BuilderAssessment as g::Message>::LOGICAL_LABEL),
                                ),
                                (first, Some(CORE)),
                                (second, Some(MODELS)),
                            ],
                            material_interrupt_b,
                        )
                        .await?;
                    };
                    async {
                        let [_, assessment, first, second, _] = BUILDER_FILES[2];
                        super::publications::serve(
                            material_data_c,
                            [
                                (
                                    assessment,
                                    Some(<BuilderAssessment as g::Message>::LOGICAL_LABEL),
                                ),
                                (first, Some(API)),
                                (second, Some(MODELS)),
                            ],
                            material_interrupt_c,
                        )
                        .await?;
                    };
                    async {
                        let [_, assessment, first, second, _] = BUILDER_FILES[3];
                        super::publications::serve(
                            material_data_d,
                            [
                                (
                                    assessment,
                                    Some(<BuilderAssessment as g::Message>::LOGICAL_LABEL),
                                ),
                                (first, Some(API)),
                                (second, Some(CONFIG)),
                            ],
                            material_interrupt_d,
                        )
                        .await?;
                    };
                    async {
                        super::build_status::serve(validator_link_data, INSPECT_FILES[8]).await?;
                    };
                    async {
                        super::build_status::serve(tester_link_data, TEST_FILES[8]).await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_link_data)?;
                        file_metadata::serve(&mut data.borrow(&mut ()), [INTEGRATION_FILES[4]])
                            .await?;
                    };
                    async {
                        integrate(linker).await?;
                    };
                    async {
                        link_service(physical_link, &effects).await?;
                    };
                    async {
                        tester(test_owner, &effects).await?;
                    };
                    async {
                        inspector(inspection, &effects).await?;
                    };
                    async {
                        store::<CORE_STORE, CORE, A, B>(core_store, rv.enter(id, &p_core)?).await?;
                    };
                    async {
                        store::<CONFIG_STORE, CONFIG, A, D>(config_store, rv.enter(id, &p_config)?)
                            .await?;
                    };
                    async {
                        store::<MODELS_STORE, MODELS, B, C>(models_store, rv.enter(id, &p_models)?)
                            .await?;
                    };
                    async {
                        store::<API_STORE, API, C, D>(api_store, rv.enter(id, &p_api)?).await?;
                    };
                    async {
                        store::<SLOT_0_STORE, SLOT_0, A, B>(slot_0_store, rv.enter(id, &p_slot_0)?)
                            .await?;
                    };
                    async {
                        store::<SLOT_1_STORE, SLOT_1, C, D>(slot_1_store, rv.enter(id, &p_slot_1)?)
                            .await?;
                    };
                    async {
                        builder::<A, SLOT_0, CORE, CONFIG>(a).await?;
                    };
                    async {
                        compiler::<A, EFFECT_A, SLOT_0, CORE, CONFIG, VERIFY_A, TEST_A>(
                            effect_a,
                            &effects,
                            &actual_outputs[0],
                        )
                        .await?;
                    };
                    async {
                        builder::<B, SLOT_0, CORE, MODELS>(b).await?;
                    };
                    async {
                        compiler::<B, EFFECT_B, SLOT_0, CORE, MODELS, VERIFY_B, TEST_B>(
                            effect_b,
                            &effects,
                            &actual_outputs[1],
                        )
                        .await?;
                    };
                    async {
                        builder::<C, SLOT_1, API, MODELS>(c).await?;
                    };
                    async {
                        compiler::<C, EFFECT_C, SLOT_1, API, MODELS, VERIFY_C, TEST_C>(
                            effect_c,
                            &effects,
                            &actual_outputs[2],
                        )
                        .await?;
                    };
                    async {
                        builder::<D, SLOT_1, API, CONFIG>(d).await?;
                    };
                    async {
                        compiler::<D, EFFECT_D, SLOT_1, API, CONFIG, VERIFY_D, TEST_D>(
                            effect_d,
                            &effects,
                            &actual_outputs[3],
                        )
                        .await?;
                    };
                    Ok::<(), ShellError>(())
                },
            )
            .await
        },
        io.run(bus),
    )
    .await;
    bus.checkpoint(SESSION, producer.checkpoint());
    io.finish(
        bus,
        result,
        Some("10H four-builder compilation, artifact validation and testing"),
    )
    .await
}
