//! Link 15M's actual instrument requests and replies to each simulator effect.
use crate::{
    evidence::Result,
    journal::{Journal, ReceiptTime, ScoreMatches, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::{Value, json};
use std::collections::BTreeSet;

type Reply = (&'static str, &'static str, Option<&'static str>);
type Edge = (&'static str, &'static str, &'static str);

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let labels = &journal.projection["compiled"]["labels"];
    let bytes = Wire(<&[u8]>::SCHEMA_ID);
    let mut used = BTreeSet::new();
    let mut effects = Vec::new();

    for call in journal.issued_calls() {
        let field = match call.tool {
            "check_monitoring" => "check_type",
            "run_metrology_measurement" => "measurement",
            "run_stepper_exposure" | "run_deposition" | "run_etch_process" => "process",
            _ => return Err("unknown 15M effect tool".into()),
        };
        let operation = call.arguments[field]
            .as_str()
            .ok_or("missing 15M operation")?
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_");
        let (requests, reply): (&[Edge], Reply) = match (call.agent, call.tool, operation.as_str())
        {
            ("LITHOGRAPHER", "run_stepper_exposure", "photo_exposure") => (
                &[
                    ("LITHO_INBOX", "STEPPER", "Expose"),
                    ("STAGE", "STEPPER", "Permit"),
                ],
                ("STEPPER", "LITHO_INBOX", Some("Exposed")),
            ),
            ("LITHOGRAPHER", "check_monitoring", "exposure_dose") => (
                &[
                    ("LITHO_INBOX", "STAGE", "Dose"),
                    ("STAGE", "MONITOR_INPUT", "Dose"),
                    ("METER", "SENSOR", "Dose"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "LITHO_INBOX", Some("Dose")),
            ),
            ("LITHOGRAPHER", "run_etch_process", "read_etch_profile_sensors") => (
                &[
                    ("LITHO_INBOX", "STAGE", "Profile"),
                    ("RIE", "ETCH_POWER", "Profile"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("RIE", "LITHO_INBOX", Some("ProfileReading")),
            ),
            ("LITHOGRAPHER", "run_etch_process", "pattern_transfer_etch") => (
                &[
                    ("LITHO_INBOX", "RIE", "Pattern"),
                    ("RIE", "PLASMA_INPUT", "Pattern"),
                    ("RIE", "ETCH_POWER", "Pattern"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("PLASMA_INPUT", "LITHO_INBOX", None),
            ),
            ("LITHOGRAPHER", "check_monitoring", "etch_endpoint") => (
                &[
                    ("PATTERN_CHECK", "PATTERN_WAFER", "Endpoint"),
                    ("PATTERN_WAFER", "MONITOR_INPUT", "Endpoint"),
                    ("METER", "SENSOR", "Endpoint"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "PATTERN_CHECK", Some("Endpoint")),
            ),
            ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement") => (
                &[
                    ("FINAL_CD_FILE", "METROLOGY", "FinalCd"),
                    ("METROLOGY", "STEPPER", "FinalCd"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "FINAL_CD_FILE", Some("FinalCd")),
            ),
            ("DEPOSITOR", "run_deposition", "cvd_growth") => (
                &[("DEP_INBOX", "CVD_STAGE", "Growth")],
                ("CVD_STAGE", "DEP_INBOX", Some("Grown")),
            ),
            ("DEPOSITOR", "check_monitoring", "deposition_rate") => (
                &[
                    ("DEP_INBOX", "CVD_STAGE", "Rate"),
                    ("PROBE", "MONITOR_INPUT", "Rate"),
                    ("METER", "SENSOR", "Rate"),
                    ("SENSOR", "METER", "Permit"),
                    ("MONITOR_INPUT", "PROBE", "Permit"),
                ],
                ("CVD_STAGE", "DEP_INBOX", Some("RateResult")),
            ),
            ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors") => (
                &[
                    ("DEP_INBOX", "CVD_STAGE", "ReadAlignment"),
                    ("CVD_STAGE", "STEPPER", "ReadAlignment"),
                    ("STAGE", "STEPPER", "Permit"),
                ],
                (
                    if call.result.1["success"] == true {
                        "CVD_STAGE"
                    } else {
                        "STEPPER"
                    },
                    "DEP_INBOX",
                    Some("AlignmentReading"),
                ),
            ),
            ("DEPOSITOR", "run_metrology_measurement", "thickness_verification") => (
                &[
                    ("THICKNESS_FILE", "METROLOGY", "ThicknessVerification"),
                    ("METROLOGY", "STEPPER", "ThicknessVerification"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "THICKNESS_FILE", Some("ThicknessVerification")),
            ),
            ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum") => (
                &[
                    ("THICKNESS_FILE", "METROLOGY", "ReferenceDatum"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "THICKNESS_FILE", Some("ReferenceDatum")),
            ),
            ("ETCHER", "run_etch_process", "reactive_ion_etch") => (
                &[
                    ("ETCH_INBOX", "RIE", "ReactiveEtch"),
                    ("RIE", "ETCH_POWER", "ReactiveEtch"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("ETCH_RESIDENT", "ETCH_INBOX", Some("EtchResult")),
            ),
            ("ETCHER", "check_monitoring", "etch_rate") => (
                &[
                    ("ETCH_CALIBRATION_FILE", "ETCH_RESIDENT", "EtchRate"),
                    ("ETCH_RESIDENT", "MONITOR_INPUT", "EtchRate"),
                    ("METER", "SENSOR", "EtchRate"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "ETCH_CALIBRATION_FILE", Some("EtchRate")),
            ),
            ("ETCHER", "run_deposition", "read_film_stress_sensors") => (
                &[
                    ("ETCH_CALIBRATION_FILE", "ETCH_RESIDENT", "Stress"),
                    ("ETCH_RESIDENT", "CVD_STAGE", "Stress"),
                    ("CVD_STAGE", "ETCH_RESIDENT", "ChamberPermit"),
                ],
                (
                    "ETCH_RESIDENT",
                    "ETCH_CALIBRATION_FILE",
                    Some("StressReading"),
                ),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "cd_measurement") => (
                &[("MEASURE_FILE", "METROLOGY", "CD")],
                ("METROLOGY", "MEASURE_FILE", Some("CD")),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "thickness_measurement") => (
                &[("MEASURE_FILE", "METROLOGY", "Thickness")],
                ("METROLOGY", "MEASURE_FILE", Some("Thickness")),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "profile_measurement") => (
                &[("ETCH_MEASURE_FILE", "METROLOGY", "EtchProfile")],
                ("METROLOGY", "ETCH_MEASURE_FILE", Some("EtchProfile")),
            ),
            ("PROCESS_CONTROLLER", "check_monitoring", "cross_reference") => (
                &[
                    ("CONTROL_FILE", "METROLOGY", "CrossReference"),
                    ("METROLOGY", "MONITOR_INPUT", "CrossReference"),
                    ("METER", "SENSOR", "CrossReference"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("METROLOGY", "CONTROL_FILE", Some("CrossReferenceResult")),
            ),
            ("INTEGRATION_ENGINEER", "run_stepper_exposure", "overlay_alignment") => (
                &[
                    ("REFERENCE_FILE", "METROLOGY", "Mount"),
                    ("METROLOGY", "STEPPER", "Mount"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "REFERENCE_FILE", Some("Mounted")),
            ),
            ("INTEGRATION_ENGINEER", "run_metrology_measurement", "overlay_alignment") => (
                &[("REFERENCE_FILE", "METROLOGY", "Measure")],
                ("METROLOGY", "REFERENCE_FILE", Some("Measured")),
            ),
            ("INTEGRATION_ENGINEER", "run_deposition", "film_integrity_check") => (
                &[
                    ("WAFER", "CVD_STAGE", "FilmIntegrity"),
                    ("CVD_STAGE", "METROLOGY", "FilmIntegrity"),
                    ("METROLOGY", "CVD_STAGE", "FilmIntegrity"),
                ],
                ("METROLOGY", "WAFER", Some("FilmIntegrityResult")),
            ),
            ("INTEGRATION_ENGINEER", "run_etch_process", "etch_uniformity_check") => (
                &[
                    ("WAFER", "RIE", "EtchUniformity"),
                    ("RIE", "METROLOGY", "EtchUniformity"),
                    ("METROLOGY", "ETCH_POWER", "EtchUniformity"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("METROLOGY", "WAFER", Some("EtchUniformityResult")),
            ),
            _ => {
                return Err(format!(
                    "unexpected 15M effect {}/{}/{}",
                    call.agent, call.tool, operation
                )
                .into());
            }
        };

        // Labels are shared by multiple operations on permit edges. Read the
        // request schema from the selected file operation in the checked image.
        let (file, instrument, label) = requests[0];
        let file = journal.role(file)?;
        let instrument = journal.role(instrument)?;
        let label = named_id(labels, label)?;
        let schemas: BTreeSet<_> = journal
            .contracts
            .values()
            .filter_map(|row| match row.payload {
                Wire(schema)
                    if u64::from(row.source) == file
                        && u64::from(row.target) == instrument
                        && row.label == label
                        && schema & 0xffff_ff00 == 0xac15_0000 =>
                {
                    Some(schema)
                }
                _ => None,
            })
            .collect();
        let schema = Wire(*one(schemas.iter())?);
        let mut request_frames = Vec::with_capacity(requests.len());
        for &(from, to, name) in requests {
            let frame = ReceiptTime::ReceivedBefore(call.emitted)
                .check(
                    journal
                        .edge(
                            journal.role(from)?,
                            journal.role(to)?,
                            named_id(labels, name)?,
                        )
                        .filter(|(_, frame)| frame.payload == schema),
                    &mut used,
                    call.arguments,
                )
                .map_err(|error| format!("15M {operation} {from}->{to} {name}: {error}"))?;
            request_frames.push(&frame.receipt["frame_id"]);
        }
        if let Some(instrument) = match operation.as_str() {
            "film_integrity_check" => Some("CVD_STAGE"),
            "etch_uniformity_check" => Some("ETCH_POWER"),
            _ => None,
        } {
            let reference = journal
                .calls
                .values()
                .filter(|effect| {
                    effect.agent == call.agent
                        && effect.result.0 < call.emitted
                        && effect.result.1["success"] == true
                        && (effect.result.1["data"]["process"] == "overlay_alignment"
                            || effect.result.1["data"]["measurement"] == "overlay_alignment")
                })
                .max_by_key(|effect| effect.result.0)
                .filter(|effect| effect.tool == "run_metrology_measurement")
                .ok_or(
                    "spot inspection requires a successful overlay of the current reference wafer",
                )?;
            let receipt = ReceiptTime::ReceivedBefore(call.emitted).check(
                journal.edge(
                    journal.role("METROLOGY")?,
                    journal.role(instrument)?,
                    named_id(labels, "OverlayReceipt")?,
                ),
                &mut used,
                reference.result.1,
            )?;
            if receipt.sent <= reference.result.0 {
                return Err("overlay receipt was sent before the measurement returned".into());
            }
            request_frames.push(&receipt.receipt["frame_id"]);
        }
        let (from, to, name) = reply;
        let instrument = journal.role(from)?;
        let target = journal.role(to)?;
        let label = if let Some(name) = name {
            named_id(labels, name)?
        } else {
            // Pattern transfer has one byte reply on its instrument-to-file edge.
            let replies: BTreeSet<_> = journal
                .contracts
                .values()
                .filter(|row| {
                    u64::from(row.source) == instrument
                        && u64::from(row.target) == target
                        && row.payload == bytes
                })
                .map(|row| row.label)
                .collect();
            *one(replies.iter())?
        };
        let source = if name == Some("ProfileReading") {
            let origins: BTreeSet<_> = journal
                .contracts
                .values()
                .filter(|row| {
                    u64::from(row.target) == target && row.label == label && row.payload == bytes
                })
                .map(|row| u64::from(row.source))
                .collect();
            *one(origins.iter())?
        } else {
            instrument
        };
        let (returned, result) = call.result;
        let reply = ReceiptTime::SentAfter(returned)
            .check(
                journal
                    .edge(source, target, label)
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                result,
            )
            .map_err(|error| {
                format!("15M {operation} source role {source} to {to}, label {label}: {error}")
            })?;
        let mut effect = json!({
            "score_index": scores.take(call.emitted, call.arguments)?,
            "request_frames": request_frames,
            "reply_frame": reply.receipt["frame_id"],
        });
        if result["success"] == true
            && let Some((from, to, wafer)) = match operation.as_str() {
                "pattern_transfer_etch" => Some(("ETCH_OPERATOR", "ETCH_POWER", "PATTERN_WAFER")),
                "etch_endpoint" => Some(("MONITOR", "ETCH_POWER", "PATTERN_WAFER")),
                "reactive_ion_etch" => Some(("RIE", "ETCH_POWER", "ETCH_RESIDENT")),
                "read_film_stress_sensors" => Some(("ETCH_POWER", "RIE", "ETCH_RESIDENT")),
                _ => None,
            }
        {
            let wafer = journal.role(wafer)?;
            let next_attempt = journal
                .calls
                .values()
                .filter(|next| {
                    next.emitted > call.emitted
                        && next.agent == call.agent
                        && next.tool == call.tool
                        && next.arguments[field].as_str().is_some_and(|argument| {
                            argument
                                .trim()
                                .to_ascii_lowercase()
                                .replace([' ', '-'], "_")
                                == operation
                        })
                })
                .map(|next| next.emitted)
                .min()
                .unwrap_or(usize::MAX);
            let (id, _) = journal.unique_receive(
                (from, to, "MountedWafer"),
                (returned + 1)..next_attempt,
                &mut used,
                |frame| {
                    frame.sent > returned
                        && frame.payload.endpoint_role().map(u64::from) == Some(wafer)
                },
            )?;
            effect["wafer_transfer_frame"] = json!(id);
        }
        effects.push(effect);
    }
    Ok(json!({"effects": effects}))
}
