//! Offline checks of immutable, previously captured QA repair cases.
//! This test never executes a guest or qualifies a current-source runtime.
use crate::{
    evidence::{Result, digest, save},
    journal::{Evidence, Journal},
    projection,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

/// Use the same three provenance mutations for fresh and saved captures.
pub(crate) fn qa_receipt_mutations(checked: &Journal, rows: &[Value]) -> Result<Vec<Value>> {
    let qa_role = checked.role("QA_ENGINEER")?;
    let store_role = checked.role("ARTIFACT_STORE")?;
    let labels = &checked.projection["compiled"]["labels"];
    let front_label = projection::named_id(labels, "FrontendQaEvidence")?;
    let back_label = projection::named_id(labels, "BackendQaEvidence")?;
    let evidence = checked
        .edge(qa_role, store_role, front_label)
        .chain(checked.edge(qa_role, store_role, back_label))
        .find(|(_, frame)| {
            frame
                .value()
                .is_ok_and(|value| value["report"]["success"] == false)
        })
        .ok_or("missing failed QA receipt")?
        .1;
    let mut mutations = Vec::new();
    for (pointer, replacement) in [
        ("/report/data/receipt", json!(0)),
        ("/report/success", json!(true)),
        ("/test_request", Value::Null),
    ] {
        let mut altered = evidence.value()?;
        *altered
            .pointer_mut(pointer)
            .ok_or("missing QA receipt mutation field")? = replacement;
        let mut changed = rows.to_vec();
        changed[evidence.sent]["message"]["payload"] = json!(serde_json::to_vec(&altered)?);
        let error = checked
            .check_changed_rows(&changed)
            .err()
            .ok_or("audit accepted changed QA provenance")?;
        mutations.push(json!({"field":pointer,"rejected":true,"reason":error.to_string()}));
    }
    Ok(mutations)
}

#[test]
#[ignore = "requires an explicit saved 16H QA capture root and a fresh offline output directory"]
fn saved_qa_rebuild_captures_pass_source_effect_and_provenance_checks() -> Result<()> {
    let saved = PathBuf::from(
        std::env::var_os("CHOREOFIX_16H_SAVED_EVIDENCE")
            .ok_or("set CHOREOFIX_16H_SAVED_EVIDENCE to the immutable saved capture root")?,
    )
    .canonicalize()?;
    let output = PathBuf::from(
        std::env::var_os("CHOREOFIX_16H_SAVED_AUDIT_OUTPUT")
            .ok_or("set CHOREOFIX_16H_SAVED_AUDIT_OUTPUT to a fresh offline output directory")?,
    );
    fs::create_dir(&output)?;
    let auditor_hash = digest(&std::env::current_exe()?)?;
    let source_manifest_hash = digest(&saved.join("build-source.sha256"))?;
    let build_receipt_hash = digest(&saved.join("build-receipt.json"))?;
    let cases = [
        "qa-rebuild-frontend",
        "qa-rebuild-backend",
        "qa-rebuild-frontend-backend",
        "qa-rebuild-backend-frontend",
        "qa-e2e-rebuild-frontend",
        "qa-e2e-rebuild-backend",
        "qa-e2e-rebuild-frontend-backend",
        "qa-e2e-rebuild-backend-frontend",
    ];
    let selected = std::env::var("CHOREOFIX_16H_SAVED_CASES")
        .ok()
        .map(|value| value.split(',').map(str::to_owned).collect::<BTreeSet<_>>());
    if let Some(selected) = &selected {
        assert!(!selected.is_empty() && selected.iter().all(|case| cases.contains(&case.as_str())));
    }
    let mut completed = Vec::new();
    for case in cases {
        if selected
            .as_ref()
            .is_some_and(|selected| !selected.contains(case))
        {
            continue;
        }
        let directory = saved.join(case);
        let metadata: Value = serde_json::from_slice(&fs::read(directory.join("case.json"))?)?;
        let components = metadata["qa_rebuild_components"]
            .as_array()
            .ok_or("QA repair components")?;
        assert!((1..=2).contains(&components.len()));
        let failed_tool = metadata["injected_qa_failure"]
            .as_str()
            .ok_or("injected QA failure")?;
        assert_eq!(
            failed_tool,
            if case.starts_with("qa-e2e-") {
                "run_e2e_tests"
            } else {
                "run_integration_tests"
            }
        );
        let evidence = Evidence::open(&directory.join("events.jsonl"))?;
        let result = evidence.audit_with("16H", |checked, baseline| {
            assert_eq!(baseline["simulator_complete"], true);
            assert_eq!(baseline["violations"], 0);
            let calls = checked.issued_calls();
            assert_eq!(calls.len(), 23 + 4 * components.len() + usize::from(failed_tool == "run_e2e_tests"));
            for selected in ["frontend", "backend"] {
                let image = format!("{selected}_image");
                let expected = 1 + usize::from(components.contains(&json!(selected)));
                assert_eq!(calls.iter().filter(|call| call.tool == "publish_artifact" && call.arguments["artifact"] == image).count(), expected);
            }
            let suites = calls.iter().filter(|call| call.tool == failed_tool).collect::<Vec<_>>();
            assert_eq!(suites.len(), 2);
            assert_eq!(suites[0].result.1["success"], false);
            assert_eq!(suites[1].result.1["success"], true);
            assert!(calls.iter().any(|call| call.tool == "run_smoke_tests" && call.arguments["target"] == "canary_66"));
            let mutations = qa_receipt_mutations(checked, &evidence.rows)?;
            let execution = output.join(format!("{case}-execution.json"));
            save(&execution, checked.execution)?;
            Ok(json!({
                "kind":"offline_saved_capture_audit", "case":case,
                "source_directory":directory, "source_case_sha256":digest(&directory.join("case.json"))?,
                "source_build_receipt_sha256":build_receipt_hash, "source_manifest_sha256":source_manifest_hash,
                "auditor_sha256":auditor_hash, "effect_audit":baseline,
                "execution_witness_sha256":digest(&execution)?,
                "qa_receipt_mutations":mutations, "model_calls":0,
                "current_source_runtime_executed":false, "task_qualified":false
            }))
        })?;
        save(&output.join(format!("{case}.json")), &result)?;
        println!("saved QA capture passed source/effect/provenance checks: {case}");
        completed.push(json!({"case":case,"effects":result["effect_audit"]["domain_calls"],"captured_records":result["effect_audit"]["dynamic_protocol"]["captured_records"],"qa_receipt_mutations_rejected":3}));
    }
    assert_eq!(completed.len(), selected.as_ref().map_or(8, BTreeSet::len));
    let all_eight_captures_checked = completed.len() == 8;
    save(
        &output.join("result.json"),
        &json!({
        "kind":"offline_saved_capture_audit", "status":"passed", "cases":completed,
        "all_eight_captures_checked":all_eight_captures_checked,
            "auditor_sha256":auditor_hash, "source_directory":saved,
            "source_build_receipt_sha256":build_receipt_hash, "source_manifest_sha256":source_manifest_hash,
            "model_calls":0, "current_source_runtime_executed":false, "task_qualified":false
        }),
    )?;
    Ok(())
}
