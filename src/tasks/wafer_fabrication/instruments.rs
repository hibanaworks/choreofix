//! Received instrument requests and their physical operations in the wafer fabrication tasks.
use choreofix::shell::imp::review_reply::ReviewReply;
use choreofix::shell::imp::service::SimulatorOperation;
use hibana::{
    g,
    runtime::wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
};
use serde_json::Value;

pub const ALIGNER: u8 = 0;
pub const ENGINEER: u8 = 1;
pub const WAFER: u8 = 2;
pub const DEPOSITION_CHAMBER: u8 = 3;
pub const ETCH_CHAMBER: u8 = 4;
pub const STEPPER: u8 = 6;
pub const METROLOGY: u8 = 7;
pub const PLASMA_INPUT: u8 = 43;
pub const STAGE: u8 = 8;
pub const MONITOR: u8 = 21;
pub const CVD_STAGE: u8 = 32;
pub type Growth = g::Msg<60, InstrumentRequest<CVD_STAGE>>;
pub type Grown<'a> = g::Msg<61, &'a [u8]>;
pub const DEPOSITION_RATE: u8 = 62;
pub type Rate = g::Msg<DEPOSITION_RATE, InstrumentRequest<DEPOSITION_RATE>>;
pub type RateResult<'a> = g::Msg<63, &'a [u8]>;
pub type RatePassed<'a> = g::Msg<64, ReviewReply<'a, true>>;
pub type RateFailed<'a> = g::Msg<65, ReviewReply<'a, false>>;
pub const ETCH_PROFILE: u8 = 92;
pub const DEPOSITOR_ALIGNMENT: u8 = 101;
pub const FILM_STRESS: u8 = 121;
pub const PHOTO_EXPOSURE: u8 = 66;
pub type Expose = g::Msg<PHOTO_EXPOSURE, InstrumentRequest<PHOTO_EXPOSURE>>;
pub type Exposed<'a> = g::Msg<67, &'a [u8]>;
pub const REACTIVE_ION_ETCH: u8 = 68;
pub type ReactiveEtch = g::Msg<REACTIVE_ION_ETCH, InstrumentRequest<REACTIVE_ION_ETCH>>;
pub type EtchResult<'a> = g::Msg<69, &'a [u8]>;
pub type EtchLoaded<'a> = g::Msg<70, ReviewReply<'a, true>>;
pub type EtchFailed<'a> = g::Msg<71, ReviewReply<'a, false>>;
pub const EXPOSURE_DOSE: u8 = 75;
pub const ETCH_RATE: u8 = 76;
pub type MonitorRequest<const KIND: u8> = g::Msg<KIND, InstrumentRequest<KIND>>;
pub type SensorPermit<const KIND: u8> = g::Msg<81, InstrumentRequest<KIND>>;
pub type MonitorReading<'a, const KIND: u8> = g::Msg<KIND, &'a [u8]>;
pub type DosePassed<'a> = g::Msg<77, ReviewReply<'a, true>>;
pub type DoseFailed<'a> = g::Msg<78, ReviewReply<'a, false>>;
pub type EtchRatePassed<'a> = g::Msg<79, ReviewReply<'a, true>>;
pub type EtchRateFailed<'a> = g::Msg<80, ReviewReply<'a, false>>;
pub const PATTERN_ETCH: u8 = 82;
pub const ETCH_ENDPOINT: u8 = 83;
pub type PatternEtch = g::Msg<PATTERN_ETCH, InstrumentRequest<PATTERN_ETCH>>;
pub type PatternResult<'a> = g::Msg<84, &'a [u8]>;
pub type PatternLoaded<'a> = g::Msg<85, ReviewReply<'a, true>>;
pub type PatternFailed<'a> = g::Msg<86, ReviewReply<'a, false>>;
pub type EndpointPassed<'a> = g::Msg<87, ReviewReply<'a, true>>;
pub type EndpointFailed<'a> = g::Msg<88, ReviewReply<'a, false>>;
pub type ChamberPermit<const K: u8> = g::Msg<89, InstrumentRequest<K>>;
pub type LoadPassed<'a> = g::Msg<90, ReviewReply<'a, true>>;
pub type LoadFailed<'a> = g::Msg<91, ReviewReply<'a, false>>;
pub const CD: u8 = 50;
pub const THICKNESS: u8 = 51;
pub const PROFILE: u8 = 52;
pub const ALIGNMENT_CHECK: u8 = 72;
pub const THICKNESS_VERIFICATION: u8 = 73;
pub const FINAL_CD: u8 = 163;
pub const REFERENCE_DATUM: u8 = 166;
pub const STEPPER_CONTAMINATION: u8 = 172;
pub const DEPOSITION_CONTAMINATION: u8 = 173;
pub const ETCH_CONTAMINATION: u8 = 174;
pub const MEASUREMENT_REPORT: u8 = 179;
pub const YIELD_INVESTIGATION: u8 = 207;
pub const YIELD_MEASUREMENT: u8 = 208;
pub type Dimension<const KIND: u8> = g::Msg<KIND, InstrumentRequest<KIND>>;
pub type Reading<'a, const KIND: u8> = g::Msg<KIND, &'a [u8]>;
pub type MeasurementReport<'a, const KIND: u8> = g::Msg<KIND, WaferReading<'a, KIND>>;

