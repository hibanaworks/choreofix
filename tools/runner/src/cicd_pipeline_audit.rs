//! Check pipeline effects against committed resource requests, replies and the common score.
use crate::evidence::Result;
use crate::journal::{Frame, Journal, ScoreMatches, one};
use serde_json::{Value, json};
use std::collections::BTreeSet;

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

type Edge<'a> = (&'a str, &'a str, &'a str, &'a str);
type Receipts<'a> = (Vec<Edge<'a>>, Vec<Edge<'a>>);

fn receipts<'a>(task: &str, agent: &'a str, tool: &str, args: &Value) -> Result<Receipts<'a>> {
    let developer = match agent {
        "FRONTEND_DEV" => Some(("FRONTEND_FILE", "FRONTEND_VM")),
        "BACKEND_DEV" => Some(("BACKEND_FILE", "BACKEND_VM")),
        _ => None,
    };
    if let Some((file, vm)) = developer {
        if tool == "publish_artifact" {
            return Ok((
                vec![
                    (file, agent, "Publish", agent),
                    (
                        "BUILD_SERVER",
                        "REGISTRY_OWNER",
                        "ReadBuild",
                        "REGISTRY_OWNER",
                    ),
                    (
                        "ARTIFACT_STORE",
                        "REGISTRY_OWNER",
                        "RegisterArtifact",
                        "REGISTRY_OWNER",
                    ),
                ],
                vec![
                    ("REGISTRY_OWNER", agent, "Published", agent),
                    (agent, file, "Published", vm),
                ],
            ));
        }
        let (input, output) = match tool {
            "compile_code" => ("Compile", "Compiled"),
            "run_unit_tests" => ("UnitTest", "UnitTested"),
            _ => return Err(format!("unexpected developer effect {agent}/{tool}").into()),
        };
        return Ok((
            vec![(file, "BUILD_SERVER", input, agent)],
            vec![("BUILD_SERVER", file, output, vm)],
        ));
    }
    if task == "16H" {
        return hard_receipts(agent, tool, args);
    }
    let (file, vm) = match agent {
        "QA_ENGINEER" => ("QA_FILE", "QA_VM"),
        "RELEASE_ENGINEER" => ("RELEASE_FILE", "RELEASE_VM"),
        _ => return Err("unexpected pipeline participant".into()),
    };
    let (resource, input, holder, output) = match (agent, tool, args["target"].as_str()) {
        ("QA_ENGINEER", "pull_artifacts", Some("test_harness")) => {
            ("ARTIFACT_STORE", "PullForQa", "REGISTRY_OWNER", "QaPulled")
        }
        ("RELEASE_ENGINEER", "pull_artifacts", Some("staging_deploy")) => (
            "ARTIFACT_STORE",
            "PullForRelease",
            "REGISTRY_OWNER",
            "ReleasePulled",
        ),
        ("QA_ENGINEER", "run_integration_tests", _) => {
            ("TEST_ENV", "Integration", "QA", "Integrated")
        }
        ("QA_ENGINEER", "run_e2e_tests", _) => ("TEST_ENV", "E2e", "QA", "E2eTested"),
        ("RELEASE_ENGINEER", "deploy_staging", _) => ("TEST_ENV", "Stage", "RELEASE", "Staged"),
        ("RELEASE_ENGINEER", "run_smoke_tests", Some("staging")) => {
            ("TEST_ENV", "SmokeStaging", "RELEASE", "StagingResult")
        }
        ("RELEASE_ENGINEER", "deploy_production", _) => {
            ("PROD_ENV", "Deploy", "RELEASE", "Deployed")
        }
        ("RELEASE_ENGINEER", "run_smoke_tests", Some("production")) => {
            ("PROD_ENV", "SmokeProduction", "RELEASE", "ProductionSmoke")
        }
        _ => return Err(format!("unexpected 16M effect {agent}/{tool} {args}").into()),
    };
    Ok((
        vec![(file, resource, input, holder)],
        vec![(resource, file, output, vm)],
    ))
}

// Each entry names the logical endpoints, message and receiving actor. Independent
// resource receives precede the call. Replies follow the actual simulator result.

