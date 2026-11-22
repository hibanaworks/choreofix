//! Offline actual-data/receipt correspondence; EPF alone interprets the source.
use crate::evidence::{Result, save};
use crate::journal::{
    Journal,
    ReceiptTime::{ReceivedBefore, SentAfter},
    ScoreMatches,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];
    let agents = ["BUILDER_A", "BUILDER_B", "BUILDER_C"];
    let modules = ["module_a", "module_b", "module_c"];

    let name =
        |group: &str, key: &str| crate::projection::named_id(&compiled[group], key).map(u64::from);
    let role = |key: &str| name("roles", key);
    let label = |key: &str| name("labels", key).map(|v| v as u8);
    let compiler = role("COMPILER")?;
    let service = role("TEST_SERVICE")?;
    let tester = role("TEST_RUNNER")?;
    let integrator = role("INTEGRATOR")?;
    let resource_names = [
        ["CORE_LIB", "CONFIG"],
        ["CORE_LIB", "DATA_MODELS"],
        ["CONFIG", "DATA_MODELS"],
    ];
    let request_names = [
        ["CompileCore", "CompileConfig"],
        ["CompileCore", "CompileModels"],
        ["CompileConfig", "CompileModels"],
    ];
    let reply_names = [
        ["CoreBuilt", "ConfigBuilt"],
        ["CoreBuilt", "ModelsBuilt"],
        ["ConfigBuilt", "ModelsBuilt"],
    ];
    let Journal {
        frames,
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.is_empty() || !simulator_complete {
        return Err("incomplete cascading build execution".into());
    }
    let mut used = BTreeSet::new();
    let mut file_requests = 0;
    let ordered = journal.issued_calls();
    let mut objects = BTreeMap::<String, Value>::new();
    let mut object_ids = BTreeSet::new();
    let mut tested_objects = BTreeSet::new();
    let mut receipts = BTreeSet::new();
    let mut compile_history = Vec::<(usize, usize, Value)>::new();
    let mut test_history = Vec::<(usize, usize, Value)>::new();
    let mut links = Vec::new();
    for call in &ordered {
        let agent = call.agent;
        let tool = call.tool;
        let args = call.arguments;
        let (at, result) = call.result;
        score_matches.take(call.emitted, args)?;
        if args.as_object().is_none_or(|fields| fields.len() != 1)
            || result["data"]["agent"] != agent
        {
            return Err("build effect arguments or actual result differ".into());
        }
        let (source, target, request, file_role, index) = match (agent, tool) {
            ("BUILDER_A", "compile_module") => {
                (role(agent)?, compiler, "CompileA", "A_FILE", Some(0))
            }
            ("BUILDER_B", "compile_module") => {
                (role(agent)?, compiler, "CompileB", "B_FILE", Some(1))
            }
            ("BUILDER_C", "compile_module") => {
                (role(agent)?, compiler, "CompileC", "C_FILE", Some(2))
            }
            ("TEST_RUNNER", "run_build_tests") => {
                let index = modules
                    .iter()
                    .position(|module| {
                        args["module_name"]
                            .as_str()
                            .is_some_and(|s| s.trim().to_lowercase().replace(' ', "_") == *module)
                    })
                    .ok_or("unassigned test module")?;
                (
                    tester,
                    service,
                    ["TestA", "TestB", "TestC"][index],
                    "TESTER_FILE",
                    Some(index),
                )
            }
            ("INTEGRATOR", "link_modules") => {
                (integrator, compiler, "Link", "INTEGRATOR_FILE", None)
            }
            _ => return Err("unassigned cascading build effect".into()),
        };
        let request_label = label(request)?;
        let (id, admitted) = frames
            .iter()
            .filter(|(_, f)| {
                f.direction(source, target)
                    && f.logical_label == request_label
                    && f.received < call.emitted
            })
            .max_by_key(|(_, f)| f.received)
            .ok_or("effect has no actual admitted request")?;
        if !used.insert(*id) {
            return Err("effect reuses an earlier admitted request".into());
        }
        let file = role(file_role)?;
        let (file_request, file_reply) = match tool {
            "compile_module" => (
                ["CompileFileA", "CompileFileB", "CompileFileC"][index.ok_or("compile index")?],
                "FileCompiled",
            ),
            "run_build_tests" => (
                ["TestFileA", "TestFileB", "TestFileC"][index.ok_or("test index")?],
                "FileTested",
            ),
            "link_modules" => ("LinkFile", "FileLinked"),
            _ => return Err("unknown actual file operation".into()),
        };
        let request_label = label(file_request)?;
        ReceivedBefore(admitted.sent).check_remaining(
            journal.edge(file, source, request_label),
            &mut used,
            args,
        )?;
        file_requests += 1;
        let reply_label = label(file_reply)?;
        SentAfter(at).check_remaining(
            journal.edge(source, file, reply_label),
            &mut used,
            result,
        )?;
        let admitted_value = admitted.value()?;
        if tool == "compile_module" {
            let index = index.ok_or("compile module index")?;
            let supplied = args["module_name"]
                .as_str()
                .ok_or("compile argument")?
                .trim()
                .to_lowercase()
                .replace(' ', "_");
            if supplied != modules[index]
                || admitted_value != *args
                || result["success"] != true
                || result["data"]["module"] != modules[index]
                || result["data"]["status"] != "compiled"
            {
                return Err("compile names a different actual module".into());
            }
            let object = &result["data"]["object"];
            let bytes = object["bytes"].as_str().ok_or("actual object bytes")?;
            let content: Value = serde_json::from_str(bytes)?;
            if object["builder"] != agent
                || object["module"] != modules[index]
                || object["inputs"].as_object().is_none_or(|inputs| {
                    inputs.len() != 2
                        || resource_names[index]
                            .iter()
                            .any(|name| !inputs.contains_key(*name))
                })
                || content != json!({"module":modules[index],"inputs":object["inputs"]})
                || object["content_sha256"] != format!("{:x}", Sha256::digest(bytes.as_bytes()))
                || !object_ids.insert(object["id"].as_str().ok_or("object occurrence")?.to_owned())
            {
                return Err("actual object input, occurrence or bytes differ".into());
            }
            for pair in 0..2 {
                let resource = role(resource_names[index][pair])?;
                let request_label = label(request_names[index][pair])?;
                ReceivedBefore(call.emitted).check(
                    journal.edge(resource, compiler, request_label),
                    &mut used,
                    args,
                )?;
                let reply_label = label(reply_names[index][pair])?;
                SentAfter(at).check(
                    journal.edge(compiler, resource, reply_label),
                    &mut used,
                    result,
                )?;
            }
            let report_label = label(["TestObjectA", "TestObjectB", "TestObjectC"][index])?;
            SentAfter(at).check(
                journal.edge(compiler, tester, report_label),
                &mut used,
                result,
            )?;
            if result["data"]["artifacts_modified"] == true {
                for (other, target_name) in agents
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
                {
                    let target = role(target_name)?;
                    let update_label = label(["UpdateA", "UpdateB", "UpdateC"][other])?;
                    SentAfter(at).check(
                        journal.edge(compiler, target, update_label),
                        &mut used,
                        result,
                    )?;
                }
            }
            objects.insert(modules[index].into(), object.clone());
            compile_history.push((at, index, result.clone()));
        } else if tool == "run_build_tests" {
            let index = index.ok_or("test module index")?;
            let object = objects
                .get(modules[index])
                .ok_or("test before actual build")?;
            if admitted_value != json!({"arguments":args,"object":object})
                || result["data"]["module"] != modules[index]
                || !result["success"].is_boolean()
                || result["data"]["input_object"] != *object
                || !tested_objects
                    .insert(object["id"].as_str().ok_or("tested object ID")?.to_owned())
                || !receipts.insert(
                    result["data"]["receipt"]
                        .as_str()
                        .ok_or("actual test receipt")?
                        .to_owned(),
                )
            {
                return Err("test does not consume its fresh actual submitted object".into());
            }
            for (target, reply) in [(tester, "Tested"), (role(agents[index])?, "Feedback")] {
                let reply_label = label(reply)?;
                SentAfter(at).check(
                    journal.edge(service, target, reply_label),
                    &mut used,
                    result,
                )?;
            }
            test_history.push((at, index, result.clone()));
        } else {
            if admitted_value != *args || result["success"] != true {
                return Err("link input altered".into());
            }
            let mut names = args["modules"]
                .as_str()
                .ok_or("linked modules")?
                .split(',')
                .map(|name| name.trim().to_lowercase().replace(' ', "_"))
                .collect::<Vec<_>>();
            names.sort_unstable();
            if names != modules || objects.len() != 3 {
                return Err("link lacks all actual current modules".into());
            }
            let mut checks = BTreeMap::new();
            for (index, module) in modules.iter().enumerate() {
                let test = test_history
                    .iter()
                    .rev()
                    .find(|(_, i, _)| *i == index)
                    .ok_or("link before actual test")?;
                if test.2["success"] != true || test.2["data"]["input_object"] != objects[*module] {
                    return Err("link reuses an obsolete or negative test".into());
                }
                checks.insert(
                    *module,
                    json!({"run_build_tests":test.2["data"]["receipt"]}),
                );
                for resource in resource_names[index] {
                    for other in objects
                        .values()
                        .filter(|obj| obj["inputs"].get(resource).is_some())
                    {
                        if other["inputs"][resource] != objects[*module]["inputs"][resource] {
                            return Err(
                                "linked objects disagree about current shared inputs".into()
                            );
                        }
                    }
                }
            }
            let inputs = json!(objects);
            let bytes = result["data"]["binary"]["bytes"]
                .as_str()
                .ok_or("actual linked binary bytes")?;
            if result["data"]["status"] != "linked"
                || result["data"]["issues"] != json!([])
                || result["data"]["inputs"] != inputs
                || result["data"]["checks"] != json!(checks)
                || serde_json::from_str::<Value>(bytes)? != inputs
            {
                return Err("linked binary differs from the actual current checked objects".into());
            }
            let linked_label = label("Linked")?;
            let linked = SentAfter(at).check(
                journal.edge(compiler, integrator, linked_label),
                &mut used,
                result,
            )?;
            for (target, reply) in [
                (role(agents[0])?, "FinishedA"),
                (role(agents[1])?, "FinishedB"),
                (role(agents[2])?, "FinishedC"),
                (tester, "FinishedTester"),
                (service, "FinishedService"),
            ] {
                let reply_label = label(reply)?;
                SentAfter(linked.received).check(
                    journal.edge(integrator, target, reply_label),
                    &mut used,
                    result,
                )?;
            }
            links.push(call);
        }
    }
    if links.len() != 1
        || ordered
            .last()
            .is_none_or(|last| last.tool != "link_modules")
    {
        return Err("extra or missing actual build/test/link effect".into());
    }
    let snapshot = |before: usize| -> Result<(Vec<Value>, Vec<Value>)> {
        let mut objects = Vec::new();
        let mut tests = Vec::new();
        for index in 0..3 {
            objects.push(
                compile_history
                    .iter()
                    .rev()
                    .find(|(at, i, _)| *at < before && *i == index)
                    .ok_or("candidate before actual build")?
                    .2["data"]["object"]
                    .clone(),
            );
            tests.push(
                test_history
                    .iter()
                    .rev()
                    .find(|(at, i, _)| *at < before && *i == index)
                    .ok_or("candidate before actual test")?
                    .2
                    .clone(),
            );
        }
        Ok((objects, tests))
    };
    for (recipient, name) in [
        (compiler, "AllForCompiler"),
        (integrator, "AllForIntegrator"),
    ] {
        let aggregate_label = label(name)?;
        let aggregates: Vec<_> = frames
            .iter()
            .filter(|(_, f)| f.direction(service, recipient) && f.logical_label == aggregate_label)
            .collect();
        if aggregates.len()
            != test_history
                .len()
                .checked_sub(2)
                .ok_or("initial test bundle missing")?
        {
            return Err("missing or extra test receipt bundle".into());
        }
        for (id, frame) in aggregates {
            let (_, tests) = snapshot(frame.sent)?;
            if frame.value()? != json!(tests) || !used.insert(*id) {
                return Err("aggregate reuses or changes actual tests".into());
            }
        }
    }
    let integrator_file = role("INTEGRATOR_FILE")?;
    let file_repair = label("FileRepair")?;
    let file_ready = label("FileReady")?;
    let choose_repair = label("ChooseRepair")?;
    let repair_label = label("RepairCandidate")?;
    let ready_label = label("ReadyCandidate")?;
    let mut ready = Vec::new();
    for (id, frame) in frames.iter().filter(|(_, f)| {
        f.direction(compiler, integrator) && [repair_label, ready_label].contains(&f.logical_label)
    }) {
        let (objects, tests) = snapshot(frame.sent)?;
        let value = frame.value()?;
        let current = |index: usize| {
            tests[index]["success"] == true
                && tests[index]["data"]["input_object"] == objects[index]
                && objects[index]["inputs"].as_object().is_some_and(|inputs| {
                    inputs.iter().all(|(resource, value)| {
                        compile_history
                            .iter()
                            .filter(|(at, _, result)| {
                                *at < frame.sent
                                    && result["data"]["object"]["inputs"].get(resource).is_some()
                            })
                            .max_by_key(|(at, _, _)| *at)
                            .is_some_and(|(_, _, latest)| {
                                latest["data"]["object"]["inputs"][resource] == *value
                            })
                    })
                })
        };
        let mut expected = json!({"objects":objects});
        if frame.logical_label == ready_label {
            if (0..3).any(|index| !current(index)) {
                return Err("ready candidate has stale or failed actual checks".into());
            }
            expected["success"] = json!(true);
            ready.push(frame);
        }
        if value != expected || !used.insert(*id) {
            return Err("candidate differs from actual object/test occurrences".into());
        }
        if frame.logical_label == repair_label {
            let next = compile_history
                .iter()
                .filter(|(at, _, _)| *at > frame.received)
                .min_by_key(|(at, _, _)| *at)
                .ok_or("repair without another actual build")?;
            let index = next.1;
            if current(index) {
                return Err("repair requests an already current checked object".into());
            }
            let eligible: Vec<_> = (0..3)
                .filter(|&i| !current(i))
                .map(|i| modules[i])
                .collect();
            let mut expected_notice = json!({"objects":objects, "tests":tests});
            expected_notice["success"] = json!(false);
            expected_notice["rebuild"] = json!(eligible);
            let mut offers = frames
                .iter()
                .filter(|(_, item)| {
                    item.sent > frame.sent
                        && item.sent < next.0
                        && item.direction(integrator, integrator_file)
                        && item.logical_label == file_repair
                })
                .collect::<Vec<_>>();
            offers.sort_by_key(|(_, item)| item.sent);
            let mut choices = frames
                .iter()
                .filter(|(_, item)| {
                    item.sent > frame.sent
                        && item.sent < next.0
                        && item.direction(integrator_file, integrator)
                        && item.logical_label == choose_repair
                })
                .collect::<Vec<_>>();
            choices.sort_by_key(|(_, item)| item.sent);
            if offers.is_empty() || offers.len() != choices.len() {
                return Err("missing candidate read or shell repair choice".into());
            }
            let attempts = offers.len();
            let mut previous = frame.received;
            for (attempt, ((offer_id, offer), (choice_id, choice))) in
                offers.into_iter().zip(choices).enumerate()
            {
                if offer.value()? != expected_notice
                    || offer.sent <= previous
                    || choice.sent <= offer.received
                    || !used.insert(*offer_id)
                    || !used.insert(*choice_id)
                {
                    return Err(
                        "repair choice differs from the offered candidate or its occurrence".into(),
                    );
                }
                previous = choice.received;
                let requested = std::str::from_utf8(&choice.bytes).ok().map(str::trim);
                if attempt + 1 == attempts {
                    if requested != Some(modules[index]) {
                        return Err(
                            "actual rebuild differs from the integrator shell choice".into()
                        );
                    }
                } else if requested.is_some_and(|name| eligible.contains(&name)) {
                    return Err("an eligible shell repair choice was discarded".into());
                } else {
                    expected_notice["error"] = json!("choose a module listed in rebuild");
                }
            }
            let request =
                json!({"module":modules[index],"object":objects[index],"test":tests[index]});
            let directives = match index {
                0 => [
                    (role(agents[0])?, "RetryA"),
                    (compiler, "RetryAForCompiler"),
                    (role(agents[1])?, "RetryAToB"),
                    (role(agents[2])?, "RetryAToC"),
                ],
                1 => [
                    (role(agents[1])?, "RetryB"),
                    (compiler, "RetryBForCompiler"),
                    (role(agents[0])?, "RetryBToA"),
                    (role(agents[2])?, "RetryBToC"),
                ],
                _ => [
                    (role(agents[2])?, "RetryC"),
                    (compiler, "RetryCForCompiler"),
                    (role(agents[0])?, "RetryCToA"),
                    (role(agents[1])?, "RetryCToB"),
                ],
            };
            for (target, name) in directives {
                let selected_label = label(name)?;
                SentAfter(previous).check(
                    journal
                        .edge(integrator, target, selected_label)
                        .filter(|(_, frame)| frame.sent < next.0),
                    &mut used,
                    &request,
                )?;
            }
        }
    }
    if ready.len() != 1 {
        return Err("ready candidate missing or duplicated".into());
    }
    let ready = ready[0];
    let (objects, tests) = snapshot(ready.sent)?;
    let proof = json!({"success":true,"objects":objects,"tests":tests});
    let file_link = label("LinkFile")?;
    let candidates = frames
        .iter()
        .filter(|(_, frame)| {
            frame.direction(integrator, integrator_file)
                && frame.logical_label == file_ready
                && frame.sent > ready.sent
        })
        .collect::<Vec<_>>();
    let (id, candidate) = *candidates.first().ok_or("actual candidate file missing")?;
    let request = frames
        .values()
        .find(|frame| {
            frame.direction(integrator_file, integrator) && frame.logical_label == file_link
        })
        .ok_or("link file input missing")?;
    if candidates.len() != 1
        || candidate.value()? != proof
        || candidate.sent <= ready.received
        || candidate.received >= request.sent
        || !used.insert(*id)
    {
        return Err(
            "candidate file differs from the actual checked data or request occurrence".into(),
        );
    }

    let finish_label = label("FinishChecks")?;
    let (id, finish) = frames
        .iter()
        .find(|(_, f)| f.direction(integrator, compiler) && f.logical_label == finish_label)
        .ok_or("final actual checks missing")?;
    if finish.value()? != proof || finish.sent <= ready.received || !used.insert(*id) {
        return Err("final checks changed the actual ready candidate".into());
    }
    for (resource, name) in [
        ("CORE_LIB", "FrozenCore"),
        ("CONFIG", "FrozenConfig"),
        ("DATA_MODELS", "FrozenModels"),
    ] {
        let frozen_label = label(name)?;
        let candidates = frames
            .iter()
            .filter(|(_, f)| f.direction(compiler, integrator) && f.logical_label == frozen_label)
            .collect::<Vec<_>>();
        if candidates.len() != 1
            || candidates[0].1.payload.endpoint_role().map(u64::from) != Some(role(resource)?)
            || candidates[0].1.sent <= finish.received
            || candidates[0].1.received >= links[0].emitted
        {
            return Err("link begins before actual editing Endpoint return".into());
        }
    }
    let update = label("FileUpdated")?;
    let feedback = label("FileFeedback")?;
    let reconsidered = label("FileReconsidered")?;
    let finished = label("FileFinished")?;
    let object_notice = label("ObjectForTesting")?;
    let builder_roles = agents
        .iter()
        .map(|agent| role(agent))
        .collect::<Result<Vec<_>>>()?;
    let notice_inputs = [
        "UpdateA",
        "UpdateB",
        "UpdateC",
        "Feedback",
        "RetryA",
        "RetryB",
        "RetryC",
        "RetryAToB",
        "RetryAToC",
        "RetryBToA",
        "RetryBToC",
        "RetryCToA",
        "RetryCToB",
        "FinishedA",
        "FinishedB",
        "FinishedC",
    ]
    .into_iter()
    .map(label)
    .collect::<Result<BTreeSet<_>>>()?;
    let object_inputs = [
        "TestObjectA",
        "TestObjectB",
        "TestObjectC",
        "FinishedTester",
    ]
    .into_iter()
    .map(label)
    .collect::<Result<BTreeSet<_>>>()?;
    for frame in frames.values() {
        let source = frame.source;
        let target = frame.target;
        let forwarded = if notice_inputs.contains(&frame.logical_label)
            && [compiler, service, integrator].contains(&source)
            && builder_roles.contains(&target)
        {
            let index = builder_roles
                .iter()
                .position(|role| *role == target)
                .ok_or("builder")?;
            Some((
                target,
                role(["A_FILE", "B_FILE", "C_FILE"][index])?,
                if frame.logical_label == label("Feedback")? {
                    feedback
                } else if [label("RetryA")?, label("RetryB")?, label("RetryC")?]
                    .contains(&frame.logical_label)
                {
                    reconsidered
                } else if [
                    label("FinishedA")?,
                    label("FinishedB")?,
                    label("FinishedC")?,
                ]
                .contains(&frame.logical_label)
                {
                    finished
                } else {
                    update
                },
            ))
        } else if object_inputs.contains(&frame.logical_label)
            && [compiler, integrator].contains(&source)
            && target == tester
        {
            Some((tester, role("TESTER_FILE")?, object_notice))
        } else {
            None
        };
        if let Some((source, target, label)) = forwarded {
            let value = frame.value()?;
            let received = frame.received;
            let (id, _) = frames
                .iter()
                .filter(|(id, reply)| {
                    !used.contains(*id)
                        && reply.direction(source, target)
                        && reply.logical_label == label
                        && reply.sent > received
                        && reply.value().ok().as_ref() == Some(&value)
                })
                .min_by_key(|(_, reply)| reply.sent)
                .ok_or("actual incoming file data missing")?;
            if !used.insert(*id) {
                return Err("incoming file data reused".into());
            }
        }
    }
    journal.check_application_data(|id, _| used.contains(&id))?;
    Ok(
        json!({"dynamic_protocol_checked":true,"status":"passed","task":"10M","domain_calls":calls.len(),"violations":0,
        "simulator_complete":simulator_complete,
        "matched_effect_frame_ids":used,"matched_typed_file_requests":file_requests,"dynamic_protocol":dynamic,
        "effect_scope":"unique actual admitted, resource, test, candidate and link occurrences; editing Endpoint return before link"}),
    )
}