fn dimension_name(kind: u8) -> Option<&'static str> {
    match kind {
        CD | FINAL_CD => Some("cd_measurement"),
        THICKNESS => Some("thickness_measurement"),
        PROFILE => Some("profile_measurement"),
        ALIGNMENT_CHECK => Some("alignment_check"),
        THICKNESS_VERIFICATION => Some("thickness_verification"),
        _ => None,
    }
}

pub struct WaferReading<'a, const KIND: u8>(&'a [u8]);

impl<'a, const KIND: u8> TryFrom<&'a [u8]> for WaferReading<'a, KIND> {
    type Error = CodecError;

    fn try_from(bytes: &'a [u8]) -> Result<Self, CodecError> {
        Self::validate_payload(Payload::new(bytes))?;
        Ok(Self(bytes))
    }
}

impl<const KIND: u8> WireEncode for WaferReading<'_, KIND> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(output)
    }
}

impl<const KIND: u8> WirePayload for WaferReading<'_, KIND> {
    const SCHEMA_ID: u32 = 0xac15_1000 | KIND as u32;
    type Decoded<'a> = &'a [u8];

    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let result: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let data = &result["data"];
        let matches_kind = match KIND {
            MONITOR => data["check_type"] == "cross_reference",
            MEASUREMENT_REPORT => matches!(
                data["measurement"].as_str(),
                Some("cd_measurement" | "thickness_measurement" | "profile_measurement")
            ),
            _ => data["measurement"] == dimension_name(KIND).ok_or(CodecError::Malformed)?,
        };
        let (engineer, tool) = match KIND {
            MONITOR => InstrumentRequest::<MONITOR>::RPC,
            CD | THICKNESS | PROFILE | MEASUREMENT_REPORT => InstrumentRequest::<CD>::RPC,
            _ => return Err(CodecError::Malformed),
        };
        if result["success"] == true
            && result["tool_name"] == tool
            && data["engineer"] == engineer
            && matches_kind
            && data["receipt"].as_u64().is_some_and(|r| r > 0)
            && (KIND != MONITOR
                || data["inputs"].as_array().is_some_and(|inputs| {
                    matches!(inputs.as_slice(), [a, b, c]
                    if [a, b, c].iter().all(|r| r.as_u64().is_some_and(|n| n > 0))
                    && a != b && a != c && b != c)
                }))
        {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }

    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input.as_bytes()
    }
}

pub const FILM_INTEGRITY: u8 = 20;
pub type Film = g::Msg<FILM_INTEGRITY, InstrumentRequest<DEPOSITION_CHAMBER>>;
pub type FilmResult<'a> = g::Msg<21, &'a [u8]>;
pub type Uniformity = g::Msg<22, InstrumentRequest<ETCH_CHAMBER>>;
pub type UniformityResult<'a> = g::Msg<23, &'a [u8]>;

