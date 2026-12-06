//! Match 15H effects to the instrument requests and replies in the EPF witness.
use crate::{
    evidence::Result,
    journal::{self, Journal, ReceiptTime, ScoreMatches},
    projection::ProjectedPayload::{Endpoint, Wire},
};
use hibana::runtime::wire::WirePayload;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    const INSTRUMENT_REQUEST: u32 = 0xac15_0000;
    const VALIDATION: u32 = 0xac15_1015;
    const MEASUREMENT_REPORT: u32 = 0xac15_10b3;
    const REVIEW_REPLY: u32 = 0xac06_1000;
    let bytes = Wire(<&[u8]>::SCHEMA_ID);
    let mut used = BTreeSet::new();
    let mut replies = BTreeSet::new();
    let mut effects = Vec::new();
    let mut report = Vec::new();
    for call in journal.issued_calls() {
        let field = match call.tool {
            "check_monitoring" => "check_type",
            "run_metrology_measurement" => "measurement",
            "run_deposition" | "run_etch_process" | "run_stepper_exposure" => "process",
            _ => return Err("unexpected 15H tool".into()),
        };
        let operation = call.arguments[field]
            .as_str()
            .ok_or("missing wafer operation")?
            .to_lowercase()
            .replace([' ', '-'], "_");
        // The operation fixes its wire schema, reply label and number of
        // admitted requests. The compiled image supplies the actual edges.
        let (kind, reply_label, requests) =
            match (call.agent, call.tool, operation.trim_matches('_')) {
                ("LITHOGRAPHER", "run_stepper_exposure", "photo_exposure") => (66, 67, 1),
                ("LITHOGRAPHER", "check_monitoring", "exposure_dose") => (75, 75, 2),
                ("LITHOGRAPHER", "run_etch_process", "read_etch_profile_sensors") => (92, 92, 2),
                ("LITHOGRAPHER", "run_etch_process", "pattern_transfer_etch") => (82, 84, 2),
                ("LITHOGRAPHER", "check_monitoring", "etch_endpoint") => (83, 83, 2),
                ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement") => (163, 163, 3),
                ("DEPOSITOR", "run_deposition", "cvd_growth") => (32, 61, 1),
                ("DEPOSITOR", "check_monitoring", "deposition_rate") => (62, 63, 2),
                ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors") => (101, 182, 2),
                ("DEPOSITOR", "run_metrology_measurement", "thickness_verification") => (73, 73, 2),
                ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum") => (166, 166, 3),
                ("ETCHER", "run_etch_process", "reactive_ion_etch") => (68, 69, 2),
                ("ETCHER", "check_monitoring", "etch_rate") => (76, 185, 2),
                ("ETCHER", "run_deposition", "read_film_stress_sensors") => (121, 186, 2),
                ("METROLOGY_ENGINEER", "run_metrology_measurement", "cd_measurement") => {
                    (50, 50, 1)
                }
                ("METROLOGY_ENGINEER", "run_metrology_measurement", "thickness_measurement") => {
                    (51, 51, 1)
                }
                ("METROLOGY_ENGINEER", "run_metrology_measurement", "profile_measurement") => {
                    (52, 52, 1)
                }
                ("PROCESS_CONTROLLER", "check_monitoring", "cross_reference") => (21, 31, 2),
                ("PROCESS_CONTROLLER", "check_monitoring", "yield_investigation") => (207, 207, 3),
                ("PROCESS_CONTROLLER", "run_metrology_measurement", "yield_halt_measurement") => {
                    (208, 208, 3)
                }
                ("INTEGRATION_ENGINEER", "run_stepper_exposure", "contamination_scan") => {
                    (172, 172, 4)
                }
                ("INTEGRATION_ENGINEER", "run_deposition", "contamination_scan") => (173, 173, 4),
                ("INTEGRATION_ENGINEER", "run_etch_process", "contamination_scan") => (174, 174, 4),
                ("INTEGRATION_ENGINEER", "run_stepper_exposure", "overlay_alignment") => (6, 25, 2),
                ("INTEGRATION_ENGINEER", "run_metrology_measurement", "overlay_alignment") => {
                    (7, 27, 3)
                }
                ("INTEGRATION_ENGINEER", "run_deposition", "film_integrity_check") => (3, 21, 2),
                ("INTEGRATION_ENGINEER", "run_etch_process", "etch_uniformity_check") => (4, 23, 2),
                _ => {
                    return Err(format!(
                        "unexpected 15H effect {}/{}/{}",
                        call.agent, call.tool, operation
                    )
                    .into());
                }
            };
        let schema = Wire(INSTRUMENT_REQUEST | kind);
        let edges: BTreeSet<_> = journal
            .contracts
            .values()
            .filter(|row| row.payload == schema)
            .map(|row| (u64::from(row.source), u64::from(row.target), row.label))
            .collect();
        if edges.len() != requests {
            return Err(format!(
                "15H operation {operation} has a different instrument receipt set"
            )
            .into());
        }
        let &(file, receiver, _) = journal::one(
            edges
                .iter()
                .filter(|&&(src, _, _)| !edges.iter().any(|&(_, dst, _)| dst == src)),
        )?;
        let mut input_frames = Vec::with_capacity(requests);
        for &(from, to, label) in &edges {
            let receipt = ReceiptTime::ReceivedBefore(call.emitted).check(
                journal
                    .edge(from, to, label)
                    .filter(|(_, f)| f.payload == schema),
                &mut used,
                call.arguments,
            )?;
            input_frames.push(&receipt.receipt["frame_id"]);
        }
        let (returned, result) = call.result;
        let reply = ReceiptTime::SentAfter(returned).check(
            journal
                .edge(receiver, file, reply_label)
                .filter(|(_, f)| f.payload == bytes),
            &mut used,
            result,
        )?;
        replies.insert((receiver, file, reply_label));
        if matches!(kind, 21 | 68) {
            let &(_, instrument, _) =
                journal::one(edges.iter().filter(|&&(src, _, _)| src == receiver))?;
            let success = result["success"]
                .as_bool()
                .ok_or("missing instrument result status")?;
            let label = match (kind, success) {
                (21, true) => 32,
                (21, false) => 33,
                (_, true) => 70,
                (_, false) => 71,
            };
            let decision = ReceiptTime::SentAfter(returned).check(
                journal
                    .edge(receiver, instrument, label)
                    .filter(|(_, f)| f.payload == Wire(REVIEW_REPLY | u32::from(success))),
                &mut used,
                result,
            )?;
            if decision.received >= reply.sent {
                return Err(
                    "wafer result returned before the instrument received its outcome".into(),
                );
            }
        }
        let index = scores.take(call.emitted, call.arguments)?;
        let mut effect = json!({"score_index":index,"request_frames":input_frames,
            "reply_frame":reply.receipt["frame_id"]});
        let retry_outcomes = match kind {
            50 => Some(([220, 219], 4)),
            51 => Some(([222, 221], 3)),
            52 => Some(([224, 223], 4)),
            62 => Some(([65, 64], 1)),
            75 => Some(([78, 77], 1)),
            76 => Some(([80, 79], 1)),
            92 => Some(([216, 215], 1)),
            207 => Some(([234, 233], 1)),
            208 => Some(([236, 235], 1)),
            174 => Some(([243, 242], 1)),
            7 => Some(([245, 244], 1)),
            163 => Some(([247, 246], 1)),
            73 => Some(([249, 248], 1)),
            4 => Some(([251, 250], 1)),
            _ => None,
        };
        if let Some((labels, recipients)) = retry_outcomes {
            let success = result["success"].as_bool().ok_or("missing retry status")?;
            let label = labels[usize::from(success)];
            let schema = Wire(REVIEW_REPLY | u32::from(success));
            let outcomes: BTreeSet<_> = journal
                .contracts
                .values()
                .filter(|row| {
                    row.label == label
                        && row.payload == schema
                        && (matches!(kind, 50..=52) || u64::from(row.source) == receiver)
                })
                .map(|row| (row.source, u64::from(row.target)))
                .collect();
            if outcomes.len() != recipients {
                return Err("wafer attempt has a different outcome receipt set".into());
            }
            let mut decisions = Vec::with_capacity(recipients);
            for &(source, target) in &outcomes {
                let decision = ReceiptTime::SentAfter(returned).check(
                    journal
                        .edge(u64::from(source), target, label)
                        .filter(|(_, frame)| frame.payload == schema),
                    &mut used,
                    result,
                )?;
                if decision.receipt["send_actor"] != reply.receipt["send_actor"] {
                    return Err("wafer result came from a different actor than its reply".into());
                }
                let before_reply = if recipients == 1 {
                    decision.received < reply.sent
                } else {
                    decision.sent < reply.sent
                };
                if !before_reply {
                    return Err("wafer reply preceded the retry decision".into());
                }
                decisions.push(&decision.receipt["frame_id"]);
            }
            effect["attempt_outcome_frames"] = json!(decisions);
            if matches!(kind, 50..=52) {
                let scopes: BTreeSet<_> = outcomes.iter().map(|&(scope, _)| scope).collect();
                let &scope = journal::one(scopes.iter())?;
                if success {
                    let (id, handoff) =
                        journal::one(journal.frames.iter().filter(|(_, frame)| {
                            frame.source == receiver
                                && frame.logical_label == scope
                                && frame.payload == Endpoint(scope)
                        }))?;
                    if handoff.sent <= reply.sent
                        || handoff.receipt["send_actor"] != reply.receipt["send_actor"]
                        || !used.insert(*id)
                    {
                        return Err(
                            "wafer measurement authority retired outside its success".into()
                        );
                    }
                    effect["closed_measurement_endpoint"] = json!(id);
                }
            }
        }
        report.push(effect);
        effects.push((kind, call, file, receiver));
    }

    for (&id, frame) in journal.application_data() {
        let receipt = match frame.payload {
            Wire(schema) if schema & !0xff == INSTRUMENT_REQUEST => true,
            Wire(schema) if schema & !1 == REVIEW_REPLY => true,
            payload => {
                payload == bytes
                    && replies.contains(&(frame.source, frame.target, frame.logical_label))
            }
        };
        if receipt && !used.contains(&id) {
            return Err(format!("unmatched 15H instrument receipt {id}").into());
        }
    }
    if !journal.simulator_complete {
        return Err("15H common simulator is incomplete".into());
    }

    let &(_, validation, control, metrology) = effects
        .iter()
        .rev()
        .find(|&&(kind, call, _, _)| kind == 21 && call.result.1["success"] == true)
        .ok_or("missing successful lot validation")?;
    let report_edges: BTreeSet<_> = journal
        .contracts
        .values()
        .filter(|row| row.payload == Wire(MEASUREMENT_REPORT))
        .map(|row| (u64::from(row.source), u64::from(row.target), row.label))
        .collect();
    let &(from, to, label) = journal::one(report_edges.iter())?;
    if (from, to) != (metrology, control) {
        return Err("measurement report does not reach the actual validation file".into());
    }
    let mut measured = BTreeSet::new();
    for &(kind, call, _, _) in effects
        .iter()
        .filter(|&&(kind, call, _, _)| matches!(kind, 50..=52) && call.result.1["success"] == true)
    {
        let delivered = ReceiptTime::SentAfter(call.result.0).check_remaining(
            journal
                .edge(from, to, label)
                .filter(|(_, f)| f.payload == Wire(MEASUREMENT_REPORT)),
            &mut used,
            call.result.1,
        )?;
        if let Some(receipt) = call.result.1["data"]["receipt"].as_u64()
            && delivered.received < validation.emitted
        {
            measured.insert((kind, receipt));
        }
    }
    let inputs = validation.result.1["data"]["inputs"]
        .as_array()
        .ok_or("missing lot validation inputs")?;
    if inputs.len() != 3
        || [50, 51, 52].into_iter().any(|kind| {
            !inputs
                .iter()
                .filter_map(Value::as_u64)
                .any(|receipt| measured.contains(&(kind, receipt)))
        })
    {
        return Err("lot validation did not use the three received measurement reports".into());
    }
    let &(_, overlay, wafer, scanner) = journal::one(
        effects
            .iter()
            .filter(|&&(kind, call, _, _)| kind == 7 && call.result.1["success"] == true),
    )?;
    let values = |kinds: &[u32]| {
        effects
            .iter()
            .filter(|&&(kind, call, _, _)| {
                kinds.contains(&kind) && call.result.1["success"] == true
            })
            .map(|&(_, call, _, _)| call.result.1)
            .collect::<Vec<_>>()
    };
    let disposition = json!({"validation":validation.result.1,"overlay":overlay.result.1,
        "calibration":values(&[163, 73, 166]),"material_checks":values(&[3, 4])});
    let (&published, publish) = journal::one(
        journal
            .edge(wafer, scanner, 197)
            .filter(|(_, f)| f.payload == Wire(<()>::SCHEMA_ID)),
    )?;
    publish.validate::<()>()?;
    let validation_edges: BTreeSet<_> = journal
        .contracts
        .values()
        .filter(|row| row.payload == Wire(VALIDATION))
        .map(|row| (u64::from(row.source), u64::from(row.target), row.label))
        .collect();
    if validation_edges.len() != 5 {
        return Err("wrong set of 15H validation deliveries".into());
    }
    for &(from, to, label) in &validation_edges {
        if from != metrology {
            return Err("lot validation sent from a different Endpoint".into());
        }
        ReceiptTime::SentAfter(validation.result.0).check_only(
            journal
                .edge(from, to, label)
                .filter(|(_, f)| f.payload == Wire(VALIDATION)),
            &mut used,
            validation.result.1,
        )?;
    }
    let mut deliveries = Vec::new();
    for kind in [66, 32, 68] {
        let files: BTreeSet<_> = effects
            .iter()
            .filter(|&&(k, call, _, _)| k == kind && call.result.1["success"] == true)
            .map(|&(_, _, file, _)| file)
            .collect();
        let &file = journal::one(files.iter())?;
        let label = u8::try_from(file)?;
        let delivered = ReceiptTime::SentAfter(publish.received).check_only(
            journal
                .edge(scanner, file, label)
                .filter(|(_, f)| f.payload == bytes),
            &mut used,
            &disposition,
        )?;
        deliveries.push(&delivered.receipt["frame_id"]);
    }
    for (&id, frame) in journal.application_data() {
        if matches!(frame.payload, Wire(VALIDATION | MEASUREMENT_REPORT)) && !used.contains(&id) {
            return Err(format!("unmatched 15H report or validation receipt {id}").into());
        }
    }
    Ok(json!({"effects":report,"lot_publication_frame":published,
        "lot_delivery_frames":deliveries,"lot_disposition":disposition}))
}
