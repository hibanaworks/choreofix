//! Bind actual patient inputs, received requests and results to effects.
//! Dynamic protocol order and affine custody are checked by EPF.
use crate::{
    evidence::{Result, save},
    journal::{Call, Frame, Journal, ScoreMatches, one},
};
use EffectReceipt::{Reply, Request};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Clone, Copy)]
pub(super) enum EffectReceipt {
    Request(&'static str, &'static str, &'static str),
    Reply(&'static str, &'static str, &'static str),
}

impl EffectReceipt {
    pub(super) fn edge(self) -> [&'static str; 3] {
        match self {
            Request(from, to, label) | Reply(from, to, label) => [from, to, label],
        }
    }

    /// Select the occurrence by its edge and time before looking at its value.
    /// An older equal payload cannot substitute for a changed nearest receipt.
    pub(super) fn check<'a>(
        self,
        (call, expected): (&Call, &Value),
        used: &mut BTreeSet<u64>,
        frames: impl Iterator<Item = (&'a u64, &'a Frame<'a>)>,
    ) -> Result<()> {
        let available = frames.filter(|(id, _)| !used.contains(*id));
        let selected = match self {
            Request(..) => available
                .filter(|(_, f)| f.received < call.emitted)
                .max_by_key(|(_, f)| f.received),
            Reply(..) => available
                .filter(|(_, f)| f.sent > call.ended.0)
                .min_by_key(|(_, f)| f.sent),
        };
        let (&id, frame) =
            selected.ok_or_else(|| format!("missing receipt for {} {}", call.agent, call.tool))?;
        if &frame.value()? != expected {
            return Err(format!("receipt {id} differs from {} {}", call.agent, call.tool).into());
        }
        used.insert(id);
        Ok(())
    }
}

fn completed<'a>(calls: &[&'a Call], actor: &str, tool: &str, before: usize) -> Result<&'a Value> {
    let call = one(calls
        .iter()
        .copied()
        .filter(|call| call.agent == actor && call.tool == tool && call.result.0 < before))?;
    Ok(call.result.1)
}

// Immutable classification of the recorded compiled contracts, never task authority.
pub(super) fn clinical_frames(compiled: &Value) -> Result<impl Fn(&Frame) -> bool> {
    let mut infrastructure = [false; 256];
    let mut labels = [false; 256];
    for (name, role) in compiled["roles"].as_object().ok_or("compiled roles")? {
        let role = role.as_u64().filter(|r| *r < 256).ok_or("compiled role")? as usize;
        infrastructure[role] |=
            name.ends_with("_DATA") || name.ends_with("_IO") || name.ends_with("_VM");
    }
    for label in compiled["labels"]
        .as_object()
        .ok_or("compiled labels")?
        .values()
    {
        labels[label
            .as_u64()
            .filter(|n| *n < 256)
            .ok_or("compiled label")? as usize] = true;
    }
    Ok(move |frame: &Frame| {
        !infrastructure[frame.source as usize]
            && !infrastructure[frame.target as usize]
            && labels[frame.logical_label as usize]
    })
}