/// Flip the outcome of each recorded shell choice using the offer the guest received.
pub(super) fn repair_choice_mutations(journal: &Journal) -> Result<BTreeMap<u64, Vec<u8>>> {
    let compiled = &journal.projection["compiled"];
    let role = |name| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
    let label = |name| crate::projection::named_id(&compiled["labels"], name);
    let (service, file) = (role("INTEGRATOR")?, role("INTEGRATOR_FILE")?);
    let notice = label("FileRepair")?;
    let mut changes = BTreeMap::new();
    for (&id, choice) in journal.edge(file, service, label("ChooseRepair")?) {
        let offer = journal
            .edge(service, file, notice)
            .filter(|(_, frame)| frame.received < choice.sent)
            .max_by_key(|(_, frame)| frame.received)
            .ok_or("shell choice without a delivered repair offer")?
            .1
            .value()?;
        let eligible = offer["rebuild"]
            .as_array()
            .ok_or("offered repair modules")?;
        let selected = std::str::from_utf8(&choice.bytes).ok().map(str::trim);
        let replacement = if eligible.iter().any(|name| name.as_str() == selected) {
            Vec::new()
        } else {
            eligible
                .first()
                .and_then(Value::as_str)
                .ok_or("empty repair offer")?
                .as_bytes()
                .to_vec()
        };
        changes.insert(id, replacement);
    }
    Ok(changes)
}

