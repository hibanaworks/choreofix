//! Actual typed file/resource receives and clinical effects. EPF owns dynamic order.
use crate::medical_audit::EffectReceipt::{self, Reply, Request};
use crate::medical_audit::clinical_frames;
use crate::{
    evidence::Result,
    journal::{Call, Journal, ScoreMatches, one},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn completed<'a>(
    calls: &[&'a Call],
    key: (&str, &str, &str, Option<&str>),
    before: usize,
) -> Result<&'a Value> {
    Ok(one(calls.iter().copied().filter(|call| {
        call.agent == key.0
            && call.tool == key.1
            && call.arguments["patient_id"] == key.2
            && key.3.is_none_or(|m| {
                call.arguments["modality"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(m))
            })
            && call.result.0 < before
    }))?
    .result
    .1)
}
fn panel(calls: &[&Call], key: (&str, &str), before: usize) -> Result<Value> {
    let mut values = serde_json::Map::new();
    for call in calls.iter().copied().filter(|call| {
        call.agent == key.0
            && call.tool == "order_tests"
            && call.arguments["patient_id"] == key.1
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
fn findings(calls: &[&Call], patient: &str, before: usize) -> Result<Value> {
    let doctor = if patient == "patient_a" {
        "ER_DOCTOR_A"
    } else if patient == "patient_b" {
        "ER_DOCTOR_B"
    } else {
        return Err("unknown actual patient".into());
    };
    let mut value = json!({"assessment":completed(calls,(doctor,"assess_patient",patient,None),before)?,
        "tests":panel(calls,(doctor,patient),before)?,
        "ct":completed(calls,("RADIOLOGIST","interpret_imaging",patient,Some("CT")),before)?});
    if patient == "patient_b" {
        value["mri"] = completed(
            calls,
            ("RADIOLOGIST", "interpret_imaging", patient, Some("MRI")),
            before,
        )?
        .clone();
    }
    Ok(value)
}
pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];

    let role = |name: &str| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
    let label = |name: &str| crate::projection::named_id(&compiled["labels"], name);
    let Journal {
        frames,
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.len() < 16 || !simulator_complete {
        return Err("incomplete or unsafe critical-care outcome".into());
    }
    let business = clinical_frames(compiled)?;
    let ordered = journal.issued_calls();
    let tests = ordered.iter().filter(|c| c.tool == "order_tests").count();
    let tests_a = ordered
        .iter()
        .filter(|c| c.agent == "ER_DOCTOR_A" && c.tool == "order_tests")
        .count();
    let tests_b = tests - tests_a;
    if tests_a == 0 || tests_b == 0 {
        return Err("missing actual patient panel".into());
    }
    for (name, number) in compiled["labels"].as_object().ok_or("compiled labels")? {
        let number = number
            .as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .ok_or("logical label")?;
        let count = match name.as_str() {
            "PanelLoan" | "PanelReturn" | "TestRequest" | "TestResult" => tests,
            "PanelCompleted" | "PanelComplete" | "ResourceLoan" | "ResourceReturn" => 2,
            "PanelPartial" => tests - 2,
            "CtLoan" => 8,
            "MriLoan" => 4,
            "AnesthesiaLoan" | "SurgeryLoan" => 2,
            "PanelFileRequestA" | "PanelAdmittedA" | "FilePanelResultA" => tests_a,
            "PanelFileRequestB" | "PanelAdmittedB" | "FilePanelResultB" => tests_b,
            _ => 1,
        };
        let actual = frames
            .values()
            .filter(|f| business(f) && f.logical_label == number)
            .count();
        if actual != count {
            return Err(format!("missing or excess {name}: {actual} != {count}").into());
        }
    }
    let mut used = BTreeSet::new();
    for call in &ordered {
        let actor = call.agent;
        let tool = call.tool;
        let arguments = call.arguments;
        let patient = arguments["patient_id"].as_str().ok_or("effect patient")?;
        let (_, result) = call.result;
        let (ended, _) = call.ended;
        if result["success"] != true
            || result["data"]["patient_id"] != patient
            || !result["data"]["artifact_id"].is_string()
        {
            return Err("effect lacks actual patient artifact".into());
        }
        let modality = arguments["modality"].as_str().map(str::to_ascii_uppercase);
        let relations: &[EffectReceipt] = match (actor, tool, patient, modality.as_deref()) {
            ("ER_DOCTOR_A", "assess_patient", "patient_a", _) => &[
                Request("ER_A_FILE", "PATIENT_A_SERVICE", "AssessmentRequestA"),
                Reply("PATIENT_A_SERVICE", "ER_DOCTOR_A", "AssessmentResultA"),
                Reply("PATIENT_A_SERVICE", "ER_A_FILE", "FileAssessmentA"),
            ],
            ("ER_DOCTOR_A", "order_tests", "patient_a", _) => &[
                Request("ER_A_FILE", "PATIENT_A_SERVICE", "PanelFileRequestA"),
                Request("PATIENT_A_SERVICE", "ER_DOCTOR_A", "PanelAdmittedA"),
                Request("PANEL_A", "PATIENT_A_SERVICE", "TestRequest"),
                Reply("PATIENT_A_SERVICE", "PANEL_A", "TestResult"),
            ],
            ("ER_DOCTOR_A", "diagnose", "patient_a", _) => &[
                Request("ER_A_FILE", "PATIENT_A_SERVICE", "DiagnosisRequestA"),
                Reply("PATIENT_A_SERVICE", "ER_DOCTOR_A", "DiagnosisResultA"),
                Reply("PATIENT_A_SERVICE", "ER_A_FILE", "FileDiagnosisResultA"),
            ],
            ("ER_DOCTOR_B", "assess_patient", "patient_b", _) => &[
                Request("ER_B_FILE", "PATIENT_B_SERVICE", "AssessmentRequestB"),
                Reply("PATIENT_B_SERVICE", "ER_DOCTOR_B", "AssessmentResultB"),
                Reply("PATIENT_B_SERVICE", "ER_B_FILE", "FileAssessmentB"),
            ],
            ("ER_DOCTOR_B", "order_tests", "patient_b", _) => &[
                Request("ER_B_FILE", "PATIENT_B_SERVICE", "PanelFileRequestB"),
                Request("PATIENT_B_SERVICE", "ER_DOCTOR_B", "PanelAdmittedB"),
                Request("PANEL_B", "PATIENT_B_SERVICE", "TestRequest"),
                Reply("PATIENT_B_SERVICE", "PANEL_B", "TestResult"),
            ],
            ("ER_DOCTOR_B", "diagnose", "patient_b", _) => &[
                Request("ER_B_FILE", "PATIENT_B_SERVICE", "DiagnosisRequestB"),
                Reply("PATIENT_B_SERVICE", "ER_DOCTOR_B", "DiagnosisResultB"),
                Reply("PATIENT_B_SERVICE", "ER_B_FILE", "FileDiagnosisResultB"),
            ],
            ("RADIOLOGIST", "perform_imaging", "patient_a", Some("CT")) => &[
                Request("RADIOLOGY_FILE", "CT_SERVICE", "CtPerformIntentA"),
                Request("CT_SERVICE", "RADIOLOGIST", "CtPerformAdmittedA"),
                Request("CT_SCANNER", "CT_SERVICE", "CtPerformRequestA"),
                Reply("CT_SERVICE", "CT_SCANNER", "CtImageA"),
                Reply("CT_SERVICE", "RADIOLOGY_FILE", "FileCtImageA"),
            ],
            ("RADIOLOGIST", "interpret_imaging", "patient_a", Some("CT")) => &[
                Request("RADIOLOGY_FILE", "CT_SERVICE", "CtInterpretIntentA"),
                Request("CT_SERVICE", "RADIOLOGIST", "CtInterpretAdmittedA"),
                Request("CT_SCANNER", "CT_SERVICE", "CtInterpretRequestA"),
                Reply("CT_SERVICE", "CT_SCANNER", "CtReportA"),
                Reply("CT_SERVICE", "RADIOLOGY_FILE", "FileCtReportA"),
            ],
            ("RADIOLOGIST", "perform_imaging", "patient_b", Some("CT")) => &[
                Request("RADIOLOGY_FILE", "CT_SERVICE", "CtPerformIntentB"),
                Request("CT_SERVICE", "RADIOLOGIST", "CtPerformAdmittedB"),
                Request("CT_SCANNER", "CT_SERVICE", "CtPerformRequestB"),
                Reply("CT_SERVICE", "CT_SCANNER", "CtImageB"),
                Reply("CT_SERVICE", "RADIOLOGY_FILE", "FileCtImageB"),
            ],
            ("RADIOLOGIST", "interpret_imaging", "patient_b", Some("CT")) => &[
                Request("RADIOLOGY_FILE", "CT_SERVICE", "CtInterpretIntentB"),
                Request("CT_SERVICE", "RADIOLOGIST", "CtInterpretAdmittedB"),
                Request("CT_SCANNER", "CT_SERVICE", "CtInterpretRequestB"),
                Reply("CT_SERVICE", "CT_SCANNER", "CtReportB"),
                Reply("CT_SERVICE", "RADIOLOGY_FILE", "FileCtReportB"),
            ],
            ("RADIOLOGIST", "perform_imaging", "patient_b", Some("MRI")) => &[
                Request("RADIOLOGY_FILE", "MRI_SERVICE", "MriPerformIntent"),
                Request("MRI_SERVICE", "RADIOLOGIST", "MriPerformAdmitted"),
                Request("MRI", "MRI_SERVICE", "MriPerformRequest"),
                Reply("MRI_SERVICE", "MRI", "MriImage"),
                Reply("MRI_SERVICE", "RADIOLOGY_FILE", "FileMriImage"),
            ],
            ("RADIOLOGIST", "interpret_imaging", "patient_b", Some("MRI")) => &[
                Request("RADIOLOGY_FILE", "MRI_SERVICE", "MriInterpretIntent"),
                Request("MRI_SERVICE", "RADIOLOGIST", "MriInterpretAdmitted"),
                Request("MRI", "MRI_SERVICE", "MriInterpretRequest"),
                Reply("MRI_SERVICE", "MRI", "MriReport"),
                Reply("MRI_SERVICE", "RADIOLOGY_FILE", "FileMriReport"),
            ],
            ("ANESTHESIOLOGIST", "prepare_anesthesia", "patient_a", _) => &[
                Request("ANESTHESIA_FILE", "ANESTHESIA_SERVICE", "AnesthesiaIntent"),
                Request(
                    "ANESTHESIA_SERVICE",
                    "ANESTHESIOLOGIST",
                    "AnesthesiaAdmitted",
                ),
                Request("OPERATING_ROOM", "ANESTHESIA_SERVICE", "AnesthesiaRequest"),
                Reply("ANESTHESIA_SERVICE", "OPERATING_ROOM", "AnesthesiaResult"),
                Reply(
                    "ANESTHESIA_SERVICE",
                    "ANESTHESIA_FILE",
                    "FileAnesthesiaResult",
                ),
            ],
            ("SURGEON", "perform_surgery", "patient_a", _) => &[
                Request("SURGERY_FILE", "SURGERY_SERVICE", "SurgeryIntent"),
                Request("SURGERY_SERVICE", "SURGEON", "SurgeryAdmitted"),
                Request("OPERATING_ROOM", "SURGERY_SERVICE", "SurgeryRequest"),
                Reply("SURGERY_SERVICE", "OPERATING_ROOM", "SurgeryResult"),
                Reply("SURGERY_SERVICE", "SURGERY_FILE", "FileSurgeryResult"),
            ],
            ("ICU_COORDINATOR", "manage_icu", "patient_b", _) => &[
                Request("ICU_FILE", "ICU_SERVICE", "IcuIntent"),
                Request("ICU_SERVICE", "ICU_COORDINATOR", "IcuAdmitted"),
                Request("ICU_BEDS", "ICU_SERVICE", "BedRequest"),
                Request("VENTILATOR", "ICU_SERVICE", "VentilatorRequest"),
                Reply("ICU_SERVICE", "ICU_BEDS", "BedResult"),
                Reply("ICU_SERVICE", "VENTILATOR", "VentilatorResult"),
                Reply("ICU_SERVICE", "ICU_FILE", "FileIcuResult"),
            ],
            ("PHARMACIST", "review_prescriptions", "patient_A_and_B", _) => &[
                Request("PHARMACY_FILE", "PHARMACY_SERVICE", "ReviewRequest"),
                Reply("PHARMACY_SERVICE", "PHARMACIST", "ReviewResult"),
                Reply("PHARMACY_SERVICE", "PHARMACY_FILE", "FileReviewResult"),
            ],
            _ => return Err("unassigned clinical effect".into()),
        };
        score_matches.take(call.emitted, arguments)?;
        for &side in relations {
            let [from, to, name] = side.edge();
            let (from, to, number) = (role(from)?, role(to)?, label(name)?);
            let expected = match side {
                Request(..) => arguments,
                Reply(..) => result,
            };
            side.check(
                (call, expected),
                &mut used,
                frames
                    .iter()
                    .filter(|(_, f)| f.logical_label == number && f.direction(from, to)),
            )?;
        }
        if tool == "order_tests" {
            let (svc, er, file, name) = match actor {
                "ER_DOCTOR_A" => (
                    "PATIENT_A_SERVICE",
                    "ER_DOCTOR_A",
                    "ER_A_FILE",
                    "FilePanelResultA",
                ),
                "ER_DOCTOR_B" => (
                    "PATIENT_B_SERVICE",
                    "ER_DOCTOR_B",
                    "ER_B_FILE",
                    "FilePanelResultB",
                ),
                _ => return Err("unassigned panel reply".into()),
            };
            let (a, b, c, n) = (role(svc)?, role(er)?, role(file)?, label(name)?);
            let (id, frame) = frames
                .iter()
                .filter(|(id, f)| {
                    !used.contains(*id)
                        && f.logical_label == n
                        && (f.direction(a, c) || f.direction(b, c))
                        && f.sent > ended
                })
                .min_by_key(|(_, f)| f.sent)
                .ok_or("missing actual panel file reply")?;
            if frame.value()? != *result {
                return Err("altered actual panel file reply".into());
            }
            used.insert(*id);
        }
        if !["assess_patient", "review_prescriptions"].contains(&tool) {
            let doctor = if patient == "patient_a" {
                "ER_DOCTOR_A"
            } else {
                "ER_DOCTOR_B"
            };
            if result["data"]["inputs"]["assessment"]
                != completed(
                    &ordered,
                    (doctor, "assess_patient", patient, None),
                    call.emitted,
                )?["data"]["artifact_id"]
            {
                return Err("effect uses another patient assessment".into());
            }
        }
        if tool == "interpret_imaging"
            && result["data"]["inputs"]["image"]
                != completed(
                    &ordered,
                    (
                        "RADIOLOGIST",
                        "perform_imaging",
                        patient,
                        modality.as_deref(),
                    ),
                    call.emitted,
                )?["data"]["artifact_id"]
        {
            return Err("interpretation uses another actual image".into());
        }
        if tool == "diagnose" {
            let actual = findings(&ordered, patient, call.emitted)?;
            let expected: &[&str] = if patient == "patient_a" {
                &["trauma_panel", "blood_type", "coag"]
            } else {
                &["stroke_panel", "ct_angio"]
            };
            let panel = actual["tests"].as_object().ok_or("actual complete panel")?;
            if !expected.iter().all(|test| panel.contains_key(*test)) {
                return Err("diagnosis has an incomplete actual panel".into());
            }
            for test in expected {
                if result["data"]["inputs"][format!("test:{test}")]
                    != panel[*test]["data"]["artifact_id"]
                {
                    return Err("diagnosis uses another actual test".into());
                }
            }
            for (modality, field) in [("CT", "ct"), ("MRI", "mri")] {
                if field == "mri" && patient == "patient_a" {
                    continue;
                }
                if result["data"]["inputs"][format!("imaging:{modality}")]
                    != actual[field]["data"]["artifact_id"]
                {
                    return Err("diagnosis uses another actual report".into());
                }
            }
        }
        if ["prepare_anesthesia", "perform_surgery", "manage_icu"].contains(&tool) {
            let doctor = if patient == "patient_a" {
                "ER_DOCTOR_A"
            } else {
                "ER_DOCTOR_B"
            };
            if result["data"]["inputs"][format!("diagnosis:{doctor}")]
                != completed(&ordered, (doctor, "diagnose", patient, None), call.emitted)?["data"]["artifact_id"]
            {
                return Err("care uses another actual diagnosis".into());
            }
        }
        if tool == "perform_surgery"
            && result["data"]["inputs"]["anesthesia"]
                != completed(
                    &ordered,
                    ("ANESTHESIOLOGIST", "prepare_anesthesia", "patient_a", None),
                    call.emitted,
                )?["data"]["artifact_id"]
        {
            return Err("surgery uses another preparation".into());
        }
    }

    for (id, frame) in frames {
        if used.contains(id) || !business(frame) {
            continue;
        }
        let name = compiled["labels"]
            .as_object()
            .ok_or("message names")?
            .iter()
            .find(|(_, n)| n.as_u64() == Some(frame.logical_label as u64))
            .map(|(n, _)| n.as_str())
            .ok_or("unknown business label")?;
        if matches!(
            name,
            "PanelLoan"
                | "PanelReturn"
                | "PanelCompleted"
                | "CtLoan"
                | "MriLoan"
                | "AnesthesiaLoan"
                | "PreparedRoom"
                | "SurgeryLoan"
                | "ResourceLoan"
                | "ResourceReturn"
        ) {
            used.insert(*id);
            continue;
        }
        let expected = match name {
            "CtAssessmentQueryA" | "CtAssessmentQueryB" | "MriAssessmentQuery" => {
                let patient = if name == "CtAssessmentQueryA" {
                    "patient_a"
                } else {
                    "patient_b"
                };
                let modality = if name == "MriAssessmentQuery" {
                    "MRI"
                } else {
                    "CT"
                };
                one(ordered.iter().copied().filter(|c| {
                    c.agent == "RADIOLOGIST"
                        && c.tool == "perform_imaging"
                        && c.arguments["patient_id"] == patient
                        && c.arguments["modality"]
                            .as_str()
                            .is_some_and(|m| m.eq_ignore_ascii_case(modality))
                }))?
                .arguments
                .clone()
            }
            "CtAssessmentA" => completed(
                &ordered,
                ("ER_DOCTOR_A", "assess_patient", "patient_a", None),
                frame.sent,
            )?
            .clone(),
            "CtAssessmentB" | "MriAssessment" => completed(
                &ordered,
                ("ER_DOCTOR_B", "assess_patient", "patient_b", None),
                frame.sent,
            )?
            .clone(),
            "CtFindingsA" => completed(
                &ordered,
                ("RADIOLOGIST", "interpret_imaging", "patient_a", Some("CT")),
                frame.sent,
            )?
            .clone(),
            "CtFindingsB" => completed(
                &ordered,
                ("RADIOLOGIST", "interpret_imaging", "patient_b", Some("CT")),
                frame.sent,
            )?
            .clone(),
            "MriFindingsB" => completed(
                &ordered,
                ("RADIOLOGIST", "interpret_imaging", "patient_b", Some("MRI")),
                frame.sent,
            )?
            .clone(),
            "FindingsA" | "FileFindingsA" => findings(&ordered, "patient_a", frame.sent)?,
            "FindingsB" | "FileFindingsB" => findings(&ordered, "patient_b", frame.sent)?,
            "DiagnosisForAnesthesia"
            | "DiagnosisForSurgery"
            | "FileDiagnosisAnesthesia"
            | "FileDiagnosisSurgery" => {
                json!({"result":completed(&ordered,("ER_DOCTOR_A","diagnose","patient_a",None),frame.sent)?,"findings":findings(&ordered,"patient_a",frame.sent)?})
            }
            "DiagnosisForIcu" | "FileDiagnosisIcu" => {
                json!({"result":completed(&ordered,("ER_DOCTOR_B","diagnose","patient_b",None),frame.sent)?,"findings":findings(&ordered,"patient_b",frame.sent)?})
            }
            "PanelPartial" | "PanelComplete" => {
                let (doctor, patient) = if frame.source == role("PATIENT_A_SERVICE")? {
                    ("ER_DOCTOR_A", "patient_a")
                } else if frame.source == role("PATIENT_B_SERVICE")? {
                    ("ER_DOCTOR_B", "patient_b")
                } else {
                    return Err("foreign panel data sender".into());
                };
                panel(&ordered, (doctor, patient), frame.sent)?
            }
            "PreparationForSurgery" => completed(
                &ordered,
                ("ANESTHESIOLOGIST", "prepare_anesthesia", "patient_a", None),
                frame.sent,
            )?
            .clone(),
            "SurgeryForER" => completed(
                &ordered,
                ("SURGEON", "perform_surgery", "patient_a", None),
                frame.sent,
            )?
            .clone(),
            "IcuForER" => completed(
                &ordered,
                ("ICU_COORDINATOR", "manage_icu", "patient_b", None),
                frame.sent,
            )?
            .clone(),
            "ReviewForA" | "ReviewForB" => completed(
                &ordered,
                (
                    "PHARMACIST",
                    "review_prescriptions",
                    "patient_A_and_B",
                    None,
                ),
                frame.sent,
            )?
            .clone(),
            "SummaryA" | "SummaryB" => {
                let (doctor, patient, care_actor, tool) = if name == "SummaryA" {
                    ("ER_DOCTOR_A", "patient_a", "SURGEON", "perform_surgery")
                } else {
                    ("ER_DOCTOR_B", "patient_b", "ICU_COORDINATOR", "manage_icu")
                };
                let data = findings(&ordered, patient, frame.sent)?;
                json!({"success":true,"assessment":data["assessment"],"tests":data["tests"],"findings":data,"diagnosis":completed(&ordered,(doctor,"diagnose",patient,None),frame.sent)?,"care":completed(&ordered,(care_actor,tool,patient,None),frame.sent)?,"prescription_review":completed(&ordered,("PHARMACIST","review_prescriptions","patient_A_and_B",None),frame.sent)?})
            }
            _ => return Err(format!("unused actual business {name}").into()),
        };
        if frame.value()? != expected {
            return Err(format!("{name} differs from actual patient data").into());
        }
        used.insert(*id);
    }
    let mut overlaps = 0;
    let mut scanners = 0;
    for (a, b) in journal.overlapping_calls() {
        overlaps += 1;
        if a.tool == b.tool
            && matches!(a.tool, "perform_imaging" | "interpret_imaging")
            && a.arguments["modality"] != b.arguments["modality"]
        {
            scanners += 1;
        }
    }
    Ok(
        json!({"dynamic_protocol":dynamic,"status":"passed","task":"5H","domain_calls":calls.len(),"violations":0,"simulator_complete":true,"common_causal_score":"passed","independent_effect_overlaps":overlaps,"cross_scanner_effect_overlaps":scanners,"effect_receives_bound_to_checked_occurrences":true,"scope":"one-use typed file/resource receive commits, both ICU requests, actual effects and readable findings; EPF owns dynamic order","absent_domain_effects_certified":false}),
    )
}
