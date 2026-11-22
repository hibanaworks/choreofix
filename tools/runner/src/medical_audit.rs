//! Bind actual patient inputs, received requests and results to effects.
//! Dynamic protocol order and affine custody are checked by EPF.
use crate::{
    evidence::Result,
    journal::{Call, Journal, ReceiptTime, ScoreMatches, one},
};
use EffectReceipt::{Reply, Request};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) enum EffectReceipt {
    Request(&'static str, &'static str, &'static str),
    Reply(&'static [&'static str], &'static str, &'static str),
}

impl EffectReceipt {
    /// Select the nearest unused occurrence before comparing its bytes. Alternative
    /// senders of the same file reply share one chronological sequence.
    pub(super) fn check(
        self,
        journal: &Journal,
        (call, request): (&Call, &Value),
        used: &mut BTreeSet<u64>,
    ) -> Result<()> {
        let (when, value, to, label, sources) = match &self {
            Request(from, to, label) => (
                ReceiptTime::ReceivedBefore(call.emitted),
                request,
                to,
                label,
                std::slice::from_ref(from),
            ),
            Reply(sources, to, label) => (
                ReceiptTime::SentAfter(call.ended.0),
                call.result.1,
                to,
                label,
                *sources,
            ),
        };
        let compiled = &journal.projection["compiled"];
        let role =
            |name: &str| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
        let sources = sources
            .iter()
            .map(|name| role(name))
            .collect::<Result<Vec<_>>>()?;
        let to = role(to)?;
        let label = crate::projection::named_id(&compiled["labels"], label)?;
        let frames = journal.frames.iter().filter(|(_, f)| {
            f.logical_label == label && f.target == to && sources.contains(&f.source)
        });
        when.check_remaining(frames, used, value)?;
        Ok(())
    }
}