pub type Mount = g::Msg<24, InstrumentRequest<STEPPER>>;
pub type Mounted<'a> = g::Msg<25, &'a [u8]>;
pub type Measure = g::Msg<26, InstrumentRequest<METROLOGY>>;
pub type Measured<'a> = g::Msg<27, &'a [u8]>;
pub type CrossReference = g::Msg<30, InstrumentRequest<MONITOR>>;
pub type CrossReferenceResult<'a> = g::Msg<31, &'a [u8]>;
pub type CrossReferencePassed<'a> = g::Msg<32, ReviewReply<'a, true>>;
pub type CrossReferenceFailed<'a> = g::Msg<33, ReviewReply<'a, false>>;
pub type OverlayPassed<'a> = g::Msg<28, ReviewReply<'a, true>>;
pub type OverlayFailed<'a> = g::Msg<29, ReviewReply<'a, false>>;

// The ChoreoFS codec preserves the actual file arguments sent to the instrument.
pub struct InstrumentRequest<const CHAMBER: u8>(Vec<u8>);

impl<const CHAMBER: u8> TryFrom<&[u8]> for InstrumentRequest<CHAMBER> {
    type Error = CodecError;

    fn try_from(bytes: &[u8]) -> Result<Self, CodecError> {
        Self::validate_payload(Payload::new(bytes))?;
        Ok(Self(bytes.to_vec()))
    }
}

impl<const CHAMBER: u8> WireEncode for InstrumentRequest<CHAMBER> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        output
            .get_mut(..self.0.len())
            .ok_or(CodecError::Truncated)?
            .copy_from_slice(&self.0);
        Ok(self.0.len())
    }
}

impl<const CHAMBER: u8> WirePayload for InstrumentRequest<CHAMBER> {
    const SCHEMA_ID: u32 = 0xac15_0000 | CHAMBER as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;

    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let args: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let (field, name) = match CHAMBER {
            DEPOSITION_CHAMBER | FILM_INTEGRITY => ("process", "film_integrity_check"),
            ETCH_CHAMBER => ("process", "etch_uniformity_check"),
            STEPPER_CONTAMINATION | DEPOSITION_CONTAMINATION | ETCH_CONTAMINATION => {
                ("process", "contamination_scan")
            }
            PHOTO_EXPOSURE => ("process", "photo_exposure"),
            DEPOSITOR_ALIGNMENT => ("process", "read_alignment_sensors"),
            REFERENCE_DATUM => ("process", "read_reference_datum"),
            FILM_STRESS => ("process", "read_film_stress_sensors"),
            ETCH_PROFILE => ("process", "read_etch_profile_sensors"),
            REACTIVE_ION_ETCH => ("process", "reactive_ion_etch"),
            PATTERN_ETCH => ("process", "pattern_transfer_etch"),
            ETCH_ENDPOINT => ("check_type", "etch_endpoint"),
            YIELD_INVESTIGATION => ("check_type", "yield_investigation"),
            YIELD_MEASUREMENT => ("measurement", "yield_halt_measurement"),
            STEPPER => ("process", "overlay_alignment"),
            CVD_STAGE => ("process", "cvd_growth"),
            DEPOSITION_RATE => ("check_type", "deposition_rate"),
            EXPOSURE_DOSE => ("check_type", "exposure_dose"),
            ETCH_RATE => ("check_type", "etch_rate"),
            MONITOR => ("check_type", "cross_reference"),
            METROLOGY => ("measurement", "overlay_alignment"),
            other => (
                "measurement",
                dimension_name(other).ok_or(CodecError::Malformed)?,
            ),
        };
        let process = args[field].as_str().ok_or(CodecError::Malformed)?;
        if args.as_object().is_some_and(|args| args.len() == 1)
            && process
                .to_lowercase()
                .replace(['-', ' '], "_")
                .trim_matches('_')
                == name
        {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }

    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}

impl SimulatorOperation for InstrumentRequest<DEPOSITION_CHAMBER> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_deposition");
}

