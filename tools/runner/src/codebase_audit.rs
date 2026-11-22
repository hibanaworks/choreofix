//! EPF source conformance and actual data/effect/result correspondence.
//! Observations are consumed once; no holder, phase or workflow is replayed.
use crate::{
    evidence::{Result, save},
    journal::{
        Call, Journal, ScoreMatches, one,
        submission::{self, EffectFrames},
    },
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn prior<'a>(calls: &'a BTreeMap<u64, Call>, call: &Call, tool: &str) -> Result<&'a Value> {
    let earlier = calls
        .values()
        .filter(|p| p.agent == call.agent && p.tool == tool && p.result.0 < call.emitted)
        .max_by_key(|p| p.result.0)
        .ok_or("missing actual completed input")?;
    Ok(earlier.result.1)
}
pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let fixture = journal.fixture();
    let task = fixture["task"].as_str().ok_or("codebase task")?;
    let actors = journal.participants;
    let participants = actors.len();
    let compiled = &artifact["compiled"];
    if compiled["session"] != 20
        || compiled["participants"]
            .as_object()
            .is_none_or(|p| p.len() != participants)
    {
        return Err("codebase participant or session differs".into());
    }
    let mut receipts = EffectFrames::new(journal);
    let mut seen = BTreeSet::new();
    let mut latest_tests = BTreeMap::new();
    let mut commits = Vec::new();
    let mut expected_returns = BTreeMap::<u64, usize>::new();
    let members = compiled["participants"].as_object().ok_or("participants")?;
    let mut decisions = Vec::new();
    for (at, record) in journal.resolver_decisions()? {
        let [actor, result] = record.causal_key().to_be_bytes();
        let resolver = record.arg1() as u16;
        if members
            .values()
            .any(|p| p["role"] == actor && p["resolver"] == resolver)
        {
            if record.arg0() != 20 {
                return Err("resolver session differs".into());
            }
            decisions.push((at, u64::from(actor), u64::from(resolver), result));
        }
    }
    let mut used_decisions = BTreeSet::new();
    for call in journal.calls.values() {
        let agent = call.agent;
        let actor = one(actors.iter().filter(|a| a["agent"] == agent))?;
        let declared = &compiled["participants"][agent];
        let role = declared["role"].as_u64().ok_or("native role")?;
        let file = declared["file"].as_u64().ok_or("file role")?;
        let tool = call.tool;
        let args = call.arguments;
        let assigned = one(actor["calls"]
            .as_array()
            .ok_or("assignments")?
            .iter()
            .filter(|a| a["tool"] == tool))?;
        let args_match = if tool == "commit_changes" {
            submission::resource_names(args, "modules")?
                == submission::resource_names(&assigned["arguments"], "modules")?
        } else {
            *args == assigned["arguments"]
        };
        if !args_match
            || (!seen.insert((agent, tool)) && (task != "1H" || tool == "design_feature"))
        {
            return Err("wrong or duplicate assigned work".into());
        }
        let (result_at, result) = call.result;
        if result["data"]["agent"] != agent
            || !result["success"].is_boolean()
            || (tool != "run_local_tests" && result["success"] != true)
        {
            return Err("actual codebase result differs".into());
        }
        let (request_label, reply_label) = match tool {
            "design_feature" => (1, 5),
            "implement_code" => (2, 6),
            "commit_changes" => (3, 7),
            "run_local_tests" => (4, 8),
            _ => return Err("unknown effect".into()),
        };
        let (bindings, resources) =
            submission::bindings(compiled, &actor["modules"], &declared["resources"])?;
        if tool != "commit_changes" {
            receipts.request((file, role, request_label), None, call)?;
        } else if task == "1H" {
            let [(first, primary), (_, secondary)] =
                submission::services(journal, bindings, (role, request_label))?;
            let inbox = |binding: &Value| {
                binding["requests"]
                    .as_u64()
                    .ok_or("module request endpoint")
            };
            let submitted = receipts.request((file, inbox(primary)?, role), None, call)?;
            receipts.request((first, inbox(secondary)?, file), Some(submitted), call)?;
            receipts.request((first, role, request_label), Some(submitted), call)?;
        } else {
            let inbox = compiled["submissions"]
                .as_u64()
                .ok_or("repository requests")?;
            let repo = compiled["repository"].as_u64().ok_or("repository")?;
            let services = (task == "1M")
                .then(|| submission::services(journal, bindings, (role, request_label)))
                .transpose()?
                .map(|pair| pair.map(|(id, _)| id));
            receipts.submitted_request(
                (file, role, request_label),
                (inbox, repo),
                services,
                call,
            )?;
        }
        let reply_at = receipts.reply((role, file, reply_label), call)?;
        match tool {
            "design_feature" => {
                if result["data"]["feature"] != args["feature_name"]
                    || !result["data"]["artifact"]["id"].is_string()
                    || !result["data"]["artifact"]["content"].is_string()
                {
                    return Err("missing actual design".into());
                }
            }
            "implement_code" => {
                let design = prior(&journal.calls, call, "design_feature")?;
                if result["data"]["feature"] != args["feature_name"]
                    || result["data"]["artifact"]["design"] != design["data"]["artifact"]
                {
                    return Err("implementation lacks its actual design".into());
                }
                let negative = journal
                    .calls
                    .values()
                    .filter(|p| {
                        p.agent == agent
                            && p.tool == "run_local_tests"
                            && p.result.0 < call.emitted
                            && p.result.1["data"]["status"] == "tests_failed"
                    })
                    .max_by_key(|p| p.result.0);
                let repair = if let Some(negative) = negative {
                    let value = negative.result.1;
                    json!({"test_id":value["data"]["test_id"],"tested_commit":value["data"]["input_snapshot"]["id"],"diagnostic":value["data"]["diagnostic"]})
                } else {
                    Value::Null
                };
                if result["data"]["artifact"]["repair"] != repair {
                    return Err("repair lacks its actual negative test input".into());
                }
            }
            "commit_changes" => {
                let source = prior(&journal.calls, call, "implement_code")?;
                if result["data"]["artifact"]["source"] != source["data"]["artifact"]
                    || result["data"]["feature"] != source["data"]["feature"]
                {
                    return Err("commit lacks its actual implementation".into());
                }
                receipts.resource_effect(resources, role, call)?;
                for resource in resources {
                    *expected_returns.entry(resource).or_default() += 1;
                }
                commits.push((resources, call));
            }
            "run_local_tests" => {
                let committed = prior(&journal.calls, call, "commit_changes")?;
                if result["data"]["feature"] != args["feature_name"]
                    || result["data"]["input_snapshot"] != committed["data"]["artifact"]
                    || !result["data"]["test_id"].is_string()
                {
                    return Err("test lacks its actual committed source".into());
                }
                latest_tests.insert(agent, result["success"] == true);
                if task == "1H" {
                    let resolver = declared["resolver"]
                        .as_u64()
                        .ok_or("compiled test resolver")?;
                    let mut matched = 0;
                    for (id, &(at, actor, check, decision)) in decisions.iter().enumerate() {
                        if actor == role && check == resolver && result_at < at && at < reply_at {
                            if decision != u8::from(result["success"] != true)
                                || !used_decisions.insert(id)
                            {
                                return Err(
                                    "actual test verdict differs from resolver decision".into()
                                );
                            }
                            matched += 1;
                        }
                    }
                    if matched == 0 {
                        return Err("test result lacks its actual resolver decision".into());
                    }
                }
            }
            _ => unreachable!(),
        }
        score_matches.take(call.emitted, args)?;
    }
    let passed = latest_tests.len() == participants && latest_tests.values().all(|v| *v);
    if seen.len() != 4 * participants
        || latest_tests.len() != participants
        || journal.simulator_complete != passed
        || used_decisions.len() != decisions.len()
    {
        return Err("incomplete original work or invalid score/decision evidence".into());
    }
    if task == "1H" {
        for actor in actors {
            let declaration =
                &compiled["participants"][actor["agent"].as_str().ok_or("developer")?];
            let file = declaration["file"].as_u64().ok_or("file")?;

            let last_test = journal
                .calls
                .values()
                .filter(|call| call.agent == actor["agent"] && call.tool == "run_local_tests")
                .map(|call| call.result.0)
                .max()
                .ok_or("final test")?;
            for module in actor["modules"].as_array().ok_or("modules")? {
                let binding = &compiled["resources"][module.as_str().ok_or("module")?];
                let service = binding["service"].as_u64().ok_or("module service")?;
                let inbox = binding["requests"].as_u64().ok_or("module requests")?;
                receipts.take((file, inbox, service), |f| {
                    f.sent > last_test && f.bytes == [0; 4]
                })?;
            }
        }
    }
    receipts.finish(journal)?;
    let mut returned = 0;
    for (name, binding) in compiled["resources"].as_object().ok_or("resources")? {
        let role = binding["role"].as_u64().ok_or("resource role")?;
        let count = journal
            .frames
            .values()
            .filter(|f| {
                f.target == binding["service"]
                    && f.payload.endpoint_role().map(u64::from) == Some(role)
            })
            .count();
        if Some(&count) != expected_returns.get(&role) {
            return Err(format!("missing actual module returns: {name}").into());
        }
        returned += count;
    }
    let maximum = crate::journal::exclusive_use(&commits)?.peak;
    Ok(
        json!({"status":"passed","task":task,"kind":"direct_file_module_requests_and_actual_source","scored_benchmark":false,"participants":participants,"domain_calls":journal.calls.len(),"actual_resource_endpoint_requests":returned,"actual_resource_endpoint_returns":returned,"max_disjoint_commits":maximum,"actual_test_resolver_decisions":used_decisions.len(),"simulator_complete":journal.simulator_complete,"violations":0,"guest_exits":participants,"dynamic_protocol":dynamic}),
    )
}