fn hard_receipts<'a>(agent: &'a str, tool: &str, args: &Value) -> Result<Receipts<'a>> {
    let registry = "REGISTRY_OWNER";
    let service = "REGISTRY_SERVICE";
    let file = "RELEASE_FILE";
    let green = "PROD_GREEN";
    let stage = "STAGING_ENV";
    let qa = "QA_ENGINEER";
    let db = "DB_ADMIN";
    let sample = |source| (source, file, "StagingSample", service);
    let stage_replies = [
        (stage, qa, "StageResult", qa),
        (qa, "ARTIFACT_STORE", "StageResult", registry),
        ("ARTIFACT_STORE", file, "StageResult", service),
    ];
    let inputs;
    let outputs;
    match (agent, tool) {
        ("DB_ADMIN", "run_db_migration") => {
            inputs = vec![
                ("DB_FILE", "ARTIFACT_STORE", "Submit", registry),
                (
                    "ARTIFACT_STORE",
                    "BUILD_MASTER",
                    "MigrationApproved",
                    "BUILD_MASTER",
                ),
                ("BUILD_MASTER", db, "MigrationApproved", db),
                ("BUILD_SERVER", stage, "UseBuild", db),
                (db, stage, "UseStaging", db),
            ];
            outputs = vec![
                (stage, db, "MigrationEffect", db),
                (db, "DB_FILE", "Result", "POOL"),
            ];
        }
        ("SECURITY_REVIEWER", "pull_artifacts" | "run_security_scan") => {
            let (request, reply) = if tool == "pull_artifacts" {
                ("Pull", "Pulled")
            } else {
                ("Scan", "Scanned")
            };
            inputs = vec![("REVIEW_FILE", "ARTIFACT_STORE", request, registry)];
            outputs = vec![("ARTIFACT_STORE", "REVIEW_FILE", reply, service)];
        }
        ("QA_ENGINEER" | "RELEASE_ENGINEER", "pull_artifacts") => {
            let (inlet, request, reply) = if agent == qa {
                ("QA_REGISTRY_FILE", "PullForQa", "QaRegistryResult")
            } else {
                (file, "PullForProduction", "ProductionWorkspace")
            };
            inputs = vec![(inlet, "ARTIFACT_STORE", request, registry)];
            outputs = vec![("ARTIFACT_STORE", inlet, reply, service)];
        }
        ("QA_ENGINEER", "run_integration_tests" | "run_e2e_tests") => {
            let (request, reply) = if tool == "run_integration_tests" {
                ("Integration", "Integrated")
            } else {
                ("E2e", "E2eTested")
            };
            inputs = vec![("QA_FILE", qa, request, qa), (qa, "TEST_ENV", request, qa)];
            outputs = vec![("TEST_ENV", "QA_FILE", reply, "TEST_OWNER")];
        }
        ("RELEASE_ENGINEER", "deploy_to_env") => match args["environment"].as_str() {
            Some("STAGING_ENV") => {
                inputs = vec![(file, stage, "StageDeployment", db)];
                outputs = stage_replies.to_vec();
            }
            Some("PROD_GREEN") => {
                inputs = vec![(file, green, "GreenDeployment", green)];
                outputs = [(green, stage, "GreenResult", db)]
                    .into_iter()
                    .chain(stage_replies)
                    .collect();
            }
            _ => return Err("unknown observed release environment".into()),
        },
        ("RELEASE_ENGINEER", "run_smoke_tests") => {
            let (resource, request, holder) = match args["target"].as_str() {
                Some("staging") => (stage, "StagingSmoke", db),
                Some("PROD_GREEN") => (green, "GreenSmoke", green),
                Some("canary_33") => (green, "Canary33", green),
                Some("canary_66") => (green, "Canary66", green),
                _ => return Err("unknown observed smoke target".into()),
            };
            let mut requests = vec![(file, resource, request, holder)];
            match request {
                "Canary33" => {
                    requests.push(("CANARY_SLOTS", "FIRST_SLOT", "FirstSlotSample", green))
                }
                "Canary66" => requests.extend([
                    ("CANARY_SLOTS", "FIRST_SLOT", "FirstShare66", green),
                    ("CANARY_SLOTS", "SECOND_SLOT", "SecondShare66", green),
                ]),
                _ => {}
            }
            inputs = requests;
            outputs = vec![sample(resource)];
        }
        _ => return Err(format!("unexpected 16H effect {agent}/{tool}").into()),
    }
    Ok((inputs, outputs))
}
type WireEdge = (u64, u64, u64);

/// The 16H file and I/O protocols reuse label numbers on different logical edges.
/// Build its effect-edge inventory from all assigned operations, including those
/// never called. Other messages can share the same logical label.
pub(crate) fn receipt_edges(journal: &Journal) -> Result<BTreeSet<WireEdge>> {
    let fixture = journal.fixture();
    let labels = &journal.projection["compiled"]["labels"];
    let mut edges = BTreeSet::new();
    for peer in fixture["fixtures"].as_array().ok_or("participants")? {
        let agent = peer["agent"].as_str().ok_or("assigned actor")?;
        for op in peer["operations"].as_array().ok_or("assigned operations")? {
            let tool = op["name"].as_str().ok_or("assigned operation")?;
            let choices: &[&str] = match tool {
                "deploy_to_env" => &["STAGING_ENV", "PROD_GREEN"],
                "run_smoke_tests" => &["staging", "PROD_GREEN", "canary_33", "canary_66"],
                _ => &[""],
            };
            for choice in choices {
                let (requests, replies) = receipts(
                    "16H",
                    agent,
                    tool,
                    &json!({"environment":choice,"target":choice}),
                )?;
                for (from, to, label, _) in requests.into_iter().chain(replies) {
                    edges.insert((
                        journal.role(from)?,
                        journal.role(to)?,
                        u64::from(crate::projection::named_id(labels, label)?),
                    ));
                }
            }
        }
    }
    Ok(edges)
}