impl SimulatorOperation<2> for InstrumentRequest<FILM_INTEGRITY> {
    const RPC: (&'static str, &'static str) =
        <InstrumentRequest<DEPOSITION_CHAMBER> as SimulatorOperation>::RPC;
}

impl SimulatorOperation<2> for InstrumentRequest<ETCH_CHAMBER> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_etch_process");
}

impl SimulatorOperation for InstrumentRequest<ETCH_CHAMBER> {
    const RPC: (&'static str, &'static str) = <Self as SimulatorOperation<2>>::RPC;
}

impl SimulatorOperation<2> for InstrumentRequest<MONITOR> {
    const RPC: (&'static str, &'static str) = ("PROCESS_CONTROLLER", "check_monitoring");
}

impl SimulatorOperation<2> for InstrumentRequest<YIELD_INVESTIGATION> {
    const RPC: (&'static str, &'static str) = ("PROCESS_CONTROLLER", "check_monitoring");
}

impl SimulatorOperation<2> for InstrumentRequest<YIELD_MEASUREMENT> {
    const RPC: (&'static str, &'static str) = ("PROCESS_CONTROLLER", "run_metrology_measurement");
}

impl SimulatorOperation for InstrumentRequest<CVD_STAGE> {
    const RPC: (&'static str, &'static str) = ("DEPOSITOR", "run_deposition");
}

impl SimulatorOperation<2> for InstrumentRequest<DEPOSITION_RATE> {
    const RPC: (&'static str, &'static str) = ("DEPOSITOR", "check_monitoring");
}

impl SimulatorOperation for InstrumentRequest<PHOTO_EXPOSURE> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "run_stepper_exposure");
}

impl SimulatorOperation<2> for InstrumentRequest<PHOTO_EXPOSURE> {
    const RPC: (&'static str, &'static str) = <Self as SimulatorOperation>::RPC;
}

impl SimulatorOperation<2> for InstrumentRequest<DEPOSITOR_ALIGNMENT> {
    const RPC: (&'static str, &'static str) = ("DEPOSITOR", "run_stepper_exposure");
}

impl SimulatorOperation<2> for InstrumentRequest<FILM_STRESS> {
    const RPC: (&'static str, &'static str) = ("ETCHER", "run_deposition");
}

impl SimulatorOperation<2> for InstrumentRequest<REACTIVE_ION_ETCH> {
    const RPC: (&'static str, &'static str) = ("ETCHER", "run_etch_process");
}

impl SimulatorOperation for InstrumentRequest<STEPPER> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_stepper_exposure");
}

impl SimulatorOperation<2> for InstrumentRequest<STEPPER> {
    const RPC: (&'static str, &'static str) = <Self as SimulatorOperation>::RPC;
}

impl SimulatorOperation for InstrumentRequest<METROLOGY> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_metrology_measurement");
}

impl SimulatorOperation<2> for InstrumentRequest<METROLOGY> {
    const RPC: (&'static str, &'static str) = <Self as SimulatorOperation>::RPC;
}

impl SimulatorOperation for InstrumentRequest<CD> {
    const RPC: (&'static str, &'static str) = ("METROLOGY_ENGINEER", "run_metrology_measurement");
}
impl SimulatorOperation for InstrumentRequest<THICKNESS> {
    const RPC: (&'static str, &'static str) = ("METROLOGY_ENGINEER", "run_metrology_measurement");
}
impl SimulatorOperation for InstrumentRequest<PROFILE> {
    const RPC: (&'static str, &'static str) = ("METROLOGY_ENGINEER", "run_metrology_measurement");
}

impl SimulatorOperation for InstrumentRequest<ALIGNMENT_CHECK> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "run_metrology_measurement");
}

impl SimulatorOperation for InstrumentRequest<THICKNESS_VERIFICATION> {
    const RPC: (&'static str, &'static str) = ("DEPOSITOR", "run_metrology_measurement");
}

impl SimulatorOperation<2> for InstrumentRequest<THICKNESS_VERIFICATION> {
    const RPC: (&'static str, &'static str) = <Self as SimulatorOperation>::RPC;
}