pub fn check_mutants(path: &Path, output: &Path) -> Result<Value> {
    let evidence = crate::journal::Evidence::open(path)?;
    let task = evidence.projection["compiled"]["task"]
        .as_str()
        .filter(|task| matches!(*task, "1E" | "1M" | "1H"))
        .ok_or("expected a codebase projection")?;
    evidence.audit_with(task, |journal, audit| {
        let rows = &evidence.rows;
        let projection = journal.projection;
        fs::create_dir(output)?;
        save(&output.join("audit.json"), &audit)?;
        let mut rejected = journal.receipt_mutants()?;
        let resolver_ids = projection["compiled"]["participants"]
            .as_object()
            .ok_or("participants")?
            .values()
            .filter_map(|p| p["resolver"].as_u64())
            .collect::<BTreeSet<_>>();
        for kind in [
            "wrong_effect_arguments",
            "wrong_effect_result",
            "false_score",
            "wrong_test_decision",
        ] {
            let mut changed = rows.clone();
            let mut changed_at = None;
            for (index, row) in changed.iter_mut().enumerate() {
                let runtime_record = row["direction"] == "runtime";
                let message = &mut row["message"];
                match kind {
                    "wrong_effect_arguments" if runtime_record && message["type"] == "execute" => {
                        message["arguments"] = json!({"feature_name":"unadmitted_feature"});
                        changed_at = Some(index);
                    }
                    "wrong_effect_result" if message["type"] == "simulator_result" => {
                        message["result"]["data"] = json!({"forged":true});
                        changed_at = Some(index);
                    }
                    "false_score" if message["type"] == "score" => {
                        message["complete"] =
                            json!(!message["complete"].as_bool().ok_or("original score")?);
                        changed_at = Some(index);
                    }
                    "wrong_test_decision" if message["type"] == "protocol_capture" => {
                        if let Some(record) = message["records"]
                            .as_array_mut()
                            .ok_or("capture records")?
                            .iter_mut()
                            .find(|r| {
                                r[1] == hibana::runtime::tap::RESOLVER_AUDIT
                                    && r[4]
                                        .as_u64()
                                        .is_some_and(|v| resolver_ids.contains(&(v & 65535)))
                            })
                        {
                            record[2] = json!(record[2].as_u64().ok_or("decision result")? ^ 1);
                            changed_at = Some(index);
                        }
                    }
                    _ => {}
                }
                if changed_at.is_some() {
                    break;
                }
            }
            let Some(index) = changed_at else {
                if kind == "wrong_test_decision" && projection["compiled"]["task"] != "1H" {
                    continue;
                }
                return Err(format!("no input for record mutation {kind}").into());
            };
            let error = journal.check_changed_rows(&changed)
                .err()
                .ok_or_else(|| format!("accepted record mutation {kind}"))?;
            rejected
                .push(json!({"kind":kind,"record":index,"rejected":true,"error":error.to_string()}));
        }
        let result =
            json!({"status":"passed","record_mutations_rejected":rejected.len(),"mutations":rejected});
        save(&output.join("summary.json"), &result)?;
        Ok(result)
    })
}
