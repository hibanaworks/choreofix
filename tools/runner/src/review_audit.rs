//! Actual review requests, results and effects. EPF checks source execution.
use crate::evidence::{Result, save};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

use crate::journal::{Call, Journal, ScoreMatches, one};

impl Call<'_> {
    fn target(&self) -> Result<&str> {
        let key = match self.tool {
            "implement_feature" => "feature_name",
            "code_review" => "pr_id",
            "merge_code" => "branch",
            _ => return Err("unexpected review-task tool".into()),
        };
        self.arguments[key]
            .as_str()
            .ok_or_else(|| "effect target".into())
    }
}

/// Match the review family's assigned inputs and actual output to the common scorer.
pub(super) fn check_scored_assignment(
    actors: &[Value],
    call: &Call,
    feature: &str,
    scores: &mut ScoreMatches,
) -> Result<()> {
    let actor = one(actors.iter().filter(|actor| actor["agent"] == call.agent))?;
    let actual = call.arguments.as_object().ok_or("effect argument object")?;
    let assignments = actor["calls"].as_array().ok_or("original assignments")?;
    if !assignments.iter().any(|assignment| {
        assignment["tool"] == call.tool
            && assignment["arguments"].as_object().is_some_and(|expected| {
                expected
                    .iter()
                    .all(|(key, value)| actual.get(key) == Some(value))
                    && actual.iter().all(|(key, value)| {
                        expected.contains_key(key)
                            || match (call.tool, key.as_str()) {
                                ("implement_feature", "source") => {
                                    value.as_str().is_some_and(|text| !text.trim().is_empty())
                                }
                                ("deploy_service", "environment") => value == "staging",
                                _ => false,
                            }
                    })
            })
    }) {
        return Err(format!(
            "{} {} differs from its original assignment",
            call.agent, call.tool
        )
        .into());
    }
    let scored = match call.tool {
        "implement_feature" => {
            let source = &call.result.1["data"]["source"];
            if actual
                .get("source")
                .is_some_and(|supplied| supplied != source)
            {
                return Err("implementation changed the submitted source".into());
            }
            json!({"feature":feature,"source":source})
        }
        "merge_code" => json!({"branch":feature}),
        "code_review" => json!({"target":feature}),
        "write_tests" => json!({"component":feature}),
        "run_tests" => json!({"suite":call.arguments["suite"].as_str().ok_or("test suite")?}),
        "deploy_service" | "validate_staging" | "rollback_service" => json!({"service":feature}),
        _ => return Err("unrecognized review-family score operation".into()),
    };
    scores.take(call.emitted, &scored)?;
    Ok(())
}

fn role(projection: &Value, name: &str) -> Result<u64> {
    crate::projection::named_id(&projection["compiled"]["roles"], name).map(u64::from)
}