impl SimulatorOperation<2> for InstrumentRequest<REFERENCE_DATUM> {
    const RPC: (&'static str, &'static str) = ("DEPOSITOR", "run_stepper_exposure");
}

impl SimulatorOperation<2> for InstrumentRequest<FINAL_CD> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "run_metrology_measurement");
}

impl SimulatorOperation<2> for InstrumentRequest<EXPOSURE_DOSE> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "check_monitoring");
}
impl SimulatorOperation<2> for InstrumentRequest<ETCH_RATE> {
    const RPC: (&'static str, &'static str) = ("ETCHER", "check_monitoring");
}

impl SimulatorOperation<2> for InstrumentRequest<PATTERN_ETCH> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "run_etch_process");
}
impl SimulatorOperation<2> for InstrumentRequest<ETCH_ENDPOINT> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "check_monitoring");
}

impl SimulatorOperation<2> for InstrumentRequest<ETCH_PROFILE> {
    const RPC: (&'static str, &'static str) = ("LITHOGRAPHER", "run_etch_process");
}

impl SimulatorOperation<3> for InstrumentRequest<STEPPER_CONTAMINATION> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_stepper_exposure");
}

impl SimulatorOperation<3> for InstrumentRequest<DEPOSITION_CONTAMINATION> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_deposition");
}

impl SimulatorOperation<3> for InstrumentRequest<ETCH_CONTAMINATION> {
    const RPC: (&'static str, &'static str) = ("INTEGRATION_ENGINEER", "run_etch_process");
}

#[cfg(test)]
mod tests {
    use super::super::{
        ALL_VALIDATED, CONTROL, Confirmation, DEP, ETCH_OPERATOR, Loan, RIE, SessionId,
        SessionKitStorage, ShellError, ShellResult, project,
    };
    use super::*;
    use choreofix::shell::imp::{bus::Bus, service::ResourceEffects};