pub fn check_mutants(path: &Path, output: &Path) -> Result<Value> {
    // Establish the complete baseline once. Mutations retain this checked
    // source execution and independently challenge effect/argument matching.
    let evidence = crate::journal::Evidence::open(path)?;
    evidence.audit_with("10M", |journal, baseline| {
        let rows = &evidence.rows;
        let artifact = journal.projection;
        let mut checked = journal.receipt_mutants()?;
        let compiled = &artifact["compiled"];
        let role = |name| crate::projection::named_id(&compiled["roles"], name).map(u64::from);
        let label = |name| crate::projection::named_id(&compiled["labels"], name);
        let (compiler, integrator) = (role("COMPILER")?, role("INTEGRATOR")?);
        let (&aggregate, frame) = journal
            .edge(role("TEST_SERVICE")?, compiler, label("AllForCompiler")?)
            .min_by_key(|(_, frame)| frame.sent)
            .ok_or("test receipt aggregate")?;
        let mut swapped = frame.value()?;
        let tests = swapped
            .as_array_mut()
            .filter(|items| items.len() >= 2)
            .ok_or("two tests in aggregate")?;
        tests.swap(0, 1);
        let mut candidates: Vec<_> = journal
            .edge(compiler, integrator, label("RepairCandidate")?)
            .collect();
        candidates.sort_by_key(|(_, frame)| frame.sent);
        let [(_, previous), (current, _), ..] = candidates.as_slice() else {
            return Err("two actual reconsiderations are required by this qualification".into());
        };
        let (&choice, chosen) = journal
            .edge(role("INTEGRATOR_FILE")?, integrator, label("ChooseRepair")?)
            .filter(|(_, frame)| {
                matches!(
                    frame.bytes.as_slice(),
                    b"module_a\n" | b"module_b\n" | b"module_c\n"
                )
            })
            .min_by_key(|(_, frame)| frame.sent)
            .ok_or("scripted shell repair choice")?;
        let other = if chosen.bytes == b"module_a\n" {
            b"module_b\n"
        } else {
            b"module_a\n"
        };
        for (kind, id, bytes) in [
            (
                "swapped_actual_test_receipts",
                aggregate,
                serde_json::to_vec(&swapped)?,
            ),
            (
                "previous_candidate_reused",
                **current,
                previous.bytes.clone(),
            ),
            ("substituted_shell_repair_choice", choice, other.to_vec()),
        ] {
            let mut changed = rows.clone();
            for row in &mut changed {
                if row["message"]["type"] == "protocol_frame" && row["message"]["frame_id"] == id {
                    row["message"]["payload"] = json!(bytes);
                }
            }
            let error = journal
                .check_changed_rows(&changed)
                .err()
                .ok_or_else(|| format!("accepted {kind}"))?;
            checked
                .push(json!({"kind":kind,"frame_id":id,"rejected":true,"error":error.to_string()}));
        }
        fs::create_dir(output)?;
        let result = json!({"status":"passed","baseline":baseline,"checked":checked,
        "scope":"immutable record mutations, not runtime attacks"});
        save(&output.join("report.json"), &result)?;
        Ok(result)
    })
}