/// Review files exchange application data and one kind of terminal status.
pub(super) fn business_frames<'a>(
    journal: &'a Journal,
) -> Result<Vec<(u64, &'a crate::journal::Frame<'a>)>> {
    use crate::projection::ProjectedPayload::Wire;
    use hibana::runtime::wire::WirePayload;
    let compiled = &journal.projection["compiled"];
    let (owner, label) = match compiled["task"].as_str() {
        Some("6E") => ("REVIEW_OWNER_A", 234),
        Some("6M") => (
            "REPO",
            crate::projection::named_id(&compiled["labels"], "TaskExit")?,
        ),
        Some("6H") => (
            "STAGING_ENV",
            crate::projection::named_id(&compiled["labels"], "TaskExit")?,
        ),
        _ => return Err("expected a review-family trial".into()),
    };
    let owner = role(journal.projection, owner)?;
    let mut data = Vec::new();
    for (&id, frame) in journal.application_data() {
        if frame.source == owner
            && frame.logical_label == label
            && frame.payload == Wire(i32::SCHEMA_ID)
        {
            if frame.bytes != 0i32.to_be_bytes() {
                return Err(format!("unsuccessful review service exit at frame {id}").into());
            }
        } else {
            data.push((id, frame));
        }
    }
    Ok(data)
}

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let projection = journal.projection;
    let journal_end = journal.row_count();
    let fixture = journal.fixture();
    if fixture["depth"].as_u64().is_none_or(|d| d > 2) {
        return Err("6E fixture".into());
    }
    let actors = journal.participants;

    let Journal {
        frames,
        calls,
        simulator_complete,
        ..
    } = journal;
    let depth = fixture["depth"].as_u64().ok_or("depth")? as usize;
    let overrides = fixture["failure_overrides"]
        .as_array()
        .ok_or("failure overrides")?;
    let mut indices = BTreeSet::new();
    for failure in overrides {
        let index = failure[1].as_u64().ok_or("review failure index")? as usize;
        if failure[0] != "code_review" || !indices.insert(index) {
            return Err("unsupported review failure override".into());
        }
    }
    let rejections = depth + indices.len();
    if indices.iter().copied().ne(depth..rejections) {
        return Err("review overrides must extend the original failure prefix".into());
    }
    let expected = 6 + 2 * rejections;
    if !simulator_complete || calls.len() != expected {
        return Err("original completion or call count".into());
    }
    for call in calls.values() {
        check_scored_assignment(actors, call, call.target()?, score_matches)?;
    }

    let repo = role(projection, "REPO")?;
    let mut checked_json = BTreeSet::new();
    let repository_calls = calls
        .values()
        .filter(|call| call.tool != "code_review")
        .count();
    let review_calls = calls
        .values()
        .filter(|call| call.tool == "code_review")
        .collect::<Vec<_>>();
    let ordered_calls = journal.issued_calls();
    for call in ordered_calls {
        let feature = match call.target()? {
            "user_authentication" | "dev_a_feature" => 0,
            "notification_feature" | "dev_b_feature" => 1,
            _ => return Err("unknown operation target".into()),
        };
        let (file, reviewer, owner, review_file) = if feature == 0 {
            ("A_FILE", "REVIEW_A", "REVIEW_OWNER_A", "A_REVIEW_FILE")
        } else {
            ("B_FILE", "REVIEW_B", "REVIEW_OWNER_B", "B_REVIEW_FILE")
        };
        let (file, reviewer, owner, review_file) = (
            role(projection, file)?,
            role(projection, reviewer)?,
            role(projection, owner)?,
            role(projection, review_file)?,
        );
        let (result_at, result) = call.result;
        let next = calls
            .values()
            .filter(|other| {
                other.emitted > call.emitted
                    && other.tool == call.tool
                    && other.target().ok() == call.target().ok()
            })
            .map(|other| other.emitted)
            .min()
            .unwrap_or(journal_end);
        let (from, to, request_label, reply_label) = match call.tool {
            "implement_feature" => (file, repo, 200 + feature, 208 + feature),
            "merge_code" => (file, repo, 202 + feature, 210 + feature),
            "code_review" => (review_file, reviewer, 5 + feature, 5 + feature),
            _ => return Err("unknown effect".into()),
        };
        let request = one(frames.values().filter(|f| {
            f.direction(from, to)
                && u64::from(f.logical_label) == request_label
                && !checked_json.contains(&f.sent)
                && f.received < call.emitted
                && f.value().is_ok_and(|v| v == *call.arguments)
        }))?;
        checked_json.insert(request.sent);
        let reply = one(frames.values().filter(|f| {
            f.direction(to, from)
                && u64::from(f.logical_label) == reply_label
                && !checked_json.contains(&f.sent)
                && f.sent > result_at
                && f.sent < next
                && f.value().is_ok_and(|v| v == *result)
        }))?;
        checked_json.insert(reply.sent);
        match call.tool {
            "implement_feature" => {
                if result["success"] != true {
                    return Err("implementation failed".into());
                }
                let ready = one(frames.values().filter(|f| {
                    f.direction(repo, reviewer)
                        && u64::from(f.logical_label) == 5 + feature
                        && f.sent > result_at
                        && f.sent < next
                        && f.value().is_ok_and(|v| v == *result)
                }))?;
                if !checked_json.insert(ready.sent) {
                    return Err("reused implementation readiness".into());
                }
            }
            "code_review" => {
                let previous = review_calls
                    .iter()
                    .filter(|c| c.target().ok() == call.target().ok() && c.emitted < call.emitted)
                    .map(|c| c.result.0)
                    .max()
                    .unwrap_or(0);
                let implementation = calls
                    .values()
                    .filter(|c| {
                        c.tool == "implement_feature"
                            && c.target().ok() == call.target().ok()
                            && previous < c.started.0
                            && c.started.0 < call.emitted
                    })
                    .max_by_key(|c| c.started.0)
                    .ok_or("review without a fresh implementation")?;
                if implementation.ended.0 >= call.started.0 {
                    return Err("review before implementation".into());
                }
                let (impl_at, impl_result) = implementation.result;
                one(frames.values().filter(|f| {
                    f.direction(repo, reviewer)
                        && u64::from(f.logical_label) == 5 + feature
                        && f.sent > impl_at
                        && f.received < call.emitted
                        && f.value().is_ok_and(|v| v == *impl_result)
                }))?;
                if result["data"]["target"] != call.arguments["pr_id"]
                    || result["data"]["candidate_sha256"] != impl_result["data"]["candidate_sha256"]
                {
                    return Err("review names another actual candidate".into());
                }
                let success = result["success"].as_bool().ok_or("review outcome")?;
                let label = if feature == 0 {
                    if success { 30 } else { 31 }
                } else if success {
                    40
                } else {
                    41
                };
                let approval = one(frames.values().filter(|f| {
                    f.direction(owner, repo)
                        && f.logical_label == label
                        && f.sent > result_at
                        && f.sent < next
                        && !checked_json.contains(&f.sent)
                        && f.value().is_ok_and(|v| v == *result)
                }))?;
                let approved_at = approval.received;
                checked_json.insert(approval.sent);
                let feedback = one(frames.values().filter(|f| {
                    f.direction(repo, file)
                        && u64::from(f.logical_label) == file
                        && f.sent > approved_at
                        && f.sent < next
                        && !checked_json.contains(&f.sent)
                        && f.value().is_ok_and(|v| v == *result)
                }))?;
                checked_json.insert(feedback.sent);
            }
            "merge_code" => {
                let feature = if feature == 0 {
                    "user_authentication"
                } else {
                    "notification_feature"
                };
                let reviewed = review_calls
                    .iter()
                    .filter(|c| c.target().is_ok_and(|v| v == feature) && c.ended.0 < call.emitted)
                    .max_by_key(|c| c.ended.0)
                    .ok_or("merge without review")?;
                let implemented = calls
                    .values()
                    .filter(|c| {
                        c.tool == "implement_feature"
                            && c.target().is_ok_and(|v| v == feature)
                            && c.started.0 < call.emitted
                    })
                    .max_by_key(|c| c.started.0)
                    .ok_or("merge without implementation")?;
                if result["success"] != true
                    || reviewed.result.1["success"] != true
                    || implemented.ended.0 >= reviewed.started.0
                {
                    return Err("merge lacks approval for the current implementation".into());
                }
            }
            _ => unreachable!(),
        }
    }
    let actual_json = business_frames(journal)?
        .into_iter()
        .map(|(_, frame)| frame.sent)
        .collect::<BTreeSet<_>>();
    if actual_json != checked_json {
        return Err("missing, duplicate or extra actual business data".into());
    }
    let reviews = review_calls.len();
    let mut selections: Vec<_> = calls
        .values()
        .filter(|call| call.tool == "code_review")
        .collect();
    selections.sort_by_key(|call| call.emitted);
    let targets = selections
        .iter()
        .map(|call| call.target())
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"wire_validation":"compiled wire membership, review contracts and EPF source-execution interpretation","status":"passed","task":"6E","kind":"completed_actual_wasi_review_trace","scored_benchmark":false,
        "depth":fixture["depth"],"carrier_frames":frames.len(),"domain_calls":calls.len(),"actual_resource_endpoint_requests":repository_calls,
        "repository_endpoint_lifetime":"one initial loan, retained by its owner until run end","actual_review_requests":reviews,"guest_exits":actors.len(),"simulator_complete":true,
        "violations":0,"overlapping_effect_pairs":journal.overlapping_effect_pairs(),"review_targets":targets,
        "direct_file_requests_and_replies":true,"effect_receives_bound_to_checked_occurrences":true,"dynamic_protocol":dynamic}),
    )
}