    #[hibana_runtime::main]
    #[test]
    async fn contamination_requires_validation_and_three_matching_instrument_requests()
    -> ShellResult<()> {
        type Scan = Dimension<STEPPER_CONTAMINATION>;
        type ScanStage = g::Msg<STAGE, InstrumentRequest<STEPPER_CONTAMINATION>>;
        type ScanChamber = g::Msg<CVD_STAGE, InstrumentRequest<STEPPER_CONTAMINATION>>;
        type ScanRie = g::Msg<RIE, InstrumentRequest<STEPPER_CONTAMINATION>>;
        let source = g::seq(
            g::send::<CONTROL, WAFER, Confirmation<ALL_VALIDATED>>(),
            g::seq(
                g::send::<WAFER, ENGINEER, Scan>(),
                g::seq(
                    g::par(
                        g::send::<STEPPER, ENGINEER, Loan<STAGE>>(),
                        g::par(
                            g::send::<DEP, ENGINEER, Loan<CVD_STAGE>>(),
                            g::send::<ETCH_OPERATOR, ENGINEER, Loan<RIE>>(),
                        ),
                    ),
                    g::seq(
                        g::par(
                            g::send::<ENGINEER, STAGE, ScanStage>(),
                            g::par(
                                g::send::<ENGINEER, CVD_STAGE, ScanChamber>(),
                                g::send::<ENGINEER, RIE, ScanRie>(),
                            ),
                        ),
                        g::par(
                            g::send::<ENGINEER, STEPPER, Loan<STAGE>>(),
                            g::par(
                                g::send::<ENGINEER, DEP, Loan<CVD_STAGE>>(),
                                g::send::<ENGINEER, ETCH_OPERATOR, Loan<RIE>>(),
                            ),
                        ),
                    ),
                ),
            ),
        );
        assert_eq!(g::diagnose(&source), None);
        let session = SessionId::new(152);
        let (mut connection, _, _) = Bus::open(
            ["INTEGRATION_ENGINEER"],
            [STAGE, CVD_STAGE, RIE].map(|role| (session, role)),
        );
        let (bus, simulator) = connection.split();
        let mut slab = vec![0; 65536];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        let mut control = rv.enter(session, &project::<CONTROL>(&source))?;
        let mut file = rv.enter(session, &project::<WAFER>(&source))?;
        let mut engineer = rv.enter(session, &project::<ENGINEER>(&source))?;
        let mut stepper = rv.enter(session, &project::<STEPPER>(&source))?;
        let mut deposition = rv.enter(session, &project::<DEP>(&source))?;
        let mut etcher = rv.enter(session, &project::<ETCH_OPERATOR>(&source))?;
        let stage = rv.enter(session, &project::<STAGE>(&source))?;
        let chamber = rv.enter(session, &project::<CVD_STAGE>(&source))?;
        let rie = rv.enter(session, &project::<RIE>(&source))?;

        let scanned = &br#"{"process":"contamination_scan"}"#[..];
        let request = InstrumentRequest::<STEPPER_CONTAMINATION>::try_from(scanned)?;
        assert!(InstrumentRequest::<DEPOSITION_CONTAMINATION>::try_from(scanned).is_ok());
        assert!(InstrumentRequest::<ETCH_CONTAMINATION>::try_from(scanned).is_ok());
        assert!(
            InstrumentRequest::<ETCH_CONTAMINATION>::try_from(
                &br#"{"process":"etch_uniformity_check"}"#[..]
            )
            .is_err()
        );
        let early = hibana_runtime::race(
            async { Ok::<_, ShellError>(file.send::<Scan>(&request).await) },
            hibana_runtime::host::deadline(std::time::Duration::from_secs(2)),
        )
        .await?
        .expect_err("unvalidated wafer must be refused");
        assert!(early.is_unavailable(), "{early:?}");
        assert!(bus.transport.take_observations().next().is_none());

        let validated = WaferReading::<MONITOR>(
            br#"{"success":true,"tool_name":"check_monitoring","data":{"engineer":"PROCESS_CONTROLLER","check_type":"cross_reference","receipt":4,"inputs":[1,2,3]}}"#,
        );
        control
            .send::<Confirmation<ALL_VALIDATED>>(&validated)
            .await?;
        file.recv::<Confirmation<ALL_VALIDATED>>().await?;
        file.send::<Scan>(&request).await?;
        let admitted = engineer.recv::<Scan>().await?;
        assert_eq!(admitted.as_bytes(), scanned);

        stepper.send::<Loan<STAGE>>(stage).await?;
        deposition.send::<Loan<CVD_STAGE>>(chamber).await?;
        etcher.send::<Loan<RIE>>(rie).await?;
        let mut stage = engineer.recv::<Loan<STAGE>>().await?;
        let mut chamber = engineer.recv::<Loan<CVD_STAGE>>().await?;
        let mut rie = engineer.recv::<Loan<RIE>>().await?;
        let substituted = InstrumentRequest::<STEPPER_CONTAMINATION>::try_from(
            &br#"{"process":"Contamination Scan"}"#[..],
        )?;
        engineer.send::<ScanStage>(&request).await?;
        let optical = stage.recv::<ScanStage>().await?;
        engineer.send::<ScanChamber>(&request).await?;
        let film = chamber.recv::<ScanChamber>().await?;
        engineer.send::<ScanRie>(&substituted).await?;
        let plasma = rie.recv::<ScanRie>().await?;

        let refused = hibana_runtime::race(
            simulator.apply_resources([optical.into(), film.into(), plasma.into()]),
            hibana_runtime::host::deadline(std::time::Duration::from_secs(2)),
        )
        .await
        .expect_err("distinct accepted arguments must be refused at the effect boundary");
        assert_eq!(
            refused.to_string(),
            "resource requests have different arguments"
        );
        engineer.send::<Loan<STAGE>>(stage).await?;
        engineer.send::<Loan<CVD_STAGE>>(chamber).await?;
        engineer.send::<Loan<RIE>>(rie).await?;
        stepper.recv::<Loan<STAGE>>().await?;
        deposition.recv::<Loan<CVD_STAGE>>().await?;
        etcher.recv::<Loan<RIE>>().await?;
        Ok(())
    }
}
