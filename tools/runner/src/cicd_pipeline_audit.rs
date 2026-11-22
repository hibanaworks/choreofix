//! Check 16M effects against the selected executable's committed requests and replies.
use crate::journal::{Journal, ScoreMatches};
use crate::{evidence::Result, journal::one};
use serde_json::{Value, json};
use std::{collections::BTreeSet, ops::Range};

/// The pipeline projection exports names for its physical requests and replies.
pub(crate) fn receipt_labels(journal: &Journal) -> Result<BTreeSet<u8>> {
    let labels = &journal.projection["compiled"]["labels"];
    labels
        .as_object()
        .ok_or("pipeline receipt labels")?
        .keys()
        .map(|name| crate::projection::named_id(labels, name))
        .collect()
}

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let journal_end = journal.row_count();
    let compiled = &artifact["compiled"];
    let score = journal.scored_events;
    let role = |name: &str| compiled["roles"][name].as_u64().ok_or("pipeline role");
    let mut used = BTreeSet::new();
    let mut take = |(from, to, label, actor): (&str, &str, &str, &str),
                    window: Range<usize>,
                    expected: &Value|
     -> Result<u64> {
        let (from, to, actor) = (role(from)?, role(to)?, role(actor)?);
        let logical = compiled["labels"][label]
            .as_u64()
            .ok_or("pipeline message")?;
        let (&id, _) = one(journal.frames.iter().filter(|(id, frame)| {
            !used.contains(*id)
                && frame.direction(from, to)
                && u64::from(frame.logical_label) == logical
                && window.contains(&frame.received)
                && frame.receipt["receive_commit"]["actor"] == actor
                && frame.value().is_ok_and(|value| value == *expected)
        }))
        .map_err(|error| format!("{label} {from}->{to}: {error}"))?;
        used.insert(id);
        Ok(id)
    };

    let mut effects = Vec::new();
    for call in journal.calls.values() {
        let agent = call.agent;
        let tool = call.tool;
        let arguments = call.arguments;
        let (result_at, result) = call.result;
        let receipt = result["data"]["receipt"]
            .as_u64()
            .ok_or("common effect receipt")?;
        let (index, observed) = one(score
            .iter()
            .enumerate()
            .filter(|(_, event)| event["result"]["receipt"] == receipt))
        .map_err(|_| "common score receipt is missing or duplicated")?;
        score_matches.take_at(index, call.emitted, arguments)?;
        if observed["completed_at"].as_f64().is_none() {
            return Err("common score changed the actual pipeline effect".into());
        }

        let (file, vm) = match agent {
            "FRONTEND_DEV" => ("FRONTEND_FILE", "FRONTEND_VM"),
            "BACKEND_DEV" => ("BACKEND_FILE", "BACKEND_VM"),
            "QA_ENGINEER" => ("QA_FILE", "QA_VM"),
            "RELEASE_ENGINEER" => ("RELEASE_FILE", "RELEASE_VM"),
            _ => return Err("unexpected pipeline effect actor".into()),
        };
        let target = arguments["target"].as_str();
        let (resource, input, holder, output) = match (tool, target) {
            ("compile_code", _) => ("BUILD_SERVER", "Compile", agent, "Compiled"),
            ("run_unit_tests", _) => ("BUILD_SERVER", "UnitTest", agent, "UnitTested"),
            ("pull_artifacts", Some("test_harness")) => {
                ("ARTIFACT_STORE", "PullForQa", "REGISTRY_OWNER", "QaPulled")
            }
            ("pull_artifacts", Some("staging_deploy")) => (
                "ARTIFACT_STORE",
                "PullForRelease",
                "REGISTRY_OWNER",
                "ReleasePulled",
            ),
            ("run_integration_tests", _) => ("TEST_ENV", "Integration", "QA", "Integrated"),
            ("run_e2e_tests", _) => ("TEST_ENV", "E2e", "QA", "E2eTested"),
            ("deploy_staging", _) => ("TEST_ENV", "Stage", "RELEASE", "Staged"),
            ("run_smoke_tests", Some("staging")) => {
                ("TEST_ENV", "SmokeStaging", "RELEASE", "StagingResult")
            }
            ("deploy_production", _) => ("PROD_ENV", "Deploy", "RELEASE", "Deployed"),
            ("run_smoke_tests", Some("production")) => {
                ("PROD_ENV", "SmokeProduction", "RELEASE", "ProductionSmoke")
            }
            ("publish_artifact", _) => (
                "REGISTRY_OWNER",
                "RegisterArtifact",
                "REGISTRY_OWNER",
                "Published",
            ),
            _ => return Err(format!("unknown pipeline effect {tool} {target:?}").into()),
        };

        let (requests, replies) = if tool == "publish_artifact" {
            let receipt = take((file, agent, "Publish", agent), 0..call.emitted, arguments)?;
            let workspace = take(
                ("BUILD_SERVER", resource, "ReadBuild", holder),
                journal.frames[&receipt].received..call.emitted,
                arguments,
            )?;
            let registry = take(
                ("ARTIFACT_STORE", resource, input, holder),
                journal.frames[&receipt].received..call.emitted,
                arguments,
            )?;
            let real = take(
                (resource, agent, output, agent),
                result_at..journal_end,
                result,
            )?;
            let delivered = take(
                (agent, file, output, vm),
                journal.frames[&real].received..journal_end,
                result,
            )?;
            (vec![receipt, workspace, registry], vec![real, delivered])
        } else {
            let received = take((file, resource, input, holder), 0..call.emitted, arguments)?;
            let delivered = take((resource, file, output, vm), result_at..journal_end, result)?;
            (vec![received], vec![delivered])
        };
        effects.push(json!({"agent":agent,"tool":tool,"arguments":arguments,
                            "request_frames":requests,"reply_frames":replies}));
    }
    let receipts = receipt_labels(journal)?;
    journal.check_application_data(|id, f| {
        !receipts.contains(&f.logical_label) || used.contains(&id)
    })?;
    Ok(json!({
        "status": "passed",
        "task": "16M",
        "simulator_complete": journal.simulator_complete,
        "violations": 0,
        "dynamic": dynamic,
        "effects": effects,
    }))
}