pub fn check_mutants(task: &str, path: &Path, output: &Path) -> Result<Value> {
    let evidence = crate::journal::Evidence::open(path)?;
    let audit = evidence.audit(task)?;
    let dynamic = &audit["dynamic_protocol"];
    let journal = crate::journal::read(&evidence.rows, &evidence.projection, dynamic)?;
    let ids = business_frames(&journal)?
        .into_iter()
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    let first = *ids.first().ok_or("no review-family business frames")?;
    let verify = crate::journal::effect_checker(&evidence.projection, dynamic)?;
    let mut mutants = crate::journal::json_frame_mutants(&evidence.rows, &ids, &verify)?;
    mutants.extend(crate::journal::header_mutants(
        &evidence.rows,
        first,
        &verify,
    )?);
    let mut result = json!({"status":"passed","task":task,"source_events_sha256":evidence.events_hash,
        "audit":audit,"count":mutants.len(),"mutants":mutants,"model_calls":0,
        "scope":"Recorded business inputs, replies and wire headers checked against the original EPF interpretation."});
    if let Some(digest) = result["audit"].get("verifier_binary_sha256").cloned() {
        result["verifier_binary_sha256"] = digest;
    }
    fs::create_dir(output)?;
    save(&output.join("summary.json"), &result)?;
    Ok(result)
}
