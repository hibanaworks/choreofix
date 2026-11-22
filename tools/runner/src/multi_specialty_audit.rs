//! Actual clinical admissions, resource requests and effects; EPF owns progress.
use crate::medical_audit::EffectReceipt::{self, Reply, Request};
use crate::medical_audit::{completed, panel};
use crate::{
    evidence::Result,
    journal::{Call, Journal, ScoreMatches},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn case(calls: &[&Call], before: usize) -> Result<Value> {
    Ok(
        json!({"assessment":completed(calls, ("ER_DOCTOR", "assess_patient", "patient_1", None), before)?,
        "general":panel(calls, ("ER_DOCTOR", "patient_1"), before)?,
        "CT":completed(calls, ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("CT")), before)?,
        "MRI":completed(calls, ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("MRI")), before)?,
        "cardiac":{"result":completed(calls, ("CARDIOLOGIST", "diagnose", "patient_1", None), before)?,"tests":panel(calls, ("CARDIOLOGIST", "patient_1"), before)?},
        "neurology":{"result":completed(calls, ("NEUROLOGIST", "diagnose", "patient_1", None), before)?,"tests":panel(calls, ("NEUROLOGIST", "patient_1"), before)?},
        "review":completed(calls, ("PHARMACIST", "review_prescriptions", "patient_1", None), before)?}),
    )
}
pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];

    let role = |name: &str| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
    let Journal {
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.len() < 12 || !simulator_complete {
        return Err("incomplete or unsafe multi-specialty outcome".into());
    }
    let ordered = journal.issued_calls();
    let panels = ["ER_DOCTOR", "CARDIOLOGIST", "NEUROLOGIST"].map(|actor| {
        ordered
            .iter()
            .filter(|c| c.agent == actor && c.tool == "order_tests")
            .count()
    });
    if panels.contains(&0) {
        return Err("missing actual panel".into());
    }
    let tests: usize = panels.iter().sum();
    let names = crate::medical_audit::checked_message_names(journal, |name| match name {
        "PanelLoan" | "PanelReturn" | "TestRequest" | "TestResult" => tests,
        "PanelCompleted" | "PanelComplete" => 3,
        "PanelPartial" => tests - 3,
        "ReferralForOwner" | "RoomLoan" => 2,
        "CtLoan" | "MriLoan" => 4,
        "GeneralFileRequest" | "GeneralAdmitted" | "FileGeneralResult" => panels[0],
        "CardiacFileRequest" | "CardiacAdmitted" | "FileCardiacResult" => panels[1],
        "NeuroFileRequest" | "NeuroAdmitted" | "FileNeuroResult" => panels[2],
        _ => 1,
    })?;
    let mut used = BTreeSet::new();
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
            return Err("effect lacks assigned-patient artifact".into());
        }
        let messages: &[EffectReceipt] = match (actor, tool) {
            ("ER_DOCTOR", "assess_patient") => &[
                Request("ER_FILE", "GENERAL_SERVICE", "AssessmentRequest"),
                Reply(&["GENERAL_SERVICE"], "ER_FILE", "FileAssessmentResult"),
                Reply(&["GENERAL_SERVICE"], "ER_DOCTOR", "AssessmentResult"),
            ],
            ("ER_DOCTOR", "order_tests") => &[
                Request("ER_FILE", "GENERAL_SERVICE", "GeneralFileRequest"),
                Request("GENERAL_SERVICE", "ER_DOCTOR", "GeneralAdmitted"),
                Request("GENERAL_PANEL", "GENERAL_SERVICE", "TestRequest"),
                Reply(&["GENERAL_SERVICE"], "GENERAL_PANEL", "TestResult"),
                Reply(
                    &["GENERAL_SERVICE", "CONFERENCE_SERVICE"],
                    "ER_FILE",
                    "FileGeneralResult",
                ),
            ],
            ("CARDIOLOGIST", "order_tests") => &[
                Request("CARDIO_FILE", "CARDIAC_SERVICE", "CardiacFileRequest"),
                Request("CARDIAC_SERVICE", "CARDIOLOGIST", "CardiacAdmitted"),
                Request("CARDIAC_PANEL", "CARDIAC_SERVICE", "TestRequest"),
                Reply(&["CARDIAC_SERVICE"], "CARDIAC_PANEL", "TestResult"),
                Reply(
                    &["CARDIAC_SERVICE", "CONFERENCE_SERVICE"],
                    "CARDIO_FILE",
                    "FileCardiacResult",
                ),
            ],
            ("NEUROLOGIST", "order_tests") => &[
                Request("NEURO_FILE", "NEURO_SERVICE", "NeuroFileRequest"),
                Request("NEURO_SERVICE", "NEUROLOGIST", "NeuroAdmitted"),
                Request("NEURO_PANEL", "NEURO_SERVICE", "TestRequest"),
                Reply(&["NEURO_SERVICE"], "NEURO_PANEL", "TestResult"),
                Reply(
                    &["NEURO_SERVICE", "CONFERENCE_SERVICE"],
                    "NEURO_FILE",
                    "FileNeuroResult",
                ),
            ],
            ("CARDIOLOGIST", "diagnose") => &[
                Request("CARDIO_FILE", "CARDIAC_SERVICE", "CardDiagnosisRequest"),
                Reply(
                    &["CARDIAC_SERVICE"],
                    "CARDIO_FILE",
                    "FileCardDiagnosisResult",
                ),
                Reply(&["CARDIAC_SERVICE"], "CARDIOLOGIST", "CardDiagnosisResult"),
            ],
            ("NEUROLOGIST", "diagnose") => &[
                Request("NEURO_FILE", "NEURO_SERVICE", "NeuroDiagnosisRequest"),
                Reply(&["NEURO_SERVICE"], "NEURO_FILE", "FileNeuroDiagnosisResult"),
                Reply(&["NEURO_SERVICE"], "NEUROLOGIST", "NeuroDiagnosisResult"),
            ],
            ("PHARMACIST", "review_prescriptions") => &[
                Request("PHARMACY_FILE", "PHARMACY_SERVICE", "ReviewRequest"),
                Reply(&["PHARMACY_SERVICE"], "PHARMACY_FILE", "FileReviewResult"),
                Reply(&["PHARMACY_SERVICE"], "PHARMACIST", "ReviewResult"),
            ],
            ("RADIOLOGIST", "perform_imaging" | "interpret_imaging") => match (
                arguments["modality"]
                    .as_str()
                    .map(str::to_ascii_uppercase)
                    .as_deref(),
                tool,
            ) {
                (Some("CT"), "perform_imaging") => &[
                    Request("RADIOLOGY_FILE", "CT_SERVICE", "CtPerformIntent"),
                    Request("CT_SERVICE", "RADIOLOGIST", "CtPerformAdmitted"),
                    Request("CT_SCANNER", "CT_SERVICE", "CtPerformRequest"),
                    Reply(&["CT_SERVICE"], "CT_SCANNER", "CtImageResult"),
                    Reply(&["CT_SERVICE"], "RADIOLOGY_FILE", "FileCtImageResult"),
                ],
                (Some("CT"), "interpret_imaging") => &[
                    Request("RADIOLOGY_FILE", "CT_SERVICE", "CtInterpretIntent"),
                    Request("CT_SERVICE", "RADIOLOGIST", "CtInterpretAdmitted"),
                    Request("CT_SCANNER", "CT_SERVICE", "CtInterpretRequest"),
                    Reply(&["CT_SERVICE"], "CT_SCANNER", "CtReportResult"),
                    Reply(&["CT_SERVICE"], "RADIOLOGY_FILE", "FileCtReportResult"),
                ],
                (Some("MRI"), "perform_imaging") => &[
                    Request("RADIOLOGY_FILE", "MRI_SERVICE", "MriPerformIntent"),
                    Request("MRI_SERVICE", "RADIOLOGIST", "MriPerformAdmitted"),
                    Request("MRI", "MRI_SERVICE", "MriPerformRequest"),
                    Reply(&["MRI_SERVICE"], "MRI", "MriImageResult"),
                    Reply(&["MRI_SERVICE"], "RADIOLOGY_FILE", "FileMriImageResult"),
                ],
                (Some("MRI"), "interpret_imaging") => &[
                    Request("RADIOLOGY_FILE", "MRI_SERVICE", "MriInterpretIntent"),
                    Request("MRI_SERVICE", "RADIOLOGIST", "MriInterpretAdmitted"),
                    Request("MRI", "MRI_SERVICE", "MriInterpretRequest"),
                    Reply(&["MRI_SERVICE"], "MRI", "MriReportResult"),
                    Reply(&["MRI_SERVICE"], "RADIOLOGY_FILE", "FileMriReportResult"),
                ],
                _ => return Err("unassigned imaging modality".into()),
            },
            ("ER_DOCTOR", "conduct_case_conference") => &[
                Request("ER_FILE", "CONFERENCE_SERVICE", "ConferenceIntent"),
                Request("CONFERENCE_SERVICE", "ER_DOCTOR", "ConferenceAdmitted"),
                Request("CONSULTATION_ROOM", "CONFERENCE_SERVICE", "RoomRequest"),
                Reply(&["CONFERENCE_SERVICE"], "CONSULTATION_ROOM", "RoomResult"),
                Reply(&["CONFERENCE_SERVICE"], "ER_FILE", "FileConferenceResult"),
            ],
            _ => return Err("unassigned multi-specialty effect".into()),
        };
        score_matches.take(call.emitted, arguments)?;
        for &side in messages {
            if matches!(side, Request(_, _, "RoomRequest")) {
                let room = json!({"arguments":arguments,"case":case(&ordered,call.emitted)?});
                side.check(journal, (call, &room), &mut used)?;
            } else {
                side.check(journal, (call, arguments), &mut used)?;
            }
        }
        if tool != "assess_patient"
            && tool != "review_prescriptions"
            && result["data"]["inputs"]["assessment"]
                != completed(
                    &ordered,
                    ("ER_DOCTOR", "assess_patient", "patient_1", None),
                    call.emitted,
                )?["data"]["artifact_id"]
        {
            return Err("effect refers to another assessment".into());
        }
        if tool == "interpret_imaging"
            && result["data"]["inputs"]["image"]
                != completed(
                    &ordered,
                    (
                        "RADIOLOGIST",
                        "perform_imaging",
                        "patient_1",
                        arguments["modality"].as_str(),
                    ),
                    call.emitted,
                )?["data"]["artifact_id"]
        {
            return Err("interpretation uses another actual image".into());
        }
        if tool == "diagnose" {
            let panel = panel(&ordered, (actor, "patient_1"), call.emitted)?;
            for (test, receipt) in panel.as_object().ok_or("diagnosis panel")? {
                if result["data"]["inputs"][format!("test:{test}")]
                    != receipt["data"]["artifact_id"]
                {
                    return Err("diagnosis uses another actual test".into());
                }
            }
            for modality in ["CT", "MRI"] {
                if result["data"]["inputs"][format!("imaging:{modality}")]
                    != completed(
                        &ordered,
                        (
                            "RADIOLOGIST",
                            "interpret_imaging",
                            "patient_1",
                            Some(modality),
                        ),
                        call.emitted,
                    )?["data"]["artifact_id"]
                {
                    return Err("diagnosis uses another actual report".into());
                }
            }
        }
        if tool == "conduct_case_conference" {
            for doctor in ["CARDIOLOGIST", "NEUROLOGIST"] {
                if result["data"]["inputs"][format!("diagnosis:{doctor}")]
                    != completed(
                        &ordered,
                        (doctor, "diagnose", "patient_1", None),
                        call.emitted,
                    )?["data"]["artifact_id"]
                {
                    return Err("conference uses another actual diagnosis".into());
                }
            }
        }
    }
    for (id, f) in journal.application_frames() {
        if used.contains(id) {
            continue;
        }
        let name = *names
            .get(&f.logical_label)
            .ok_or("unnamed clinical message")?;
        if matches!(
            name,
            "PanelLoan" | "PanelReturn" | "PanelCompleted" | "CtLoan" | "MriLoan" | "RoomLoan"
        ) {
            f.payload
                .endpoint_role()
                .ok_or("clinical resource transfer lacks an Endpoint")?;
            continue;
        }
        let expected = match name {
            "CardReferral" | "NeuroReferral" | "ReferralForOwner" | "CtOrder" | "MriOrder"
            | "CtOrderForOwner" | "MriOrderForOwner" | "FileCardReferral" | "FileNeuroReferral"
            | "FileCtOrder" | "FileMriOrder" => completed(
                &ordered,
                ("ER_DOCTOR", "assess_patient", "patient_1", None),
                f.sent,
            )?
            .clone(),
            "PanelPartial" | "PanelComplete" => {
                let owner = f.source;
                let actor = if owner == role("GENERAL_SERVICE")? {
                    "ER_DOCTOR"
                } else if owner == role("CARDIAC_SERVICE")? {
                    "CARDIOLOGIST"
                } else if owner == role("NEURO_SERVICE")? {
                    "NEUROLOGIST"
                } else {
                    return Err("unknown panel owner".into());
                };
                panel(&ordered, (actor, "patient_1"), f.sent)?
            }
            "GeneralForCard"
            | "GeneralForNeuro"
            | "GeneralForCardOwner"
            | "GeneralForNeuroOwner"
            | "GeneralForConference" => {
                json!({"assessment":completed(&ordered, ("ER_DOCTOR", "assess_patient", "patient_1", None), f.sent)?,"tests":panel(&ordered, ("ER_DOCTOR", "patient_1"), f.sent)?})
            }
            "CardPanelForNeuro" => panel(&ordered, ("CARDIOLOGIST", "patient_1"), f.sent)?,
            "NeuroPanelForCard" => panel(&ordered, ("NEUROLOGIST", "patient_1"), f.sent)?,
            "CtForCard" | "CtForNeuro" | "CtForCardOwner" | "CtForNeuroOwner" | "CtForER"
            | "CtForConference" => completed(
                &ordered,
                ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("CT")),
                f.sent,
            )?
            .clone(),
            "MriForCard" | "MriForNeuro" | "MriForCardOwner" | "MriForNeuroOwner" | "MriForER"
            | "MriForConference" => completed(
                &ordered,
                ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("MRI")),
                f.sent,
            )?
            .clone(),
            "CardDiagnosisForER" | "CardDiagnosisForConference" => {
                json!({"result":completed(&ordered, ("CARDIOLOGIST", "diagnose", "patient_1", None), f.sent)?,"tests":panel(&ordered, ("CARDIOLOGIST", "patient_1"), f.sent)?})
            }
            "NeuroDiagnosisForER" | "NeuroDiagnosisForConference" => {
                json!({"result":completed(&ordered, ("NEUROLOGIST", "diagnose", "patient_1", None), f.sent)?,"tests":panel(&ordered, ("NEUROLOGIST", "patient_1"), f.sent)?})
            }
            "ReviewForER" | "ReviewForConference" => completed(
                &ordered,
                ("PHARMACIST", "review_prescriptions", "patient_1", None),
                f.sent,
            )?
            .clone(),
            "GeneralCompletedData" | "CardiacCompletedData" | "NeuroCompletedData" => {
                let actor = match name {
                    "GeneralCompletedData" => "ER_DOCTOR",
                    "CardiacCompletedData" => "CARDIOLOGIST",
                    _ => "NEUROLOGIST",
                };
                let last = ordered
                    .iter()
                    .filter(|call| {
                        call.agent == actor && call.tool == "order_tests" && call.result.0 < f.sent
                    })
                    .max_by_key(|call| call.result.0)
                    .ok_or("completed record has no actual last test")?;
                json!({"tests":panel(&ordered, (actor, "patient_1"), f.sent)?,"attempt":last.result.1})
            }
            "Candidate" => case(&ordered, f.sent)?,
            "FileCardFindings" | "FileNeuroFindings" => {
                let (own, other) = if name == "FileCardFindings" {
                    ("CARDIOLOGIST", "NEUROLOGIST")
                } else {
                    ("NEUROLOGIST", "CARDIOLOGIST")
                };
                json!({"general":{"assessment":completed(&ordered, ("ER_DOCTOR", "assess_patient", "patient_1", None), f.sent)?,"tests":panel(&ordered, ("ER_DOCTOR", "patient_1"), f.sent)?},"own_tests":panel(&ordered, (own, "patient_1"), f.sent)?,"other_tests":panel(&ordered, (other, "patient_1"), f.sent)?,"CT":completed(&ordered, ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("CT")), f.sent)?,"MRI":completed(&ordered, ("RADIOLOGIST", "interpret_imaging", "patient_1", Some("MRI")), f.sent)?})
            }
            "FinalForER" | "FinalForCard" | "FinalForNeuro" | "FinalForRad" => {
                json!({"case":case(&ordered,f.sent)?,"conference":completed(&ordered, ("ER_DOCTOR", "conduct_case_conference", "patient_1", None), f.sent)?})
            }
            _ => return Err(format!("unused {name}").into()),
        };
        if f.value()? != expected {
            return Err(format!("{name} differs from actual patient data").into());
        }
    }
    let mut overlaps = 0;
    let mut cross_scanner_overlaps = 0;
    for (a, b) in journal.overlapping_calls() {
        overlaps += 1;
        if a.agent == "RADIOLOGIST"
            && b.agent == "RADIOLOGIST"
            && a.tool == b.tool
            && matches!(a.tool, "perform_imaging" | "interpret_imaging")
            && a.arguments["modality"] != b.arguments["modality"]
        {
            cross_scanner_overlaps += 1;
        }
    }
    Ok(
        json!({"dynamic_protocol":dynamic,"status":"passed","task":"5M","domain_calls":calls.len(),"violations":0,"simulator_complete":true,"common_causal_score":"passed","independent_effect_overlaps":overlaps,"cross_scanner_effect_overlaps":cross_scanner_overlaps,"scope":"one-use typed operation-file and resource receive commits, actual effects and readable findings; EPF owns dynamic order","effect_receives_bound_to_checked_occurrences":true,"absent_domain_effects_certified":false}),
    )
}
