//! Link 15M's actual instrument requests and replies to each simulator effect.
mod deposition_closure;
mod disposition;
mod film_material;
mod film_publication;
mod instrument_requests;
mod material_closure;
mod measurement_material;
mod request_refusals;
mod requested_publication;
mod resolver_data;
mod result_closure;
mod result_forwarding;
mod result_publication;
mod validation_publication;
mod validation_refusals;

use crate::{
    evidence::Result,
    journal::{Journal, ReceiptTime, ScoreMatches, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Reply = (&'static str, &'static str, &'static str);
type Edge = (&'static str, &'static str, &'static str);

struct DataAudit {
    report: Value,
    frames: BTreeSet<u64>,
}

pub(crate) fn choice_mutations(journal: &Journal) -> Result<BTreeMap<u64, Vec<u8>>> {
    let mut changes = validation_publication::choice_mutations(journal)?;
    for (id, bytes) in disposition::choice_mutations(journal)? {
        if changes.insert(id, bytes).is_some() {
            return Err("a publication choice belongs to two input domains".into());
        }
    }
    for (id, bytes) in result_publication::replay_mutations(journal)? {
        if changes.insert(id, bytes).is_some() {
            return Err("a public result overlaps another mutation input domain".into());
        }
    }
    Ok(changes)
}

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let instrument_requests = instrument_requests::check(journal)?;
    let result_forwarding = result_forwarding::check(journal)?;
    let result_publication = result_publication::check(journal)?;
    let requested_publication = requested_publication::check(journal)?;
    let result_closure = result_closure::check(journal)?;
    let material_closure = material_closure::check(journal)?;
    let deposition_closure = deposition_closure::check(journal)?;
    let film_material = film_material::check(journal)?;
    let film_publication = film_publication::check(journal)?;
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
            .to_lowercase()
            .replace([' ', '-'], "_")
            .trim_matches('_')
            .to_owned();
        let (requests, reply): (&[Edge], Reply) = match (call.agent, call.tool, operation.as_str())
        {
            ("LITHOGRAPHER", "run_stepper_exposure", "photo_exposure") => (
                &[
                    ("LITHO_INBOX", "STEPPER", "Expose"),
                    ("STAGE", "STEPPER", "Permit"),
                ],
                ("STEPPER", "EXPOSURE_RESULT_DATA", "ExposurePublication"),
            ),
            ("LITHOGRAPHER", "check_monitoring", "exposure_dose") => (
                &[
                    ("DOSE_RESULT_FILE", "STAGE", "Dose"),
                    ("STAGE", "MONITOR_INPUT", "Dose"),
                    ("METER", "SENSOR", "Dose"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "DOSE_RESULT_DATA", "Dose"),
            ),
            ("LITHOGRAPHER", "run_etch_process", "read_etch_profile_sensors") => (
                &[
                    ("PROFILE_RESULT_FILE", "ETCH_POWER", "Profile"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                    ("ETCH_POWER", "STAGE", "Profile"),
                ],
                ("RIE", "PROFILE_RESULT_DATA", "ProfileReading"),
            ),
            ("LITHOGRAPHER", "run_etch_process", "pattern_transfer_etch") => (
                &[
                    ("PHOTO_FINISH_FILE", "RIE", "Pattern"),
                    ("RIE", "PLASMA_INPUT", "Pattern"),
                    ("RIE", "ETCH_POWER", "Pattern"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("RIE", "PLASMA_INPUT", "PatternLoaded"),
            ),
            ("LITHOGRAPHER", "check_monitoring", "etch_endpoint") => (
                &[
                    ("PATTERN_CHECK", "PATTERN_WAFER", "Endpoint"),
                    ("PATTERN_WAFER", "MONITOR_INPUT", "Endpoint"),
                    ("METER", "SENSOR", "Endpoint"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "PATTERN_CHECK", "Endpoint"),
            ),
            ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement") => (
                &[
                    ("FINAL_CD_FILE", "METROLOGY", "FinalCd"),
                    ("METROLOGY", "STEPPER", "FinalCd"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "FINAL_CD_FILE", "FinalCd"),
            ),
            ("DEPOSITOR", "run_deposition", "cvd_growth") => (
                &[("DEP_INBOX", "CVD_STAGE", "Growth")],
                ("CVD_STAGE", "GROWN_DATA", "GrowthCompletion"),
            ),
            ("DEPOSITOR", "check_monitoring", "deposition_rate") => (
                &[
                    ("DEP_INBOX", "CVD_STAGE", "Rate"),
                    ("PROBE", "MONITOR_INPUT", "Rate"),
                    ("METER", "SENSOR", "Rate"),
                    ("SENSOR", "METER", "Permit"),
                    ("MONITOR_INPUT", "PROBE", "Permit"),
                ],
                ("CVD_STAGE", "DEP_INBOX", "RateResult"),
            ),
            ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors") => (
                &[
                    ("DEP_INBOX", "CVD_STAGE", "ReadAlignment"),
                    ("CVD_STAGE", "STEPPER", "ReadAlignment"),
                    ("STEPPER", "DOSE_MONITOR", "ReadAlignment"),
                    ("STAGE", "DOSE_MONITOR", "Permit"),
                ],
                ("DOSE_MONITOR", "ALIGNMENT_DATA", "AlignmentReading"),
            ),
            ("DEPOSITOR", "run_metrology_measurement", "thickness_verification") => (
                &[
                    ("THICKNESS_FILE", "METROLOGY", "ThicknessVerification"),
                    ("METROLOGY", "STEPPER", "ThicknessVerification"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "THICKNESS_FILE", "ThicknessVerification"),
            ),
            ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum") => (
                &[
                    ("THICKNESS_FILE", "METROLOGY", "ReferenceDatum"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "THICKNESS_FILE", "ReferenceDatum"),
            ),
            ("ETCHER", "run_etch_process", "reactive_ion_etch") => (
                &[
                    ("ETCH_INBOX", "RIE", "ReactiveEtch"),
                    ("RIE", "ETCH_POWER", "ReactiveEtch"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("ETCH_RESIDENT", "ETCH_INBOX", "EtchResult"),
            ),
            ("ETCHER", "check_monitoring", "etch_rate") => (
                &[
                    ("ETCH_CALIBRATION_FILE", "ETCH_RESIDENT", "EtchRate"),
                    ("ETCH_RESIDENT", "MONITOR_INPUT", "EtchRate"),
                    ("METER", "SENSOR", "EtchRate"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("MONITOR_INPUT", "ETCH_CALIBRATION_FILE", "EtchRate"),
            ),
            ("ETCHER", "run_deposition", "read_film_stress_sensors") => (
                &[
                    ("ETCH_CALIBRATION_FILE", "ETCH_RESIDENT", "Stress"),
                    ("ETCH_RESIDENT", "CVD_STAGE", "Stress"),
                    ("CVD_STAGE", "ETCH_RESIDENT", "ChamberPermit"),
                ],
                ("ETCH_RESIDENT", "ETCH_CALIBRATION_FILE", "StressReading"),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "cd_measurement") => (
                &[("MEASURE_FILE", "METROLOGY", "CD")],
                ("METROLOGY", "MEASURE_FILE", "CD"),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "thickness_measurement") => (
                &[("FILM_MEASURE_FILE", "METROLOGY", "Thickness")],
                (
                    "FILM_RESULT_PRODUCER",
                    "FILM_RESULT_DATA",
                    "MeasurementCompletion",
                ),
            ),
            ("METROLOGY_ENGINEER", "run_metrology_measurement", "profile_measurement") => (
                &[("ETCH_MEASURE_FILE", "METROLOGY", "EtchProfile")],
                ("METROLOGY", "ETCH_MEASURE_FILE", "EtchProfile"),
            ),
            ("PROCESS_CONTROLLER", "check_monitoring", "cross_reference") => (
                &[
                    ("CONTROL_FILE", "METROLOGY", "CrossReference"),
                    ("METROLOGY", "MONITOR_INPUT", "CrossReference"),
                    ("METER", "SENSOR", "CrossReference"),
                    ("SENSOR", "METER", "Permit"),
                ],
                ("METROLOGY", "CONTROL_FILE", "CrossReferenceResult"),
            ),
            ("INTEGRATION_ENGINEER", "run_stepper_exposure", "overlay_alignment") => (
                &[
                    ("REFERENCE_FILE", "METROLOGY", "Mount"),
                    ("METROLOGY", "STEPPER", "Mount"),
                    ("STAGE", "METROLOGY", "Permit"),
                ],
                ("METROLOGY", "REFERENCE_FILE", "Mounted"),
            ),
            ("INTEGRATION_ENGINEER", "run_metrology_measurement", "overlay_alignment") => (
                &[("REFERENCE_FILE", "METROLOGY", "Measure")],
                ("METROLOGY", "REFERENCE_FILE", "Measured"),
            ),
            ("INTEGRATION_ENGINEER", "run_deposition", "film_integrity_check") => (
                &[
                    ("WAFER", "CVD_STAGE", "FilmIntegrity"),
                    ("CVD_STAGE", "METROLOGY", "FilmIntegrity"),
                    ("METROLOGY", "CVD_STAGE", "FilmIntegrity"),
                ],
                ("METROLOGY", "WAFER", "FilmIntegrityResult"),
            ),
            ("INTEGRATION_ENGINEER", "run_etch_process", "etch_uniformity_check") => (
                &[
                    ("WAFER", "RIE", "EtchUniformity"),
                    ("RIE", "METROLOGY", "EtchUniformity"),
                    ("METROLOGY", "ETCH_POWER", "EtchUniformity"),
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                ],
                ("METROLOGY", "WAFER", "EtchUniformityResult"),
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
        if let Some((instrument, overlay_contract)) = match operation.as_str() {
            "film_integrity_check" => Some(("CVD_STAGE", "FilmOverlayReceipt")),
            "etch_uniformity_check" => Some(("ETCH_POWER", "OverlayReceipt")),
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
                    named_id(labels, overlay_contract)?,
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
        let source = journal.role(from)?;
        let target = journal.role(to)?;
        let (returned, result) = call.result;
        // Every accepted P effect has a genuine private outcome even when its
        // guest never asks to read it. Requested public copies are checked by
        // their actual FIFO/read receipts, independently of effect completion.
        let (name, reply_payload) = if operation == "pattern_transfer_etch" {
            match result["success"].as_bool() {
                Some(true) => ("PatternLoaded", Wire(0xac06_1001)),
                Some(false) => ("PatternFailed", Wire(0xac06_1000)),
                None => return Err("Pattern result has no actual success value".into()),
            }
        } else {
            (name, bytes)
        };
        let label = named_id(labels, name)?;
        let reply = ReceiptTime::SentAfter(returned)
            .check(
                journal
                    .edge(source, target, label)
                    .filter(|(_, frame)| frame.payload == reply_payload),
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
        if operation == "thickness_measurement" {
            let request_id = request_frames
                .first()
                .and_then(|id| id.as_u64())
                .ok_or("M has no actual input request frame")?;
            let request = journal
                .frames
                .get(&request_id)
                .ok_or("M input request frame is absent")?;
            effect["film_material"] = measurement_material::check(journal, request, call)?;
        }
        if operation == "read_alignment_sensors" {
            // Both the data owner and the input service receive the same
            // physical outcome. EPF owns the actual Stage/STEP return order;
            // this check binds the typed branch to the real result bytes.
            let (name, payload) = match result["success"].as_bool() {
                Some(true) => ("AlignmentPassed", Wire(0xac06_1001)),
                Some(false) => ("AlignmentFailed", Wire(0xac06_1000)),
                None => return Err("alignment result has no actual success value".into()),
            };
            let outcome = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("DOSE_MONITOR")?,
                        journal.role("CVD_STAGE")?,
                        named_id(labels, name)?,
                    )
                    .filter(|(_, frame)| frame.payload == payload),
                &mut used,
                result,
            )?;
            effect["alignment_decision_frame"] = outcome.receipt["frame_id"].clone();
        }
        if operation == "etch_endpoint" {
            // The private40→46 raw83 carries this exact RPC result once.
            // The existing46→40 decision and public40→54 reply follow its
            // actual receives; a different authentic inspection cannot stand
            // in for this occurrence. EPF owns retry and custody ordering.
            let (name, payload) = match result["success"].as_bool() {
                Some(true) => ("EndpointPassed", Wire(0xac06_1001)),
                Some(false) => ("EndpointFailed", Wire(0xac06_1000)),
                None => return Err("Endpoint result has no actual success value".into()),
            };
            let completed = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("MONITOR_INPUT")?,
                        journal.role("PATTERN_WAFER")?,
                        named_id(labels, "Endpoint")?,
                    )
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                result,
            )?;
            let reported = ReceiptTime::SentAfter(completed.received).check_remaining(
                journal
                    .edge(
                        journal.role("PATTERN_WAFER")?,
                        journal.role("MONITOR_INPUT")?,
                        named_id(labels, name)?,
                    )
                    .filter(|(_, frame)| frame.payload == payload),
                &mut used,
                result,
            )?;
            if reported.first_poll <= completed.received || reply.first_poll <= reported.received {
                return Err("Endpoint outcome was forwarded before its actual receipt".into());
            }
            effect["private_completion_frame"] = completed.receipt["frame_id"].clone();
            effect["private_decision_frame"] = reported.receipt["frame_id"].clone();
        }
        if operation == "deposition_rate" {
            // The sender retains this actual physical result immediately
            // after the real typed send completes, before publishing63.
            // Its checked sender commit is the resolver-data update boundary.
            let (name, payload) = match result["success"].as_bool() {
                Some(true) => ("RatePassed", Wire(0xac06_1001)),
                Some(false) => ("RateFailed", Wire(0xac06_1000)),
                None => return Err("Rate result has no actual success value".into()),
            };
            let outcome = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("PROBE")?,
                        journal.role("MONITOR_INPUT")?,
                        named_id(labels, name)?,
                    )
                    .filter(|(_, frame)| frame.payload == payload),
                &mut used,
                result,
            )?;
            effect["rate_decision_frame"] = outcome.receipt["frame_id"].clone();
        }
        if operation == "reactive_ion_etch" {
            let (name, payload) = match result["success"].as_bool() {
                Some(true) => ("EtchLoaded", Wire(0xac06_1001)),
                Some(false) => ("EtchFailed", Wire(0xac06_1000)),
                None => return Err("Etch result has no actual success value".into()),
            };
            let outcome = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("RIE")?,
                        journal.role("ETCH_POWER")?,
                        named_id(labels, name)?,
                    )
                    .filter(|(_, frame)| frame.payload == payload),
                &mut used,
                result,
            )?;
            effect["etch_decision_frame"] = outcome.receipt["frame_id"].clone();
        }
        if operation == "exposure_dose" {
            // The independently published copy is the reply above. This is
            // the private result actually consumed by Stage in this visit;
            // another genuine, older Dose receipt is not interchangeable.
            let completion = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("MONITOR_INPUT")?,
                        journal.role("STAGE")?,
                        named_id(labels, "DoseCompletion")?,
                    )
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                result,
            )?;
            let (name, payload) = match result["success"].as_bool() {
                Some(true) => ("DosePassed", Wire(0xac06_1001)),
                Some(false) => ("DoseFailed", Wire(0xac06_1000)),
                None => return Err("Dose result has no actual success value".into()),
            };
            let reported = ReceiptTime::SentAfter(completion.received).check_remaining(
                journal
                    .edge(
                        journal.role("STAGE")?,
                        journal.role("STEPPER")?,
                        named_id(labels, name)?,
                    )
                    .filter(|(_, frame)| frame.payload == payload),
                &mut used,
                result,
            )?;
            if reported.first_poll <= completion.received {
                return Err("Dose decision preceded its actual received result".into());
            }
            effect["private_completion_frame"] = completion.receipt["frame_id"].clone();
            effect["private_decision_frame"] = reported.receipt["frame_id"].clone();
        }
        if operation == "pattern_transfer_etch" {
            // RIE owns the actual request, chamber permit, and physical return.
            // The result publisher learns this exact outcome through its own
            // receive; an older authentic Pattern result cannot replace it.
            effect["private_outcome_frame"] = reply.receipt["frame_id"].clone();
            if result["success"] == false {
                let mut received_material = returned;
                let mut failed_material = Vec::new();
                for (from, to) in [
                    ("RIE", "ETCH_POWER"),
                    ("ETCH_POWER", "MONITOR"),
                    ("MONITOR", "PHOTO_FINISH_DATA"),
                ] {
                    let material = ReceiptTime::SentAfter(returned).check_remaining(
                        journal
                            .edge(
                                journal.role(from)?,
                                journal.role(to)?,
                                named_id(labels, "PatternFailed")?,
                            )
                            .filter(|(_, frame)| frame.payload == Wire(0xac06_1000)),
                        &mut used,
                        result,
                    )?;
                    if material.first_poll <= received_material {
                        return Err(
                            "Pattern failure was forwarded before its actual receipt".into()
                        );
                    }
                    failed_material.push(material.receipt["frame_id"].clone());
                    received_material = material.received;
                }
                effect["failed_material_frames"] = json!(failed_material);
            }
        }
        if operation == "photo_exposure" {
            let completion = json!({"arguments": call.arguments, "result": result});
            let completed = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("STEPPER")?,
                        journal.role("DOSE_MONITOR")?,
                        named_id(labels, "ExposureCompletion")?,
                    )
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                &completion,
            )?;
            let material = ReceiptTime::SentAfter(returned).check_remaining(
                journal
                    .edge(
                        journal.role("DOSE_MONITOR")?,
                        journal.role("RIE")?,
                        named_id(labels, "ExposureCompletion")?,
                    )
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                &completion,
            )?;
            let exposure_receipt = result["data"]["receipt"]
                .as_u64()
                .filter(|receipt| *receipt != 0)
                .ok_or("exposure completion has no actual wafer receipt")?;
            if result["success"] != true
                || result["tool_name"] != call.tool
                || result["data"]["engineer"] != call.agent
                || result["data"]["process"] != "photo_exposure"
                || result["data"]["wafer_loads"]["photo_exposure"].as_u64()
                    != Some(exposure_receipt)
            {
                return Err("exposure completion identifies a different actual wafer".into());
            }
            let dose = one(journal.calls.values().filter(|candidate| {
                candidate.agent == call.agent
                    && candidate.tool == "check_monitoring"
                    && candidate.result.1["success"] == true
                    && candidate.result.1["data"]["check_type"] == "exposure_dose"
                    && candidate.result.1["data"]["inputs"] == json!([exposure_receipt])
            }))?;
            let dose_receipt = dose.result.1["data"]["receipt"]
                .as_u64()
                .filter(|receipt| *receipt != 0)
                .ok_or("calibrated exposure has no actual dose receipt")?;
            let profile = one(journal.calls.values().filter(|candidate| {
                candidate.agent == call.agent
                    && candidate.tool == "run_etch_process"
                    && candidate.result.1["success"] == true
                    && candidate.result.1["data"]["process"] == "read_etch_profile_sensors"
                    && candidate.result.1["data"]["inputs"]
                        == json!([exposure_receipt, dose_receipt])
            }))?;
            for calibration in [dose, profile] {
                if calibration.result.1["data"]["wafer_loads"]["photo_exposure"].as_u64()
                    != Some(exposure_receipt)
                {
                    return Err("stage calibration identifies a different exposure wafer".into());
                }
            }
            let profile_completion = json!({
                "arguments": profile.arguments,
                "result": profile.result.1,
            });
            let profile_material = ReceiptTime::SentAfter(profile.result.0).check_remaining(
                journal
                    .edge(
                        journal.role("RIE")?,
                        journal.role("DOSE_MONITOR")?,
                        named_id(labels, "ProfileCompletion")?,
                    )
                    .filter(|(_, frame)| frame.payload == bytes),
                &mut used,
                &profile_completion,
            )?;
            let calibration_completion = json!({
                "dose": {"arguments": dose.arguments, "result": dose.result.1},
                "profile": profile_completion,
            });
            let calibration_material = ReceiptTime::SentAfter(profile.result.0.max(dose.result.0))
                .check_remaining(
                    journal
                        .edge(
                            journal.role("DOSE_MONITOR")?,
                            journal.role("STEPPER")?,
                            named_id(labels, "ProfileCompletion")?,
                        )
                        .filter(|(_, frame)| frame.payload == bytes),
                    &mut used,
                    &calibration_completion,
                )?;
            if profile_material.received >= calibration_material.first_poll
                || calibration_material.received >= completed.first_poll
                || completed.received >= material.first_poll
            {
                return Err("stage calibration material preceded its actual receive".into());
            }
            let next_exposure = journal
                .calls
                .values()
                .filter(|next| {
                    next.emitted > call.emitted
                        && next.agent == call.agent
                        && next.tool == call.tool
                        && next.result.1["data"]["process"] == "photo_exposure"
                })
                .map(|next| next.emitted)
                .min()
                .unwrap_or(usize::MAX);
            let stage = journal.role("STAGE")?;
            let (dose_return_stage, _) = journal.unique_receive(
                ("DOSE_MONITOR", "STEPPER", "Loan"),
                (dose.result.0 + 1)..profile.emitted,
                &mut used,
                |frame| frame.payload.endpoint_role().map(u64::from) == Some(stage),
            )?;
            let (profile_stage, _) = journal.unique_receive(
                ("STEPPER", "RIE", "Loan"),
                (dose.result.0 + 1)..profile.emitted,
                &mut used,
                |frame| frame.payload.endpoint_role().map(u64::from) == Some(stage),
            )?;
            let (returned_stage, _) = journal.unique_receive(
                ("RIE", "STEPPER", "Loan"),
                (returned.max(profile.result.0) + 1)..next_exposure,
                &mut used,
                |frame| {
                    frame.payload.endpoint_role().map(u64::from) == Some(stage)
                        && material.received < frame.first_poll
                },
            )?;
            effect["completion_frame"] = completed.receipt["frame_id"].clone();
            effect["material_frame"] = material.receipt["frame_id"].clone();
            effect["dose_return_stage_frame"] = json!(dose_return_stage);
            effect["profile_stage_frame"] = json!(profile_stage);
            effect["returned_stage_frame"] = json!(returned_stage);
            effect["exposure_wafer_receipt"] = json!(exposure_receipt);
            effect["dose_receipt"] = json!(dose_receipt);
            effect["profile_material_frame"] = profile_material.receipt["frame_id"].clone();
            effect["calibration_material_frame"] = calibration_material.receipt["frame_id"].clone();
        }
        if result["success"] == true
            && let Some((from, to, label, wafer)) = match operation.as_str() {
                "pattern_transfer_etch" => {
                    Some(("RIE", "ETCH_POWER", "MountedWafer", "PATTERN_WAFER"))
                }
                "etch_endpoint" => {
                    Some(("MONITOR", "ETCH_POWER", "MountedWafer", "PATTERN_WAFER"))
                }
                "reactive_ion_etch" => {
                    Some(("RIE", "ETCH_POWER", "EtchResidentTransfer", "ETCH_RESIDENT"))
                }
                "read_film_stress_sensors" => {
                    Some(("ETCH_POWER", "RIE", "EtchResidentTransfer", "ETCH_RESIDENT"))
                }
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
                (from, to, label),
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
    for (from, to, name) in [
        ("STEPPER", "DOSE_MONITOR", "ExposureCompletion"),
        ("DOSE_MONITOR", "RIE", "ExposureCompletion"),
        ("RIE", "DOSE_MONITOR", "ProfileCompletion"),
        ("DOSE_MONITOR", "STEPPER", "ProfileCompletion"),
    ] {
        for (id, frame) in journal.edge(
            journal.role(from)?,
            journal.role(to)?,
            named_id(labels, name)?,
        ) {
            if frame.payload != bytes || !used.contains(id) {
                return Err("unmatched exposure/profile completion material receipt".into());
            }
        }
    }
    for (from, to, name, payload) in [
        (
            "STEPPER",
            "EXPOSURE_RESULT_DATA",
            "ExposurePublication",
            bytes,
        ),
        ("MONITOR_INPUT", "STAGE", "DoseCompletion", bytes),
        ("STAGE", "STEPPER", "DosePassed", Wire(0xac06_1001)),
        ("STAGE", "STEPPER", "DoseFailed", Wire(0xac06_1000)),
        ("MONITOR_INPUT", "PATTERN_WAFER", "Endpoint", bytes),
        (
            "PATTERN_WAFER",
            "MONITOR_INPUT",
            "EndpointPassed",
            Wire(0xac06_1001),
        ),
        (
            "PATTERN_WAFER",
            "MONITOR_INPUT",
            "EndpointFailed",
            Wire(0xac06_1000),
        ),
        ("CVD_STAGE", "GROWN_DATA", "GrowthCompletion", bytes),
        ("PROBE", "MONITOR_INPUT", "RatePassed", Wire(0xac06_1001)),
        ("PROBE", "MONITOR_INPUT", "RateFailed", Wire(0xac06_1000)),
        ("RIE", "ETCH_POWER", "EtchLoaded", Wire(0xac06_1001)),
        ("RIE", "ETCH_POWER", "EtchFailed", Wire(0xac06_1000)),
        ("DOSE_MONITOR", "ALIGNMENT_DATA", "AlignmentReading", bytes),
        (
            "DOSE_MONITOR",
            "CVD_STAGE",
            "AlignmentPassed",
            Wire(0xac06_1001),
        ),
        (
            "DOSE_MONITOR",
            "CVD_STAGE",
            "AlignmentFailed",
            Wire(0xac06_1000),
        ),
        (
            "FILM_RESULT_PRODUCER",
            "FILM_RESULT_DATA",
            "MeasurementCompletion",
            bytes,
        ),
        ("RIE", "PLASMA_INPUT", "PatternLoaded", Wire(0xac06_1001)),
        ("RIE", "PLASMA_INPUT", "PatternFailed", Wire(0xac06_1000)),
        ("RIE", "ETCH_POWER", "PatternFailed", Wire(0xac06_1000)),
        ("ETCH_POWER", "MONITOR", "PatternFailed", Wire(0xac06_1000)),
        (
            "MONITOR",
            "PHOTO_FINISH_DATA",
            "PatternFailed",
            Wire(0xac06_1000),
        ),
    ] {
        for (id, frame) in journal.edge(
            journal.role(from)?,
            journal.role(to)?,
            named_id(labels, name)?,
        ) {
            if frame.payload != payload || !used.contains(id) {
                return Err("unmatched private physical result or typed decision".into());
            }
        }
    }
    let refusals = validation_refusals::check(journal, &mut used)?;
    let request_refusals = request_refusals::check(journal, &mut used)?;
    let validation_publication = validation_publication::check(journal)?;
    let disposition = disposition::check(journal)?;
    used.extend(result_forwarding.frames);
    used.extend(result_publication.frames);
    used.extend(requested_publication.frames);
    used.extend(result_closure.frames);
    used.extend(material_closure.frames);
    used.extend(validation_publication.frames);
    used.extend(disposition.frames);
    used.extend(film_publication.frames);
    used.extend(film_material.frames);
    used.extend(deposition_closure.frames);
    for (&id, frame) in journal.application_data() {
        if let Wire(schema) = frame.payload
            && schema & 0xffff_ff00 == 0xac15_0000
        {
            used.insert(id); // Every request schema was checked before effect matching.
        }
    }
    journal.check_application_data(|id, _| used.contains(&id))?;
    Ok(
        json!({"effects": effects, "instrument_requests": instrument_requests,
        "validation_refusals":refusals,"result_forwarding":result_forwarding.report,
        "result_publication":result_publication.report,
        "requested_publication":requested_publication.report,
        "result_closure":result_closure.report,
        "material_closure":material_closure.report,
        "request_refusals":request_refusals,"validation_publication":validation_publication.report,
        "disposition":disposition.report,"film_publication":film_publication.report,
        "film_material":film_material.report,
        "deposition_closure":deposition_closure.report,
        "application_data_frames_checked":journal.application_data().count(),
        "actual_data_resolvers": resolver_data::check(journal, &effects)?}),
    )
}

/// These are links into the already checked execution, not a second protocol
/// interpreter. Both an accepted input and a decision retain their exact
/// producer/ordinal and unfolded source occurrence.
fn checked_position(order: &[Value], provenance: &Value) -> Result<usize> {
    let producer = provenance["producer"].as_u64().ok_or("EPF producer")?;
    let ordinal = provenance["ordinal"].as_u64().ok_or("EPF ordinal")?;
    let (position, checked) = one(order
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry["producer"] == producer && entry["ordinal"] == ordinal))?;
    for field in ["occurrence", "source_event"] {
        if provenance[field].as_u64().is_none() || checked[field] != provenance[field] {
            return Err(format!("resolver {field} differs from checked EPF occurrence").into());
        }
    }
    Ok(position)
}

/// Read the concrete visit returned by EPF's own checked source query. The
/// runtime decision's attribution may be an interior event of the same arm.
fn checked_route_visit(entry: &Value, scope: u16) -> Result<([u64; 2], u8)> {
    let visit = one(entry["route_visits"]
        .as_array()
        .ok_or("EPF route visit inventory")?
        .iter()
        .filter(|visit| visit["scope"] == scope))?;
    let span = visit["span"].as_array().ok_or("EPF route visit span")?;
    let [start, end] = span.as_slice() else {
        return Err("EPF route visit span length".into());
    };
    let start = start.as_u64().ok_or("EPF route visit start")?;
    let end = end.as_u64().ok_or("EPF route visit end")?;
    let occurrence = entry["occurrence"].as_u64().ok_or("EPF route occurrence")?;
    if !(start..end).contains(&occurrence) {
        return Err("EPF attribution is outside its reported route visit".into());
    }
    Ok((
        [start, end],
        u8::from(visit["right"].as_bool().ok_or("EPF route arm")?),
    ))
}
