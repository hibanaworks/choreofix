//! Pair the actual four-module build effects with requests, object identities and replies.
use crate::evidence::Result;
use crate::journal::{
    Journal,
    ReceiptTime::{ReceivedBefore, SentAfter},
    ScoreMatches, exclusive_use,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let physical = journal.role("LINK_SERVICE")?;
    let inspector = journal.role("INSPECTOR")?;
    let tester = journal.role("TESTER")?;
    let integration = journal.role("INTEGRATION_DATA")?;
    let mut used = BTreeSet::new();
    let mut builds = Vec::new();
    let mut links = journal
        .issued_calls()
        .into_iter()
        .filter(|c| c.tool == "link_modules");
    let mut objects = BTreeMap::new();
    let mut inspections = BTreeMap::new();
    let mut assessments = BTreeMap::new();
    let mut updates = 0;
    let mut link_replies = BTreeMap::new();
    for call in journal.issued_calls() {
        scores.take(call.emitted, call.arguments)?;
        let (at, result) = call.result;
        let data = &result["data"];
        if data["agent"] != call.agent || result["tool_name"] != call.tool {
            return Err("build effect and reply have different identities".into());
        }
        if call.tool == "link_modules" {
            if call.agent != "INTEGRATOR" {
                return Err("unexpected link participant".into());
            }
            continue;
        }
        let module = data["module"]
            .as_str()
            .ok_or("missing module in build reply")?;
        let (letter, inputs, peers) = match module {
            "module_a" => ("A", ["SLOT_0", "CORE", "CONFIG"], ["B", "D"]),
            "module_b" => ("B", ["SLOT_0", "CORE", "MODELS"], ["A", "C"]),
            "module_c" => ("C", ["SLOT_1", "API", "MODELS"], ["D", "B"]),
            "module_d" => ("D", ["SLOT_1", "API", "CONFIG"], ["C", "A"]),
            _ => return Err("unassigned build module".into()),
        };
        let who = journal.role(letter)?;
        let file = journal.role(&format!("FILE_{letter}"))?;
        let effect = journal.role(&format!("EFFECT_{letter}"))?;
        let feedback = journal.role(&format!("FEEDBACK_DATA_{letter}"))?;
        let vf = journal.role(&format!("VERIFY_{letter}"))?;
        let tf = journal.role(&format!("TEST_{letter}"))?;
        let test_data = journal.role(&format!("TEST_DATA_{letter}"))?;
        match (call.tool, call.agent) {
            ("compile_module", agent) if agent.strip_prefix("BUILDER_") == Some(letter) => {
                let order = ReceivedBefore(call.emitted).check(
                    journal.edge(file, who, who as u8),
                    &mut used,
                    call.arguments,
                )?;
                for resource in inputs {
                    let r = journal.role(resource)?;
                    let work = ReceivedBefore(call.emitted).check(
                        journal.edge(r, effect, r as u8),
                        &mut used,
                        call.arguments,
                    )?;
                    if order.received >= work.sent {
                        return Err("resource request precedes build submission".into());
                    }
                }
                let stored = SentAfter(at).check(
                    journal.edge(effect, physical, who as u8),
                    &mut used,
                    result,
                )?;
                SentAfter(stored.received).check(
                    journal.edge(physical, who, who as u8),
                    &mut used,
                    result,
                )?;
                SentAfter(at).check(
                    journal.edge(effect, journal.role(&format!("OBJECT_{letter}"))?, 75),
                    &mut used,
                    result,
                )?;
                let object = &data["object"];
                let candidate =
                    SentAfter(at).check(journal.edge(effect, vf, 54), &mut used, object)?;
                let id = object["id"].as_str().ok_or("missing compiled object ID")?;
                if object["module"] != module
                    || object["builder"] != agent
                    || objects
                        .insert(id, (object, candidate.received, stored.received))
                        .is_some()
                {
                    return Err("misidentified or reused compiled object".into());
                }
                let outputs = data["shared_outputs"]
                    .as_object()
                    .ok_or("missing shared outputs")?;
                for (name, value) in outputs {
                    let role = match name.as_str() {
                        "CORE_LIB" => "CORE",
                        "DATA_MODELS" => "MODELS",
                        "CONFIG" => "CONFIG",
                        "API_TYPES" => "API",
                        _ => return Err("unknown build material".into()),
                    };
                    let i = inputs[1..]
                        .iter()
                        .position(|r| *r == role)
                        .ok_or("changed material outside builder inputs")?;
                    let peer = journal.role(&format!("FEEDBACK_DATA_{}", peers[i]))?;
                    let notice =
                        json!({"artifact":name,"module":module,"value":value,"object_id":id});
                    SentAfter(at).check(
                        journal.edge(effect, peer, journal.role(role)? as u8),
                        &mut used,
                        &notice,
                    )?;
                    updates += 1;
                }
                builds.push((inputs, call));
            }
            ("validate_artifact", "VALIDATOR") | ("run_build_tests", "TEST_RUNNER") => {
                let object = &data["input_object"];
                let id = object["id"].as_str().ok_or("missing assessed object ID")?;
                let &(original, candidate_received, _) =
                    objects.get(id).ok_or("unknown assessed object")?;
                if original != object || object["module"] != module {
                    return Err("assessment input differs from compiled object".into());
                }
                let passed = result["success"]
                    .as_bool()
                    .ok_or("missing assessment verdict")?;
                let (after, label) = if call.tool == "validate_artifact" {
                    let req = ReceivedBefore(call.emitted).check(
                        journal.edge(vf, inspector, who as u8),
                        &mut used,
                        call.arguments,
                    )?;
                    if candidate_received >= req.sent {
                        return Err("validation precedes compiled object".into());
                    }
                    let publication = SentAfter(at).check(
                        journal.edge(inspector, test_data, test_data as u8),
                        &mut used,
                        result,
                    )?;
                    let decision = SentAfter(publication.sent).check(
                        journal.edge(inspector, tester, if passed { vf } else { tf } as u8),
                        &mut used,
                        result,
                    )?;
                    SentAfter(at).check(
                        journal.edge(inspector, vf, vf as u8),
                        &mut used,
                        result,
                    )?;
                    if inspections
                        .insert(id, (result, decision.received))
                        .is_some()
                    {
                        return Err("duplicated assessment for one submitted object".into());
                    }
                    if passed {
                        continue;
                    }
                    (decision.received, who)
                } else {
                    let &(validation, delivered) = inspections
                        .get(id)
                        .ok_or("test without actual validation")?;
                    if validation["success"] != true {
                        return Err("test used rejected object".into());
                    }
                    let req = ReceivedBefore(call.emitted).check(
                        journal.edge(tf, tester, who as u8),
                        &mut used,
                        call.arguments,
                    )?;
                    if delivered >= req.sent {
                        return Err("test request precedes validation".into());
                    }
                    (at, effect)
                };
                let receipt = SentAfter(after).check(
                    journal.edge(tester, effect, label as u8),
                    &mut used,
                    result,
                )?;
                if call.tool == "run_build_tests" {
                    SentAfter(receipt.received).check(
                        journal.edge(effect, tf, tf as u8),
                        &mut used,
                        result,
                    )?;
                }
                for (to, l) in [(feedback, 70), (physical, effect as u8)] {
                    let received = SentAfter(receipt.received).check(
                        journal.edge(effect, to, l),
                        &mut used,
                        result,
                    )?;
                    if to == physical {
                        if assessments
                            .insert(id, (result, received.received))
                            .is_some()
                        {
                            return Err("duplicate final assessment for one object".into());
                        }
                        SentAfter(received.received).check(
                            journal.edge(physical, integration, effect as u8),
                            &mut used,
                            result,
                        )?;
                    }
                }
            }
            _ => return Err("unexpected four-module build effect".into()),
        }
    }
    let linker = journal.role("LINKER")?;
    let file = journal.role("LINK_FILE")?;
    let modules = ["module_a", "module_b", "module_c", "module_d"];
    let latest_object = |module: &str, before| {
        objects
            .values()
            .filter(|(o, _, stored)| o["module"] == module && *stored < before)
            .max_by_key(|(_, _, stored)| *stored)
            .map(|&(object, _, _)| object)
    };
    let mut orders = journal.edge(file, linker, linker as u8).collect::<Vec<_>>();
    orders.sort_unstable_by_key(|(_, f)| f.received);
    for (&id, order) in orders {
        used.insert(id);
        let args = order.value()?;
        let mut after = order.received;
        for slot in ["SLOT_0", "SLOT_1"] {
            let slot = journal.role(slot)?;
            let req = SentAfter(order.received).check(
                journal.edge(slot, physical, slot as u8),
                &mut used,
                &args,
            )?;
            after = after.max(req.received);
        }
        let (&id, reply) = journal
            .edge(physical, linker, physical as u8)
            .filter(|(_, f)| f.sent > after)
            .min_by_key(|(_, f)| f.sent)
            .ok_or("missing link decision")?;
        if !used.insert(id) {
            return Err("reused link decision".into());
        }
        let value = reply.value()?;
        // Read only evidence that had reached the physical link service by this request.
        let mut missing = BTreeSet::new();
        for module in modules {
            let Some(object) = latest_object(module, after) else {
                missing.insert(module);
                continue;
            };
            let id = object["id"]
                .as_str()
                .ok_or("missing stored object identity")?;
            let tested = assessments.get(id).is_some_and(|(r, received)| {
                *received < after && r["tool_name"] == "run_build_tests" && r["success"] == true
            });
            let inputs = object["inputs"].as_object().ok_or("missing build inputs")?;
            let stale = inputs.iter().any(|(material, input)| {
                objects
                    .values()
                    .filter(|(o, _, stored)| *stored < after && o["inputs"].get(material).is_some())
                    .max_by_key(|(_, at, _)| *at)
                    .is_none_or(|(o, _, _)| o["inputs"][material] != *input)
            });
            if stale || !tested {
                missing.insert(module);
            }
        }
        match value["success"].as_bool() {
            Some(true) if missing.is_empty() => {
                let call = links.next().ok_or("link reply without physical effect")?;
                if call.arguments != &args
                    || call.result.1 != &value
                    || call.emitted <= after
                    || call.result.0 >= reply.sent
                {
                    return Err("link effect differs from the received request or reply".into());
                }
                for module in modules {
                    let linked = &value["data"]["inputs"][module];
                    let current = latest_object(module, after).ok_or("missing linked module")?;
                    let id = linked["id"].as_str().ok_or("missing linked object ID")?;
                    let &(v, _) = inspections.get(id).ok_or("missing linked validation")?;
                    let &(t, at) = assessments.get(id).ok_or("missing linked test")?;
                    if linked != current
                        || v["success"] != true
                        || t["success"] != true
                        || at >= call.emitted
                        || value["data"]["checks"][module]["validate_artifact"]
                            != v["data"]["receipt"]
                        || value["data"]["checks"][module]["run_build_tests"]
                            != t["data"]["receipt"]
                    {
                        return Err("physical link used stale objects or checks".into());
                    }
                }
            }
            Some(false) if !missing.is_empty() => {
                let listed = value["modules"]
                    .as_array()
                    .ok_or("missing list of unready modules")?;
                let names = listed
                    .iter()
                    .map(|v| v.as_str().ok_or("invalid unready module"))
                    .collect::<std::result::Result<BTreeSet<_>, _>>()?;
                if names.len() != listed.len() || names != missing {
                    return Err("link refusal disagrees with the received objects and tests".into());
                }
            }
            _ => return Err("invalid link decision".into()),
        }
        SentAfter(reply.received).check(
            journal.edge(linker, file, physical as u8),
            &mut used,
            &value,
        )?;
        link_replies.insert(reply.sent, value);
    }
    if links.next().is_some() {
        return Err("physical link without both slot requests".into());
    }
    for reader in ["VALIDATOR_LINK_DATA", "TESTER_LINK_DATA"] {
        let reader = journal.role(reader)?;
        for (&query_id, query) in journal.edge(reader, physical, reader as u8) {
            query.validate::<()>()?;
            let (&id, snapshot) = journal
                .edge(physical, reader, reader as u8)
                .filter(|(_, frame)| frame.sent > query.received)
                .min_by_key(|(_, frame)| frame.sent)
                .ok_or("missing build status for file open")?;
            let before = query.received;
            let mut expected_modules = serde_json::Map::new();
            for module in modules {
                let build = latest_object(module, before).map(|object| &object["id"]);
                let assessment = assessments
                    .values()
                    .filter(|(result, received)| {
                        result["data"]["module"] == module && *received < before
                    })
                    .max_by_key(|(_, received)| *received)
                    .map(|(result, _)| {
                        json!({
                            "object": result["data"]["input_object"]["id"],
                            "tool": result["tool_name"],
                            "success": result["success"],
                        })
                    });
                expected_modules.insert(
                    module.to_owned(),
                    json!({"build":build, "assessment":assessment}),
                );
            }
            let last_link = link_replies
                .range(..before)
                .next_back()
                .map(|(_, reply)| reply);
            if snapshot.value()? != json!({"modules":expected_modules, "last_link":last_link}) {
                return Err("build status differs from the linker's actual receipts".into());
            }
            if !used.insert(query_id) || !used.insert(id) {
                return Err("reused build status query or reply".into());
            }
        }
    }
    journal.check_application_data(|id, _| used.contains(&id))?;
    let overlap = exclusive_use(&builds)?;
    Ok(
        json!({"matched_request_and_result_receipts":used.len(),"material_notifications":updates,"link_attempts":link_replies.len(),"overlapping_compile_pairs":overlap.pairs,"peak_simultaneous_compiles":overlap.peak}),
    )
}
