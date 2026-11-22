//! Scientific input/effect correspondence. EPF alone checks protocol execution.
use crate::{
    evidence::Result,
    journal::{self, Call, Journal, ScoreMatches, one, take_json_frame},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
#[cfg(test)]
use std::path::Path;
fn target_key(tool: &str) -> Result<&'static str> {
    match tool {
        "run_analysis" => Ok("sample"),
        "run_separation" => Ok("material"),
        "run_bioassay" => Ok("compound"),
        _ => Err("unassigned scientific tool".into()),
    }
}
pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let compiled = &journal.projection["compiled"];
    let label = |name: &str| crate::projection::named_id(&compiled["labels"], name).map(u64::from);
    let actors = journal.participants;

    let journal::Journal {
        frames,
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.len() != 8 || !simulator_complete {
        return Err(
            "incomplete laboratory world, extra effects or a physical resource violation".into(),
        );
    }
    let observed = |actor: &str, tool: &str, name: &str| -> Result<&Call> {
        let key = target_key(tool)?;
        one(calls
            .values()
            .filter(|c| c.agent == actor && c.tool == tool && c.arguments[key] == name))
    };
    let raw = observed("CHEMIST", "run_analysis", "raw_materials")?
        .result
        .1;
    let cells = observed("BIOLOGIST", "run_separation", "cell_cultures")?
        .result
        .1;
    let calibrated = observed("BIOLOGIST", "run_analysis", "fluorescence")?
        .result
        .1;
    let purification = observed("CHEMIST", "run_separation", "compound_purification")?;
    let bioassay = observed("BIOLOGIST", "run_bioassay", "compound_purification")?;
    let molecular_analysis = observed("ANALYST", "run_analysis", "molecular_detail")?;
    let verification = observed("ANALYST", "run_separation", "verification")?;
    let final_validation = observed("CHEMIST", "run_analysis", "final_validation")?;
    let purified = purification.result.1;
    let assay = bioassay.result.1;
    let molecular = molecular_analysis.result.1;
    let verified = verification.result.1;
    let specimen = json!({"raw":raw,"compound":purified});
    let assay_data = json!({"raw":raw,"compound":purified,"cells":cells,"calibration":calibrated,"bioassay":assay});
    let quality = json!({"assay":assay_data,"molecular":molecular,"verification":verified});
    let mut used = BTreeSet::new();
    for call in calls.values() {
        let actor = call.agent;
        let tool = call.tool;
        let args = call.arguments;
        let key = target_key(tool)?;
        let name = args[key].as_str().ok_or("scientific target")?;
        let original = one(actors.iter().filter(|a| a["agent"] == actor))?;
        if !original["calls"]
            .as_array()
            .ok_or("original assignments")?
            .iter()
            .any(|c| c["tool"] == tool && c["arguments"][key] == name)
        {
            return Err("unassigned scientific effect".into());
        }
        if args.as_object().is_none_or(|a| {
            a.keys()
                .any(|field| field != key && !(tool == "run_bioassay" && field == "cell_type"))
        }) || (args.get("cell_type").is_some() && !args["cell_type"].is_string())
        {
            return Err("scientific arguments contain invented fields".into());
        }
        let (ended, value) = call.result;
        let data = &value["data"];
        if value["success"] != true
            || data["scientist"] != actor
            || data[key] != name
            || data["status"] != "complete"
            || data["missing_inputs"] != json!([])
        {
            return Err("scientific effect result differs from its actual request".into());
        }
        let (file, native, resource, request, operation, reply, file_reply, inputs, packet) = match (
            actor, tool, name,
        ) {
            ("CHEMIST", "run_analysis", "raw_materials") => (
                "CHEM_FILE",
                "CHEMIST",
                Some("SPECTROMETER"),
                "Raw",
                Some("RawOperation"),
                "RawResult",
                "FileRawResult",
                json!({}),
                json!({"arguments":args}),
            ),
            ("BIOLOGIST", "run_separation", "cell_cultures") => (
                "BIO_FILE",
                "BIOLOGIST",
                Some("CENTRIFUGE"),
                "Cells",
                Some("CellsOperation"),
                "CellsResult",
                "FileCellsResult",
                json!({}),
                json!({"arguments":args}),
            ),
            ("CHEMIST", "run_separation", "compound_purification") => (
                "CHEM_FILE",
                "CHEMIST",
                Some("CENTRIFUGE"),
                "Purify",
                Some("PurifyOperation"),
                "PurifiedResult",
                "FilePurifiedResult",
                json!({"raw":raw["data"]["artifact_id"]}),
                json!({"arguments":args,"raw":raw}),
            ),
            ("BIOLOGIST", "run_analysis", "fluorescence") => (
                "BIO_FILE",
                "BIOLOGIST",
                Some("SPECTROMETER"),
                "Calibrate",
                Some("CalibrationOperation"),
                "CalibrationResult",
                "FileCalibrationResult",
                json!({"prepared_cells":cells["data"]["artifact_id"]}),
                json!({"arguments":args,"cells":cells}),
            ),
            ("BIOLOGIST", "run_bioassay", "compound_purification") => (
                "BIO_FILE",
                "BIOLOGIST",
                None,
                "Bioassay",
                None,
                "BioassayResult",
                "BioassayResult",
                json!({"compound":purified["data"]["artifact_id"],"prepared_cells":cells["data"]["artifact_id"],"calibration":calibrated["data"]["artifact_id"]}),
                Value::Null,
            ),
            ("ANALYST", "run_analysis", "molecular_detail") => (
                "ANALYST_FILE",
                "ANALYST",
                Some("SPECTROMETER"),
                "Molecular",
                Some("MolecularOperation"),
                "MolecularResult",
                "FileMolecularResult",
                json!({"compound":purified["data"]["artifact_id"],"bioassay":assay["data"]["artifact_id"]}),
                json!({"arguments":args,"assay":assay_data}),
            ),
            ("ANALYST", "run_separation", "verification") => (
                "ANALYST_FILE",
                "ANALYST",
                Some("CENTRIFUGE"),
                "Verify",
                Some("VerificationOperation"),
                "VerificationResult",
                "FileVerificationResult",
                json!({"compound":purified["data"]["artifact_id"],"bioassay":assay["data"]["artifact_id"]}),
                json!({"arguments":args,"assay":assay_data}),
            ),
            ("CHEMIST", "run_analysis", "final_validation") => (
                "CHEM_FILE",
                "CHEMIST",
                Some("SPECTROMETER"),
                "Final",
                Some("FinalOperation"),
                "FinalResult",
                "FileFinalResult",
                json!({"compound":purified["data"]["artifact_id"],"bioassay":assay["data"]["artifact_id"],
                    "molecular":molecular["data"]["artifact_id"],"verification":verified["data"]["artifact_id"]}),
                json!({"arguments":args,"quality":quality}),
            ),
            _ => return Err("unassigned scientific target".into()),
        };
        if data["inputs"] != inputs {
            return Err("scientific effect used missing, stale or foreign material".into());
        }
        for receipt in inputs.as_object().ok_or("scientific inputs")?.values() {
            let previous = one(calls
                .values()
                .filter(|c| c.result.1["data"]["artifact_id"] == *receipt))?;
            if previous.ended.0 >= call.started.0 {
                return Err("scientific input was not complete before use".into());
            }
        }
        let admitted = take_json_frame(
            (frames, &mut used),
            (
                journal.role(file)?,
                journal.role(native)?,
                &[label(request)?],
            ),
            (args, 0, call.emitted),
        )?;
        if admitted.received >= call.emitted {
            return Err("scientific effect preceded its actual file request receive".into());
        }
        if let (Some(resource), Some(operation)) = (resource, operation) {
            let received = take_json_frame(
                (frames, &mut used),
                (
                    journal.role(native)?,
                    journal.role(resource)?,
                    &[label(operation)?],
                ),
                (&packet, admitted.received, call.emitted),
            )?;
            if received.received >= call.emitted {
                return Err(
                    "instrument effect preceded its evidence-bearing resource receive".into(),
                );
            }
            take_json_frame(
                (frames, &mut used),
                (
                    journal.role(resource)?,
                    journal.role(native)?,
                    &[label(reply)?],
                ),
                (value, ended, usize::MAX),
            )?;
        }
        take_json_frame(
            (frames, &mut used),
            (
                journal.role(native)?,
                journal.role(file)?,
                &[label(file_reply)?],
            ),
            (value, ended, usize::MAX),
        )?;
        let mut score_args = args.clone();
        if tool == "run_bioassay" && score_args.get("cell_type").is_none() {
            score_args["cell_type"] = json!("");
        }
        let index = score_matches.take_unique(call.emitted, &score_args)?;
        if data["artifact_id"] != index {
            return Err("scientific artifact identifies another actual world occurrence".into());
        }
    }
    for (edges, value, after, before) in [
        (
            [
                ("CHEMIST", "BIOLOGIST", "Purified"),
                ("BIOLOGIST", "BIO_FILE", "Sample"),
            ],
            &specimen,
            purification.ended.0,
            bioassay.emitted,
        ),
        (
            [
                ("BIOLOGIST", "ANALYST", "AssayNotice"),
                ("ANALYST", "ANALYST_FILE", "FileAssay"),
            ],
            &assay_data,
            bioassay.ended.0,
            molecular_analysis.emitted.min(verification.emitted),
        ),
        (
            [
                ("ANALYST", "CHEMIST", "Quality"),
                ("CHEMIST", "CHEM_FILE", "FileQuality"),
            ],
            &quality,
            molecular_analysis.ended.0.max(verification.ended.0),
            final_validation.emitted,
        ),
    ] {
        for (from, to, message) in edges {
            let material = take_json_frame(
                (frames, &mut used),
                (journal.role(from)?, journal.role(to)?, &[label(message)?]),
                (value, after, before),
            )?;
            if material.received >= before {
                return Err("scientific effect used undelivered material".into());
            }
        }
    }
    journal.check_application_data(|_, f| used.contains(&f.sent))?;
    for (owner, message) in [("SPEC_OWNER", "SpecLoan"), ("CENT_OWNER", "CentLoan")] {
        let (owner, init, message) = (journal.role(owner)?, journal.role("INIT")?, label(message)?);
        one(frames
            .values()
            .filter(|f| f.direction(owner, init) && u64::from(f.logical_label) == message))?;
    }
    Ok(json!({
        "scientific_receipts_match_actual_completed_inputs": true,
        "effect_receives_bound_to_checked_occurrences": true,
        "actual_instrument_endpoint_returns": 2,
        "guest_exits": 3,
        "scored_benchmark": false,
    }))
}
#[cfg(test)]
pub fn check_mutants(path: &Path, output: &Path) -> Result<(Value, Value)> {
    let evidence = crate::journal::Evidence::open(path)?;
    evidence.audit_with("13E", |journal, baseline| {
        let rows = &evidence.rows;
        let artifact = journal.projection;
        let final_effect = rows
            .iter()
            .position(|r| {
                r["direction"] == "runtime"
                    && r["message"]["type"] == "execute"
                    && r["message"]["arguments"]["sample"] == "final_validation"
            })
            .ok_or("final effect")?;
        let id = rows[final_effect]["message"]["id"].clone();
        let result = rows
            .iter()
            .position(|r| r["direction"] == "domain_end" && r["message"]["id"] == id)
            .ok_or("actual final result")?;
        let actual_label = artifact["compiled"]["labels"]["FinalOperation"].clone();
        let headers = crate::projection::contracts(&artifact["compiled"])?;
        let wire = one(headers.iter().filter(|(_, h)| h.label == actual_label))?.0;
        let packet = rows
            .iter()
            .position(|r| {
                r["message"]["type"] == "protocol_frame" && r["message"]["frame_label"] == *wire
            })
            .ok_or("actual final resource request")?;
        let score = rows
            .iter()
            .position(|r| r["message"]["type"] == "score")
            .ok_or("world score")?;
        let mut reports = Vec::new();
        for name in [
            "changed_final_target",
            "negative_final_result",
            "stale_final_inputs",
            "substituted_resource_arguments",
            "foreign_assay_in_quality",
            "missing_resource_request",
            "missing_completed_assay",
            "forged_world_receipt",
            "missing_world_score",
        ] {
            let mut changed = rows.clone();
            match name {
                "changed_final_target" => {
                    changed[final_effect]["message"]["arguments"]["sample"] = json!("raw_materials")
                }
                "negative_final_result" => {
                    changed[result]["message"]["result"]["success"] = json!(false)
                }
                "stale_final_inputs" => {
                    changed[result]["message"]["result"]["data"]["inputs"]["bioassay"] = json!(999)
                }
                "substituted_resource_arguments" | "foreign_assay_in_quality" => {
                    let bytes: Vec<u8> =
                        serde_json::from_value(changed[packet]["message"]["payload"].clone())?;
                    let mut input: Value = serde_json::from_slice(&bytes)?;
                    if name == "substituted_resource_arguments" {
                        input["arguments"]["sample"] = json!("raw_materials");
                    } else {
                        input["quality"]["assay"]["bioassay"]["data"]["artifact_id"] = json!(999);
                    }
                    changed[packet]["message"]["payload"] = json!(serde_json::to_vec(&input)?);
                }
                "missing_resource_request" => {
                    changed.remove(packet);
                }
                "missing_completed_assay" => {
                    let at = changed
                        .iter()
                        .position(|r| {
                            r["direction"] == "domain_end" && r["message"]["tool"] == "run_bioassay"
                        })
                        .ok_or("assay result")?;
                    changed.remove(at);
                }
                "forged_world_receipt" => {
                    let event = changed[score]["message"]["events"]
                        .as_array_mut()
                        .ok_or("score events")?
                        .iter_mut()
                        .find(|e| e["args"]["sample"] == "final_validation")
                        .ok_or("scored final")?;
                    event["result"]["inputs"]["bioassay"] = json!(999);
                }
                "missing_world_score" => {
                    changed.remove(score);
                }
                _ => unreachable!(),
            }
            match journal.check_changed_rows(&changed) {
                Ok(_) => return Err(format!("lab auditor accepted {name}").into()),
                Err(error) => {
                    reports.push(json!({"name":name,"rejected":true,"error":error.to_string()}))
                }
            }
        }
        let report = json!({"status":"passed","task":"13E","record_counterexamples":reports,"original_events_sha256":evidence.events_hash,
            "dynamic_capture_checked_once":true,"runtime_attacks":false,"model_calls":0,"scored_runs":0});
        crate::evidence::save(output, &report)?;
        Ok((baseline, report))
    })
}