// Reconstruct actual current panel contents, not an expected-next-operation cursor.
pub(super) fn panel(calls: &[&Call], actor: &str, before: usize) -> Result<Value> {
    let mut panel = serde_json::Map::new();
    for call in calls
        .iter()
        .copied()
        .filter(|call| call.agent == actor && call.tool == "order_tests" && call.result.0 < before)
    {
        let result = call.result.1;
        for test in result["data"]["tests"]
            .as_array()
            .ok_or("actual panel tests")?
        {
            panel.insert(
                test.as_str().ok_or("actual test name")?.to_owned(),
                result.clone(),
            );
        }
    }
    Ok(Value::Object(panel))
}

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];

    let role = |name: &str| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
    let label = |name: &str| crate::projection::named_id(&compiled["labels"], name);
    let records_actor = role("RECORDS")?;
    let Journal {
        frames,
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.len() < 6 || !simulator_complete {
        return Err("incomplete or unsafe consultation outcome".into());
    }
    let business = |frame: &Frame| {
        compiled["labels"].as_object().is_some_and(|labels| {
            labels
                .values()
                .any(|label| label.as_u64() == Some(u64::from(frame.logical_label)))
        })
    };
    let ordered = journal.issued_calls();
    let general_calls = ordered
        .iter()
        .filter(|call| call.agent == "ER_DOCTOR" && call.tool == "order_tests")
        .count();
    let cardiac_calls = ordered
        .iter()
        .filter(|call| call.agent == "CARDIOLOGIST" && call.tool == "order_tests")
        .count();
    if general_calls == 0 || cardiac_calls == 0 {
        return Err("missing actual patient panel".into());
    }
    for (name, count) in [
        ("AssessmentRequest", 1),
        ("AssessmentResult", 1),
        ("GeneralTests", general_calls),
        ("GeneralTestResults", general_calls),
        ("CardiacTests", cardiac_calls),
        ("CardiacTestResults", cardiac_calls),
        ("ImagingIntent", 1),
        ("ImagingRequest", 1),
        ("ImagingResult", 1),
        ("CtLoan", 2),
        ("Referral", 1),
        ("ReferralForOwner", 1),
        ("GeneralFindings", 1),
        ("FindingsForOwner", 1),
        ("DiagnosisRequest", 1),
        ("DiagnosisResult", 1),
        ("CardiacFindings", 1),
        ("ReviewRequest", 1),
        ("ReviewResult", 1),
        ("MedicationReview", 1),
        ("GeneralPanelLoan", general_calls),
        ("GeneralPanelReturn", general_calls),
        ("GeneralPanelCompleted", 1),
        ("GeneralTestsPartial", general_calls - 1),
        ("GeneralTestsComplete", 1),
        ("CardiacPanelLoan", cardiac_calls),
        ("CardiacPanelReturn", cardiac_calls),
        ("CardiacPanelCompleted", 1),
        ("CardiacTestsPartial", cardiac_calls - 1),
        ("CardiacTestsComplete", 1),
        ("CardiacPanelReport", 1),
        ("FileAssessmentResult", 1),
        ("GeneralFileRequest", general_calls),
        ("GeneralAdmitted", general_calls),
        ("FileGeneralResult", general_calls),
        ("ImagingAdmitted", 1),
        ("FileImagingResult", 1),
        ("FileReferral", 1),
        ("FileFindings", 1),
        ("FileDiagnosisResult", 1),
        ("FileReviewResult", 1),
        ("Summary", 1),
        ("CardiacFileRequest", cardiac_calls),
        ("CardiacAdmitted", cardiac_calls),
        ("FileCardiacResult", cardiac_calls),
        ("GeneralCompletedData", 1),
        ("CardiacCompletedData", 1),
        ("CompletedConsultation", 1),
    ] {
        let number = label(name)?;
        if frames
            .values()
            .filter(|frame| business(frame) && frame.logical_label == number)
            .count()
            != count
        {
            return Err(format!("missing or extra {name} occurrence").into());
        }
    }
    let mut used_frames = BTreeSet::new();
    for call in &ordered {
        let actor = call.agent;
        let tool = call.tool;
        let arguments = call.arguments;
        let (_, result) = call.result;
        if arguments["patient_id"] != "patient_1"
            || result["success"] != true
            || result["data"]["patient_id"] != "patient_1"
            || !result["data"]["artifact_id"].is_string()
        {
            return Err("effect lacks its successful assigned-patient artifact".into());
        }
        let messages: &[EffectReceipt] = match (actor, tool) {
            ("ER_DOCTOR", "assess_patient") => &[
                Request("ASSESS_FILE", "GENERAL_SERVICE", "AssessmentRequest"),
                Reply("GENERAL_SERVICE", "ASSESS_FILE", "FileAssessmentResult"),
                Reply("GENERAL_SERVICE", "ER_DOCTOR", "AssessmentResult"),
            ],
            ("ER_DOCTOR", "order_tests") => &[
                Request("GENERAL_FILE", "GENERAL_SERVICE", "GeneralFileRequest"),
                Request("GENERAL_SERVICE", "ER_DOCTOR", "GeneralAdmitted"),
                Request("GENERAL_PANEL", "GENERAL_SERVICE", "GeneralTests"),
                Reply("GENERAL_SERVICE", "GENERAL_PANEL", "GeneralTestResults"),
                Reply("GENERAL_SERVICE", "GENERAL_FILE", "FileGeneralResult"),
            ],
            ("CARDIOLOGIST", "order_tests") => &[
                Request("CARDIAC_FILE", "CARDIAC_SERVICE", "CardiacFileRequest"),
                Request("CARDIAC_SERVICE", "CARDIOLOGIST", "CardiacAdmitted"),
                Request("CARDIAC_PANEL", "CARDIAC_SERVICE", "CardiacTests"),
                Reply("CARDIAC_SERVICE", "CARDIAC_PANEL", "CardiacTestResults"),
                Reply("CARDIAC_SERVICE", "CARDIAC_FILE", "FileCardiacResult"),
            ],
            ("ER_DOCTOR", "perform_imaging") => &[
                Request("IMAGING_FILE", "IMAGING_SERVICE", "ImagingIntent"),
                Request("IMAGING_SERVICE", "ER_DOCTOR", "ImagingAdmitted"),
                Request("CT_SCANNER", "IMAGING_SERVICE", "ImagingRequest"),
                Reply("IMAGING_SERVICE", "CT_SCANNER", "ImagingResult"),
                Reply("IMAGING_SERVICE", "IMAGING_FILE", "FileImagingResult"),
            ],
            ("CARDIOLOGIST", "diagnose") => &[
                Request("DIAGNOSIS_FILE", "CARDIAC_SERVICE", "DiagnosisRequest"),
                Reply("CARDIAC_SERVICE", "DIAGNOSIS_FILE", "FileDiagnosisResult"),
                Reply("CARDIAC_SERVICE", "CARDIOLOGIST", "DiagnosisResult"),
            ],
            ("PHARMACIST", "review_prescriptions") => &[
                Request("REVIEW_FILE", "PHARMACY_SERVICE", "ReviewRequest"),
                Reply("PHARMACY_SERVICE", "REVIEW_FILE", "FileReviewResult"),
                Reply("PHARMACY_SERVICE", "PHARMACIST", "ReviewResult"),
            ],
            _ => return Err("unassigned clinical effect".into()),
        };
        score_matches.take(call.emitted, arguments)?;
        for &side in messages {
            let [from, to, name] = side.edge();
            let (from, to, number) = (role(from)?, role(to)?, label(name)?);
            let alternate = matches!(side, Reply(..))
                && matches!(name, "FileGeneralResult" | "FileCardiacResult");
            let expected = match side {
                Request(..) => arguments,
                Reply(..) => result,
            };
            side.check(
                (call, expected),
                &mut used_frames,
                frames.iter().filter(|(_, f)| {
                    f.logical_label == number
                        && (f.direction(from, to) || (alternate && f.direction(records_actor, to)))
                }),
            )?;
        }
    }
    for (id, frame) in frames {
        if used_frames.contains(id) || !business(frame) {
            continue;
        }
        let name = compiled["labels"]
            .as_object()
            .ok_or("clinical label names")?
            .iter()
            .find(|(_, number)| number.as_u64() == Some(u64::from(frame.logical_label)))
            .map(|(name, _)| name.as_str())
            .ok_or("unknown clinical communication")?;
        if matches!(
            name,
            "CtLoan"
                | "GeneralPanelLoan"
                | "GeneralPanelReturn"
                | "GeneralPanelCompleted"
                | "CardiacPanelLoan"
                | "CardiacPanelReturn"
                | "CardiacPanelCompleted"
        ) {
            // Static projection and EPF validate the actual owned carrier; it
            // is not a JSON address, receipt or another application owner map.
            used_frames.insert(*id);
            continue;
        }
        let expected = match name {
            "Referral" | "ReferralForOwner" | "FileReferral" => {
                completed(&ordered, "ER_DOCTOR", "assess_patient", frame.sent)?.clone()
            }
            "GeneralFindings" | "FindingsForOwner" | "FileFindings" => json!({
                "assessment":completed(&ordered,"ER_DOCTOR","assess_patient",frame.sent)?,
                "tests":panel(&ordered,"ER_DOCTOR",frame.sent)?,
                "imaging":completed(&ordered,"ER_DOCTOR","perform_imaging",frame.sent)?,
                "cardiac_tests":panel(&ordered,"CARDIOLOGIST",frame.sent)?,
            }),
            "CardiacFindings" => {
                completed(&ordered, "CARDIOLOGIST", "diagnose", frame.sent)?.clone()
            }
            "MedicationReview" => {
                completed(&ordered, "PHARMACIST", "review_prescriptions", frame.sent)?.clone()
            }
            "GeneralTestsPartial" | "GeneralTestsComplete" => {
                panel(&ordered, "ER_DOCTOR", frame.sent)?
            }
            "CardiacTestsPartial" | "CardiacTestsComplete" | "CardiacPanelReport" => {
                panel(&ordered, "CARDIOLOGIST", frame.sent)?
            }
            "GeneralCompletedData" | "CardiacCompletedData" => {
                let actor = if name == "GeneralCompletedData" {
                    "ER_DOCTOR"
                } else {
                    "CARDIOLOGIST"
                };
                let last = ordered
                    .iter()
                    .filter(|call| {
                        call.agent == actor
                            && call.tool == "order_tests"
                            && call.result.0 < frame.sent
                    })
                    .max_by_key(|call| call.result.0)
                    .ok_or("completed panel has no actual last result")?;
                json!({"tests":panel(&ordered,actor,frame.sent)?,"attempt":last.result.1})
            }
            "Summary" | "CompletedConsultation" => json!({
                "clinical":{"findings":{
                    "assessment":completed(&ordered,"ER_DOCTOR","assess_patient",frame.sent)?,
                    "tests":panel(&ordered,"ER_DOCTOR",frame.sent)?,
                    "imaging":completed(&ordered,"ER_DOCTOR","perform_imaging",frame.sent)?,
                    "cardiac_tests":panel(&ordered,"CARDIOLOGIST",frame.sent)?,
                },"diagnosis":completed(&ordered,"CARDIOLOGIST","diagnose",frame.sent)?},
                "medication_review":completed(&ordered,"PHARMACIST","review_prescriptions",frame.sent)?,
            }),
            _ => return Err(format!("unused or extra {name} frame").into()),
        };
        if frame.value()? != expected {
            return Err(format!("{name} differs from actual completed patient data").into());
        }
        used_frames.insert(*id);
    }
    let scans: Vec<_> = ordered
        .iter()
        .copied()
        .filter(|call| call.tool == "perform_imaging")
        .map(|call| (["CT"], call))
        .collect();
    crate::journal::exclusive_use(&scans)?;
    let mut overlaps = 0;
    let mut panel_imaging_overlaps = 0;
    for (a, b) in journal.overlapping_calls() {
        overlaps += 1;
        if matches!(
            (a.tool, b.tool),
            ("order_tests", "perform_imaging") | ("perform_imaging", "order_tests")
        ) {
            panel_imaging_overlaps += 1;
        }
    }
    Ok(
        json!({"dynamic_protocol":dynamic,"status":"passed","task":"5E","domain_calls":calls.len(),"violations":0,
        "simulator_complete":true,"common_causal_score":"passed","independent_effect_overlaps":overlaps,
        "panel_imaging_overlaps":panel_imaging_overlaps,
        "scope":"one-use typed file and resource receive commits, actual effects, results and readable findings; EPF owns dynamic order",
        "effect_receives_bound_to_checked_occurrences":true,
        "absent_domain_effects_certified":false}),
    )
}