pub(super) fn completed<'a>(
    calls: &[&'a Call],
    (actor, tool, patient, modality): (&str, &str, &str, Option<&str>),
    before: usize,
) -> Result<&'a Value> {
    Ok(one(calls.iter().copied().filter(|call| {
        call.agent == actor
            && call.tool == tool
            && call.arguments["patient_id"] == patient
            && modality.is_none_or(|m| {
                call.arguments["modality"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(m))
            })
            && call.result.0 < before
    }))?
    .result
    .1)
}
pub(super) fn panel(
    calls: &[&Call],
    (actor, patient): (&str, &str),
    before: usize,
) -> Result<Value> {
    let mut values = serde_json::Map::new();
    for call in calls.iter().copied().filter(|call| {
        call.agent == actor
            && call.tool == "order_tests"
            && call.arguments["patient_id"] == patient
            && call.result.0 < before
    }) {
        let result = call.result.1;
        for test in result["data"]["tests"]
            .as_array()
            .ok_or("actual test names")?
        {
            values.insert(
                test.as_str().ok_or("actual test name")?.into(),
                result.clone(),
            );
        }
    }
    Ok(Value::Object(values))
}
/// The three clinical exports name every business label. Start from the source
/// so an omitted name or a missing first occurrence cannot shrink the assignment.
pub(super) fn checked_message_names<'a>(
    journal: &Journal<'a>,
    expected: impl Fn(&str) -> usize,
) -> Result<BTreeMap<u8, &'a str>> {
    let mut counts: BTreeMap<_, _> = journal
        .application_labels()
        .into_iter()
        .map(|label| (label, 0usize))
        .collect();
    for (_, frame) in journal.application_frames() {
        *counts
            .get_mut(&frame.logical_label)
            .ok_or("unprojected clinical message")? += 1;
    }
    let labels = &journal.projection["compiled"]["labels"];
    let mut names = BTreeMap::new();
    for name in labels.as_object().ok_or("clinical message names")?.keys() {
        let number = crate::projection::named_id(labels, name)?;
        let actual = counts
            .remove(&number)
            .ok_or_else(|| format!("duplicate or unprojected clinical label {name}"))?;
        names.insert(number, name.as_str());
        let required = expected(name);
        if actual != required {
            return Err(format!("missing or excess {name}: {actual} != {required}").into());
        }
    }
    if !counts.is_empty() {
        return Err(format!("unnamed projected clinical labels: {:?}", counts.keys()).into());
    }
    Ok(names)
}

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let Journal {
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.len() < 6 || !simulator_complete {
        return Err("incomplete or unsafe consultation outcome".into());
    }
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
    let names = checked_message_names(journal, |name| match name {
        "GeneralTests" | "GeneralTestResults" | "GeneralPanelLoan" | "GeneralPanelReturn"
        | "GeneralFileRequest" | "GeneralAdmitted" | "FileGeneralResult" => general_calls,
        "CardiacTests" | "CardiacTestResults" | "CardiacPanelLoan" | "CardiacPanelReturn"
        | "CardiacFileRequest" | "CardiacAdmitted" | "FileCardiacResult" => cardiac_calls,
        "GeneralTestsPartial" => general_calls - 1,
        "CardiacTestsPartial" => cardiac_calls - 1,
        "CtLoan" => 2,
        _ => 1,
    })?;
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
                Reply(&["GENERAL_SERVICE"], "ASSESS_FILE", "FileAssessmentResult"),
                Reply(&["GENERAL_SERVICE"], "ER_DOCTOR", "AssessmentResult"),
            ],
            ("ER_DOCTOR", "order_tests") => &[
                Request("GENERAL_FILE", "GENERAL_SERVICE", "GeneralFileRequest"),
                Request("GENERAL_SERVICE", "ER_DOCTOR", "GeneralAdmitted"),
                Request("GENERAL_PANEL", "GENERAL_SERVICE", "GeneralTests"),
                Reply(&["GENERAL_SERVICE"], "GENERAL_PANEL", "GeneralTestResults"),
                Reply(
                    &["GENERAL_SERVICE", "RECORDS"],
                    "GENERAL_FILE",
                    "FileGeneralResult",
                ),
            ],
            ("CARDIOLOGIST", "order_tests") => &[
                Request("CARDIAC_FILE", "CARDIAC_SERVICE", "CardiacFileRequest"),
                Request("CARDIAC_SERVICE", "CARDIOLOGIST", "CardiacAdmitted"),
                Request("CARDIAC_PANEL", "CARDIAC_SERVICE", "CardiacTests"),
                Reply(&["CARDIAC_SERVICE"], "CARDIAC_PANEL", "CardiacTestResults"),
                Reply(
                    &["CARDIAC_SERVICE", "RECORDS"],
                    "CARDIAC_FILE",
                    "FileCardiacResult",
                ),
            ],
            ("ER_DOCTOR", "perform_imaging") => &[
                Request("IMAGING_FILE", "IMAGING_SERVICE", "ImagingIntent"),
                Request("IMAGING_SERVICE", "ER_DOCTOR", "ImagingAdmitted"),
                Request("CT_SCANNER", "IMAGING_SERVICE", "ImagingRequest"),
                Reply(&["IMAGING_SERVICE"], "CT_SCANNER", "ImagingResult"),
                Reply(&["IMAGING_SERVICE"], "IMAGING_FILE", "FileImagingResult"),
            ],
            ("CARDIOLOGIST", "diagnose") => &[
                Request("DIAGNOSIS_FILE", "CARDIAC_SERVICE", "DiagnosisRequest"),
                Reply(
                    &["CARDIAC_SERVICE"],
                    "DIAGNOSIS_FILE",
                    "FileDiagnosisResult",
                ),
                Reply(&["CARDIAC_SERVICE"], "CARDIOLOGIST", "DiagnosisResult"),
            ],
            ("PHARMACIST", "review_prescriptions") => &[
                Request("REVIEW_FILE", "PHARMACY_SERVICE", "ReviewRequest"),
                Reply(&["PHARMACY_SERVICE"], "REVIEW_FILE", "FileReviewResult"),
                Reply(&["PHARMACY_SERVICE"], "PHARMACIST", "ReviewResult"),
            ],
            _ => return Err("unassigned clinical effect".into()),
        };
        score_matches.take(call.emitted, arguments)?;
        for &side in messages {
            side.check(journal, (call, arguments), &mut used_frames)?;
        }
    }
    for (id, frame) in journal.application_frames() {
        if used_frames.contains(id) {
            continue;
        }
        let name = *names
            .get(&frame.logical_label)
            .ok_or("unnamed clinical message")?;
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
            frame
                .payload
                .endpoint_role()
                .ok_or("clinical resource transfer lacks an Endpoint")?;
            continue;
        }
        let expected = match name {
            "Referral" | "ReferralForOwner" | "FileReferral" => completed(
                &ordered,
                ("ER_DOCTOR", "assess_patient", "patient_1", None),
                frame.sent,
            )?
            .clone(),
            "GeneralFindings" | "FindingsForOwner" | "FileFindings" => json!({
                "assessment":completed(&ordered, ("ER_DOCTOR", "assess_patient", "patient_1", None), frame.sent)?,
                "tests":panel(&ordered, ("ER_DOCTOR", "patient_1"), frame.sent)?,
                "imaging":completed(&ordered, ("ER_DOCTOR", "perform_imaging", "patient_1", None), frame.sent)?,
                "cardiac_tests":panel(&ordered, ("CARDIOLOGIST", "patient_1"), frame.sent)?,
            }),
            "CardiacFindings" => completed(
                &ordered,
                ("CARDIOLOGIST", "diagnose", "patient_1", None),
                frame.sent,
            )?
            .clone(),
            "MedicationReview" => completed(
                &ordered,
                ("PHARMACIST", "review_prescriptions", "patient_1", None),
                frame.sent,
            )?
            .clone(),
            "GeneralTestsPartial" | "GeneralTestsComplete" => {
                panel(&ordered, ("ER_DOCTOR", "patient_1"), frame.sent)?
            }
            "CardiacTestsPartial" | "CardiacTestsComplete" | "CardiacPanelReport" => {
                panel(&ordered, ("CARDIOLOGIST", "patient_1"), frame.sent)?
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
                json!({"tests":panel(&ordered, (actor, "patient_1"), frame.sent)?,"attempt":last.result.1})
            }
            "Summary" | "CompletedConsultation" => json!({
                "clinical":{"findings":{
                    "assessment":completed(&ordered, ("ER_DOCTOR", "assess_patient", "patient_1", None), frame.sent)?,
                    "tests":panel(&ordered, ("ER_DOCTOR", "patient_1"), frame.sent)?,
                    "imaging":completed(&ordered, ("ER_DOCTOR", "perform_imaging", "patient_1", None), frame.sent)?,
                    "cardiac_tests":panel(&ordered, ("CARDIOLOGIST", "patient_1"), frame.sent)?,
                },"diagnosis":completed(&ordered, ("CARDIOLOGIST", "diagnose", "patient_1", None), frame.sent)?},
                "medication_review":completed(&ordered, ("PHARMACIST", "review_prescriptions", "patient_1", None), frame.sent)?,
            }),
            _ => return Err(format!("unused or extra {name} frame").into()),
        };
        if frame.value()? != expected {
            return Err(format!("{name} differs from actual completed patient data").into());
        }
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