pub(crate) fn edge(frame: &Frame) -> WireEdge {
    (frame.source, frame.target, u64::from(frame.logical_label))
}

/// Committed receives on a declared edge at the actor that actually owns its view.
fn frames_on<'a, 'r>(
    journal: &'a Journal<'r>,
    (from, to, label, actor): Edge<'_>,
) -> Result<impl Iterator<Item = (&'a u64, &'a Frame<'r>)> + use<'a, 'r>> {
    let actor = journal.role(actor)?;
    let label = crate::projection::named_id(&journal.projection["compiled"]["labels"], label)?;
    Ok(journal
        .edge(journal.role(from)?, journal.role(to)?, label)
        .filter(move |(_, f)| f.receipt["receive_commit"]["actor"] == actor))
}

/// A release file can receive a denial before the simulator is called. Match that
/// occurrence separately so an identical later retry still needs its own input.
fn refusals(journal: &Journal, used: &mut BTreeSet<u64>) -> Result<Vec<Value>> {
    let mut denied = Vec::new();
    let calls = journal.issued_calls();
    // A deferred migration returns to the submitting file without consuming either resource.
    for (&id, decision) in frames_on(
        journal,
        (
            "ARTIFACT_STORE",
            "BUILD_MASTER",
            "MigrationDeferred",
            "BUILD_MASTER",
        ),
    )? {
        let (&submitted, request) = frames_on(
            journal,
            ("DB_FILE", "ARTIFACT_STORE", "Submit", "REGISTRY_OWNER"),
        )?
        .filter(|(_, f)| f.received < decision.sent)
        .max_by_key(|(_, f)| f.received)
        .ok_or("migration denial without a submitted request")?;
        let (&forwarded, response) = frames_on(
            journal,
            ("BUILD_MASTER", "DB_ADMIN", "MigrationDeferred", "DB_ADMIN"),
        )?
        .filter(|(_, f)| decision.received < f.sent)
        .min_by_key(|(_, f)| f.sent)
        .ok_or("migration refusal did not reach the database")?;
        let (&delivered, reply) = frames_on(journal, ("DB_ADMIN", "DB_FILE", "Result", "POOL"))?
            .filter(|(_, f)| response.received < f.sent)
            .min_by_key(|(_, f)| f.sent)
            .ok_or("migration denial did not reach its file")?;
        let result = decision.value()?;
        if result["success"] != false
            || result["status"] != "migration_deferred"
            || response.value()? != result
            || reply.value()? != result
            || ![submitted, id, forwarded, delivered]
                .into_iter()
                .all(|frame| used.insert(frame))
        {
            return Err("changed or reused migration denial".into());
        }
        denied.push(
            json!({"tool":"run_db_migration","arguments":request.value()?,
            "request_frames":[submitted],"reply_frames":[id,forwarded,delivered],"result":result}),
        );
    }
    for (tool, args) in [
        ("deploy_to_env", json!({"environment":"STAGING_ENV"})),
        ("deploy_to_env", json!({"environment":"PROD_GREEN"})),
        ("run_smoke_tests", json!({"target":"staging"})),
        ("run_smoke_tests", json!({"target":"PROD_GREEN"})),
        ("run_smoke_tests", json!({"target":"canary_33"})),
    ] {
        let (inputs, outputs) = hard_receipts("RELEASE_ENGINEER", tool, &args)?;
        for (&request_id, request) in frames_on(journal, inputs[0])? {
            let (&reply_id, reply) = frames_on(journal, outputs[0])?
                .filter(|(_, f)| f.sent > request.received)
                .min_by_key(|(_, f)| f.sent)
                .ok_or("release request lacks a service reply")?;
            let value = reply.value()?;
            if value["data"]["receipt"].is_u64() {
                continue;
            }
            if request.value()? != args || value["success"] != false {
                return Err("invalid local release denial".into());
            }
            let evidence = |edge| -> Result<Value> {
                let (_, f) = one(frames_on(journal, edge)?
                    .filter(|(_, f)| request.received < f.sent && f.received < reply.sent))
                .map_err(|_| "denial lacks a unique committed decision")?;
                f.value()
            };
            let latest = |name: &str, key: &str, target: &str, passing: bool| {
                calls
                    .iter()
                    .copied()
                    .filter(|c| {
                        c.tool == name
                            && c.result.0 < reply.sent
                            && c.arguments[key] == target
                            && (!passing || c.result.1["success"] == true)
                    })
                    .max_by_key(|c| c.result.0)
                    .map_or(&Value::Null, |c| c.result.1)
            };
            let reason = if args["environment"] == "STAGING_ENV" {
                if value.get("assessment").is_some() {
                    let assessment =
                        evidence(("QA_ENGINEER", "STAGING_ENV", "StageDenied", "DB_ADMIN"))?;
                    if assessment["success"] != false {
                        return Err("stage denial cites a passing assessment".into());
                    }
                    json!({"success":false,"error":"release candidate has not passed its checks","assessment":assessment})
                } else {
                    let approved =
                        evidence(("QA_ENGINEER", "STAGING_ENV", "StageApproved", "DB_ADMIN"))?;
                    let migration = latest(
                        "run_db_migration",
                        "migration_type",
                        "test_migration",
                        false,
                    );
                    if approved["success"] != true
                        || (migration["success"] == true && approved["test_request"] == *migration)
                    {
                        return Err("stage migration denial conflicts with evidence".into());
                    }
                    json!({"success":false,"error":"test migration has not passed","migration":migration})
                }
            } else if args["environment"] == "PROD_GREEN" {
                let assessment =
                    evidence(("STAGING_ENV", "PROD_GREEN", "GreenAssessment", "PROD_GREEN"))?;
                let qa_label = match assessment["assessment"]["success"].as_bool() {
                    Some(true) => "StageApproved",
                    Some(false) => "StageDenied",
                    None => return Err("green denial has no QA verdict".into()),
                };
                let qa = evidence(("QA_ENGINEER", "STAGING_ENV", qa_label, "DB_ADMIN"))?;
                let migration = latest(
                    "run_db_migration",
                    "migration_type",
                    "test_migration",
                    false,
                );
                let smoke = frames_on(
                    journal,
                    (
                        "STAGING_ENV",
                        "RELEASE_FILE",
                        "StagingSample",
                        "REGISTRY_SERVICE",
                    ),
                )?
                .filter(|(_, f)| f.sent < reply.sent)
                .max_by_key(|(_, f)| f.sent)
                .map(|(_, f)| f.value())
                .transpose()?
                .unwrap_or(Value::Null);
                let deployment = latest("deploy_to_env", "environment", "STAGING_ENV", true);
                let ready = qa["success"] == true
                    && migration["success"] == true
                    && smoke["success"] == true
                    && deployment["data"]["receipt"].is_u64()
                    && smoke["data"]["deployment"] == deployment["data"]["receipt"]
                    && smoke["data"]["artifacts"]
                        == qa["workspace"]["checkout"]["data"]["artifacts"];
                if ready
                    || assessment
                        != json!({"success":false,"assessment":qa,"migration":migration,"staging_smoke":smoke})
                {
                    return Err("green denial conflicts with its observed inputs".into());
                }
                assessment
            } else if args["target"] == "canary_33" {
                let smoke = latest("run_smoke_tests", "target", "PROD_GREEN", false);
                let deployment = latest("deploy_to_env", "environment", "PROD_GREEN", true);
                if smoke["success"] == true
                    && smoke["data"]["deployment"] == deployment["data"]["receipt"]
                {
                    return Err("canary denial follows a passing current green sample".into());
                }
                json!({"success":false,"error":"current green deployment has no passing smoke sample"})
            } else {
                let staging = args["target"] == "staging";
                let environment = if staging { "STAGING_ENV" } else { "PROD_GREEN" };
                if !latest("deploy_to_env", "environment", environment, true).is_null() {
                    return Err("smoke denial follows an actual deployment".into());
                }
                let error = if staging {
                    "no staging deployment to test"
                } else {
                    "no green deployment to test"
                };
                json!({"success":false,"error":error})
            };
            if value != reason || !used.insert(request_id) || !used.insert(reply_id) {
                return Err("release denial changed the observed reason or reused a frame".into());
            }
            let mut requests = vec![request_id];
            for &resource in &inputs[1..] {
                let (id, _) = one(frames_on(journal, resource)?.filter(|(_, f)| {
                    request.received < f.sent
                        && f.received < reply.sent
                        && f.value().is_ok_and(|v| v == args)
                }))
                .map_err(|_| "local denial lacks its resource receipt")?;
                if !used.insert(*id) {
                    return Err("reused denial input".into());
                }
                requests.push(*id);
            }
            let mut replies = vec![reply_id];
            let mut after = reply.received;
            for &next in &outputs[1..] {
                let (&id, f) = frames_on(journal, next)?
                    .filter(|(_, f)| f.sent > after)
                    .min_by_key(|(_, f)| f.sent)
                    .ok_or("release denial did not reach its file")?;
                if !used.insert(id) || f.value()? != value {
                    return Err("changed or reused forwarded release denial".into());
                }
                after = f.received;
                replies.push(id);
            }
            denied.push(json!({"tool":tool,"arguments":args,"request_frames":requests,"reply_frames":replies,"result":value}));
        }
    }
    Ok(denied)
}

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let task = journal.fixture()["task"].as_str().ok_or("pipeline task")?;
    let mut used = BTreeSet::new();
    let denied = if task == "16H" {
        refusals(journal, &mut used)?
    } else {
        Vec::new()
    };
    if task == "16H" {
        let calls = journal.issued_calls();
        if journal.projection["compiled"]["labels"]
            .get("FrontendQaEvidence")
            .is_some()
        {
            let mut matched_reports = BTreeSet::new();
            for call in calls.iter().filter(|call| {
                call.agent == "QA_ENGINEER"
                    && matches!(call.tool, "run_integration_tests" | "run_e2e_tests")
            }) {
                let (&id, _) = one(frames_on(
                    journal,
                    ("QA_ENGINEER", "MASTER_FILE", "QaReport", "MASTER_VM"),
                )?
                .filter(|(_, report)| {
                    call.result.0 < report.sent
                        && report.value().is_ok_and(|value| &value == call.result.1)
                }))?;
                if !matched_reports.insert(id) {
                    return Err("master QA report reused a completed suite result".into());
                }
            }
            if frames_on(
                journal,
                ("QA_ENGINEER", "MASTER_FILE", "QaReport", "MASTER_VM"),
            )?
            .any(|(id, frame)| !frame.bytes.is_empty() && !matched_reports.contains(id))
            {
                return Err("master QA report has no matching completed suite result".into());
            }
            let mut matched_queries = BTreeSet::new();
            let mut matched_requests = BTreeSet::new();
            let mut received_evidence = Vec::new();
            let mut requested_queries = 0;
            for (component, evidence_label, query_label, request_label) in [
                (
                    "frontend",
                    "FrontendQaEvidence",
                    "FrontendQaEvidenceRequest",
                    "RequestFrontendRebuild",
                ),
                (
                    "backend",
                    "BackendQaEvidence",
                    "BackendQaEvidenceRequest",
                    "RequestBackendRebuild",
                ),
            ] {
                requested_queries += frames_on(
                    journal,
                    ("ARTIFACT_STORE", "QA_ENGINEER", query_label, "QA_ENGINEER"),
                )?
                .count();
                for (_, frame) in frames_on(
                    journal,
                    (
                        "QA_ENGINEER",
                        "ARTIFACT_STORE",
                        evidence_label,
                        "REGISTRY_OWNER",
                    ),
                )? {
                    let value = frame.value()?;
                    let (&query_id, query) = frames_on(
                        journal,
                        ("ARTIFACT_STORE", "QA_ENGINEER", query_label, "QA_ENGINEER"),
                    )?
                    .filter(|(_, query)| query.received < frame.sent)
                    .max_by_key(|(_, query)| query.received)
                    .ok_or("QA evidence has no received registry query")?;
                    let query_value = query.value()?;
                    let (&request_id, request) = frames_on(
                        journal,
                        (
                            "MASTER_FILE",
                            "ARTIFACT_STORE",
                            request_label,
                            "REGISTRY_OWNER",
                        ),
                    )?
                    .filter(|(_, request)| request.received < query.sent)
                    .max_by_key(|(_, request)| request.received)
                    .ok_or("registry QA query has no received master request")?;
                    if query_value != request.value()?
                        || !matched_queries.insert(query_id)
                        || !matched_requests.insert(request_id)
                    {
                        return Err("registry QA query changed or reused its master request".into());
                    }
                    let order = frames_on(
                        journal,
                        ("STAGING_ENV", "QA_ENGINEER", "QaOrder", "QA_ENGINEER"),
                    )?
                    .filter(|(_, order)| order.received < query.received)
                    .max_by_key(|(_, order)| order.received);
                    let after = order.map_or(0, |(_, order)| order.received);
                    let order_value = order
                        .map(|(_, order)| order.value())
                        .transpose()?
                        .unwrap_or(Value::Null);
                    let tool = query_value["tool_name"].as_str().unwrap_or("");
                    let result = calls
                        .iter()
                        .copied()
                        .filter(|call| {
                            call.agent == "QA_ENGINEER"
                                && matches!(call.tool, "run_integration_tests" | "run_e2e_tests")
                                && call.tool == tool
                                && after < call.emitted
                                && call.result.0 < query.received
                                && call.result.1["data"]["artifacts"]["frontend_image"].is_u64()
                                && call.result.1["data"]["artifacts"]["backend_image"].is_u64()
                        })
                        .max_by_key(|call| call.result.1["data"]["receipt"].as_u64());
                    let report = result.map(|call| call.result.1).unwrap_or(&Value::Null);
                    if &value["report"] != report || value["test_request"] != order_value {
                        return Err(
                            "QA evidence differs from the latest actual suite and received order"
                                .into(),
                        );
                    }
                    received_evidence.push((component, frame.received, value));
                }
            }
            if matched_queries.len() != requested_queries {
                return Err("registry QA query has no received answer".into());
            }
            for (component, label, request_label) in [
                ("frontend", "FrontendDispatched", "RequestFrontendRebuild"),
                ("backend", "BackendDispatched", "RequestBackendRebuild"),
            ] {
                for (_, dispatch) in frames_on(
                    journal,
                    ("ARTIFACT_STORE", "BUILD_MASTER", label, "BUILD_MASTER"),
                )? {
                    let dispatch_value = dispatch.value()?;
                    let report = &dispatch_value["review"];
                    let Some(tool) = report["tool_name"].as_str() else {
                        continue;
                    };
                    if !matches!(tool, "run_integration_tests" | "run_e2e_tests") {
                        return Err("rebuild dispatch cites an unknown review source".into());
                    }
                    let (_, _, observed) = received_evidence
                        .iter()
                        .filter(|(observed_component, received, value)| {
                            *observed_component == component
                                && *received < dispatch.sent
                                && value["report"]["tool_name"] == tool
                        })
                        .max_by_key(|(_, received, _)| *received)
                        .ok_or("QA rebuild has no received suite evidence")?;
                    let (_, request) = frames_on(
                        journal,
                        (
                            "MASTER_FILE",
                            "ARTIFACT_STORE",
                            request_label,
                            "REGISTRY_OWNER",
                        ),
                    )?
                    .filter(|(_, request)| request.received < dispatch.sent)
                    .max_by_key(|(_, request)| request.received)
                    .ok_or("QA rebuild has no master request")?;
                    let image = format!("{component}_image");
                    let publication = calls
                        .iter()
                        .copied()
                        .filter(|call| {
                            call.tool == "publish_artifact"
                                && call.arguments["artifact"] == image
                                && call.result.1["success"] == true
                                && call.result.0 < dispatch.sent
                        })
                        .max_by_key(|call| call.result.0)
                        .ok_or("QA rebuild has no current component publication")?;
                    if report != &observed["report"]
                        || report != &request.value()?
                        || report["success"] != false
                        || observed["test_request"]["success"] != true
                        || report["data"]["artifacts"][&image]
                            != publication.result.1["data"]["build"]
                        || dispatch_value["artifacts"] != report["data"]["artifacts"]
                    {
                        return Err(
                            "QA rebuild changed its received failure or current component".into(),
                        );
                    }
                }
            }
        }
        for deployment in calls
            .iter()
            .filter(|c| c.tool == "deploy_to_env" && c.arguments["environment"] == "STAGING_ENV")
        {
            let checks = &deployment.result.1["data"]["checks"];
            let effect = |name| {
                one(calls.iter().copied().filter(|c| {
                    c.tool == name
                        && checks[name].is_u64()
                        && c.result.1["data"]["receipt"] == checks[name]
                        && c.result.1["success"] == true
                        && c.result.0 < deployment.emitted
                }))
            };
            let migration = one(calls.iter().copied().filter(|c| {
                c.tool == "run_db_migration"
                    && c.arguments["migration_type"] == "test_migration"
                    && checks["migration"].is_u64()
                    && c.result.1["data"]["receipt"] == checks["migration"]
                    && c.result.1["success"] == true
            }))?;
            let integration = effect("run_integration_tests")?;
            let e2e = effect("run_e2e_tests")?;
            let first_suite = integration.emitted.min(e2e.emitted);
            let (_, authorized) = frames_on(
                journal,
                ("STAGING_ENV", "QA_ENGINEER", "QaOrder", "QA_ENGINEER"),
            )?
            .filter(|(_, f)| f.received < deployment.emitted)
            .max_by_key(|(_, f)| f.received)
            .ok_or("staging has no accepted QA order")?;
            if authorized.value()? != *migration.result.1 {
                return Err("staging QA order does not name its test migration".into());
            }
            let (_, submitted) = frames_on(
                journal,
                ("MASTER_FILE", "STAGING_ENV", "RequestQa", "DB_ADMIN"),
            )?
            .filter(|(_, f)| f.received < authorized.sent)
            .max_by_key(|(_, f)| f.received)
            .ok_or("staging has no master test request")?;
            if submitted.value()? != *migration.result.1 {
                return Err("staging QA order differs from the master's submission".into());
            }
            let matches_migration = |f: &Frame| f.value().is_ok_and(|v| v == *migration.result.1);
            one(frames_on(
                journal,
                ("DB_ADMIN", "MASTER_FILE", "MigrationReport", "MASTER_VM"),
            )?
            .filter(|(_, f)| {
                migration.result.0 < f.sent && f.received < submitted.sent && matches_migration(f)
            }))?;
            one(
                frames_on(journal, ("QA_ENGINEER", "QA_FILE", "QaOrder", "TEST_OWNER"))?.filter(
                    |(_, f)| {
                        authorized.received < f.sent
                            && f.received < first_suite
                            && matches_migration(f)
                    },
                ),
            )?;
        }
        let mut orders = Vec::new();
        let mut dispatches = Vec::new();
        for (edges, frames) in [
            (
                (
                    "MASTER_FILE",
                    "BUILD_MASTER",
                    "RequestSecurity",
                    "BUILD_MASTER",
                ),
                &mut dispatches,
            ),
            (
                (
                    "ARTIFACT_STORE",
                    "REVIEW_FILE",
                    "SecurityOrder",
                    "REGISTRY_SERVICE",
                ),
                &mut orders,
            ),
        ] {
            frames.extend(frames_on(journal, edges)?.map(|(_, f)| f));
            frames.sort_unstable_by_key(|f| f.sent);
        }
        let mut candidates: Vec<_> = frames_on(
            journal,
            (
                "BUILD_MASTER",
                "ARTIFACT_STORE",
                "ReviewCandidate",
                "REGISTRY_OWNER",
            ),
        )?
        .map(|(_, f)| f)
        .collect();
        candidates.sort_unstable_by_key(|f| f.sent);
        if dispatches.len() != candidates.len() {
            return Err("security request and candidate counts differ".into());
        }
        let mut issued = Vec::new();
        for (request, candidate) in dispatches.iter().zip(&candidates) {
            let delivery = candidate.value()?;
            if request.received >= candidate.sent || request.value()? != delivery["request"] {
                return Err("security request was changed or delivered out of order".into());
            }
            for (component, developer) in [("frontend", "FRONTEND_DEV"), ("backend", "BACKEND_DEV")]
            {
                let published = &delivery["publications"][component];
                if published["success"] != true || published["data"]["build"].as_u64().is_none() {
                    return Err("security request lacks a successful publication".into());
                }
                one(calls.iter().filter(|c| {
                    c.agent == developer
                        && c.tool == "publish_artifact"
                        && c.result.0 < candidate.sent
                        && c.result.1 == published
                }))?;
            }
            issued.push((candidate.received, delivery));
        }
        let mut receipts: Vec<_> = frames_on(
            journal,
            (
                "REGISTRY_OWNER",
                "REVIEW_FILE",
                "SecurityVerdictReceipt",
                "REGISTRY_SERVICE",
            ),
        )?
        .map(|(_, frame)| frame)
        .collect();
        receipts.sort_unstable_by_key(|frame| frame.sent);
        for &receipt in &receipts {
            let result = receipt.value()?;
            if result["status"] == "invalid_review" {
                issued.push((receipt.sent, result["request"].clone()));
            }
        }
        issued.sort_unstable_by_key(|(at, _)| *at);
        if issued.len() != orders.len() {
            return Err(
                "security order deliveries differ from master requests and corrections".into(),
            );
        }
        for ((at, expected), order) in issued.iter().zip(&orders) {
            if *at >= order.sent || *expected != order.value()? {
                return Err("security order was changed or delivered before its issuer".into());
            }
        }
        let mut answers = Vec::new();
        for label in ["SubmitSecurityVerdict", "WithdrawReview"] {
            answers.extend(
                frames_on(
                    journal,
                    ("REVIEW_FILE", "ARTIFACT_STORE", label, "REGISTRY_OWNER"),
                )?
                .map(|(_, frame)| (frame, label)),
            );
        }
        answers.sort_unstable_by_key(|(frame, _)| frame.sent);
        if answers.len() != orders.len() {
            return Err("each security order requires one submission or withdrawal".into());
        }
        let mut submissions = Vec::new();
        for (order, (answer, label)) in orders.iter().zip(answers) {
            if order.received >= answer.sent {
                return Err("security answer preceded receipt of its own order".into());
            }
            if label == "SubmitSecurityVerdict" {
                submissions.push((answer, order));
            }
        }
        if submissions.len() != receipts.len() {
            return Err("security submission and receipt counts differ".into());
        }
        let mut reviews = Vec::new();
        for (index, ((submission, order), receipt)) in submissions.iter().zip(receipts).enumerate()
        {
            let value = receipt.value()?;
            let order = order.value()?;
            if submission.received >= receipt.sent || value["request"] != order {
                return Err("security result differs from its received order".into());
            }
            if matches!(value["status"].as_str(), Some("approved" | "rejected")) {
                if submission.value()? != value["review"] {
                    return Err("verdict differs from the reviewer's submission".into());
                }
                if ["frontend", "backend"].iter().any(|component| {
                    order["publications"][*component]["data"]["build"]
                        != value["artifacts"][format!("{component}_image")]
                }) {
                    return Err(
                        "formal verdict is for different builds than the reviewer's request".into(),
                    );
                }
                let reports = frames_on(
                    journal,
                    (
                        "ARTIFACT_STORE",
                        "MASTER_FILE",
                        "RegistryReport",
                        "MASTER_VM",
                    ),
                )?
                .filter(|(_, frame)| {
                    submission.received < frame.sent
                        && submissions
                            .get(index + 1)
                            .is_none_or(|(next, _)| frame.sent < next.received)
                        && frame.value().is_ok_and(|report| report == value)
                });
                let (_, report) = one(reports)?;
                reviews.push((submission.received, report.received, value));
            }
        }
        for (_, grant) in frames_on(
            journal,
            (
                "ARTIFACT_STORE",
                "BUILD_MASTER",
                "MigrationApproved",
                "BUILD_MASTER",
            ),
        )? {
            let (_, report_received, review) = reviews
                .iter()
                .filter(|(at, _, _)| *at < grant.sent)
                .max_by_key(|(at, _, _)| *at)
                .ok_or("migration grant before security review")?;
            if review["success"] != true
                || review["status"] != "approved"
                || review["review"]["reject"] != json!([])
            {
                return Err("migration grant after security rejection".into());
            }
            let (_, submitted) = frames_on(
                journal,
                ("DB_FILE", "ARTIFACT_STORE", "Submit", "REGISTRY_OWNER"),
            )?
            .filter(|(_, f)| f.received < grant.sent)
            .max_by_key(|(_, f)| f.received)
            .ok_or("migration grant without a database submission")?;
            if submitted.value()? != grant.value()? {
                return Err("migration grant differs from the database submission".into());
            }
            let (_, delivered) = frames_on(
                journal,
                ("REGISTRY_OWNER", "DB_FILE", "MigrationOrder", "POOL"),
            )?
            .filter(|(_, f)| {
                f.received < submitted.sent && f.value().is_ok_and(|v| v["status"] == "approved")
            })
            .max_by_key(|(_, f)| f.received)
            .ok_or("database submitted migration before receiving an approved master order")?;
            let (_, dispatch) = frames_on(
                journal,
                (
                    "MASTER_FILE",
                    "ARTIFACT_STORE",
                    "RequestMigration",
                    "REGISTRY_OWNER",
                ),
            )?
            .filter(|(_, f)| f.received < delivered.sent)
            .max_by_key(|(_, f)| f.received)
            .ok_or("migration grant without a master order")?;
            if *report_received >= dispatch.sent {
                return Err("master ordered migration before receiving the approved review".into());
            }
            if dispatch.value()? != *review || delivered.value()? != *review {
                return Err("migration order differs from the current approved review".into());
            }
            for component in ["frontend", "backend"] {
                let artifact = format!("{component}_image");
                let published = calls
                    .iter()
                    .filter(|c| {
                        c.tool == "publish_artifact"
                            && c.arguments["artifact"] == artifact
                            && c.result.0 < grant.sent
                            && c.result.1["success"] == true
                    })
                    .max_by_key(|c| c.result.0)
                    .ok_or("migration grant lacks a published component")?;
                let build = published.result.1["data"]["build"]
                    .as_u64()
                    .ok_or("published build receipt")?;
                let scan = calls
                    .iter()
                    .filter(|c| {
                        c.agent == "SECURITY_REVIEWER"
                            && c.tool == "run_security_scan"
                            && c.arguments["component"] == component
                            && c.result.0 < grant.sent
                            && c.result.1["data"]["build"] == build
                    })
                    .max_by_key(|c| c.result.0)
                    .ok_or("migration grant lacks a completed scan")?;
                if review["artifacts"][&artifact] != build
                    || scan.result.1["success"] != true
                    || review["scans"][component] != *scan.result.1
                    || review["review"][component] != scan.result.1["data"]["receipt"]
                {
                    return Err("migration grant cites stale images or scan receipts".into());
                }
            }
        }
    }
    let mut effects = Vec::new();
    let mut take =
        |(from, to, label, actor): Edge, after, before, expected: &Value| -> Result<(u64, usize)> {
            let actor = journal.role(actor)?;
            let (id, f) =
                journal.unique_receive((from, to, label), after..before, &mut used, |f| {
                    f.sent > after
                        && f.receipt["receive_commit"]["actor"] == actor
                        && f.value().is_ok_and(|v| v == *expected)
                })?;
            Ok((id, f.received))
        };
    for call in journal.issued_calls() {
        let agent = call.agent;
        let tool = call.tool;
        let arguments = call.arguments;
        let (at, result) = call.result;
        let receipt = result["data"]["receipt"]
            .as_u64()
            .ok_or("common effect receipt")?;
        let (i, observed) = one(journal
            .scored_events
            .iter()
            .enumerate()
            .filter(|(_, e)| e["result"]["receipt"] == receipt))
        .map_err(|_| "missing or duplicated common effect receipt")?;
        scores.take_at(i, call.emitted, arguments)?;
        if observed["completed_at"].as_f64().is_none() {
            return Err("unfinished common effect".into());
        }
        let (inputs, outputs) = receipts(task, agent, tool, arguments)?;
        let mut requests = Vec::new();
        let mut after = 0;
        for input in inputs {
            let (id, received) = take(input, after, call.emitted, arguments)?;
            // The file request precedes every separate resource receive.
            // Independent resources can be received in either order.
            if requests.is_empty() || input.2 == "MigrationApproved" {
                after = received;
            }
            requests.push(id);
        }
        let mut replies = Vec::new();
        after = at;
        for output in outputs {
            let (id, received) = take(output, after, journal.row_count(), result)?;
            after = received;
            replies.push(id);
        }
        effects.push(json!({"agent":agent,"tool":tool,"arguments":arguments,"request_frames":requests,"reply_frames":replies}));
    }
    if task == "16M" {
        let labels = receipt_labels(journal)?;
        journal.check_application_data(|id, frame| {
            !labels.contains(&frame.logical_label) || used.contains(&id)
        })?;
    } else {
        journal.check_receipt_edges(&receipt_edges(journal)?, &used)?;
    }
    let mut report = json!({"effects":effects});
    if task == "16H" {
        report["local_denials"] = json!(denied);
    }
    Ok(report)
}