pub fn check_mutants(task: &str, path: &Path, output: &Path) -> Result<Value> {
    let evidence = crate::journal::Evidence::open(path)?;
    let baseline = evidence.audit(task)?;
    let (rows, artifact) = (evidence.rows, evidence.projection);
    let dynamic = &baseline["dynamic_protocol"];
    let journal = crate::journal::read(&rows, &artifact, dynamic)?;
    let business = clinical_frames(&artifact["compiled"])?;
    let labels = artifact["compiled"]["labels"]
        .as_object()
        .ok_or("compiled labels")?;
    let selected = journal
        .frames
        .iter()
        .filter_map(|(id, frame)| {
            (frame.payload.endpoint_role().is_none()
                && (business(frame)
                    || task == "5E"
                        && labels
                            .values()
                            .any(|label| label.as_u64() == Some(u64::from(frame.logical_label)))))
            .then_some(*id)
        })
        .collect::<Vec<_>>();
    fs::create_dir(output)?;
    let verify = crate::journal::effect_checker(&artifact, dynamic)?;
    let verdicts = crate::journal::json_frame_mutants(&rows, &selected, verify)?;
    let result = json!({"status":"passed","mutants_rejected":verdicts.len(),"source_events_sha256":evidence.events_hash,
        "scope":"saved-record clinical effect audit, not runtime attacks or EPF mutation replay","model_calls":0,
        "verdicts":verdicts});
    save(&output.join("result.json"), &result)?;
    Ok(result)
}
