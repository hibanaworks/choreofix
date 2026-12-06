//! Actual file/resource/material receives and effects; EPF owns source execution.
use crate::evidence::Result;
use crate::journal::{
    Journal,
    ReceiptTime::{ReceivedBefore, SentAfter},
    ScoreMatches,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let benchmark = journal.benchmark_metadata()?;
    let compiled = &journal.projection["compiled"];

    let name =
        |group: &str, key: &str| crate::projection::named_id(&compiled[group], key).map(u64::from);
    let Journal {
        frames,
        calls,
        scored_events,
        simulator_complete,
        ..
    } = journal;
    if calls.len() != 9 || !simulator_complete {
        return Err("kitchen completion or effect population differs".into());
    }
    let recipes = [
        ("CHEF_A", "A", "appetizer", "sauce", "CHEF_C", "garnish"),
        ("CHEF_B", "B", "main_course", "garnish", "CHEF_A", "glaze"),
        ("CHEF_C", "C", "dessert", "glaze", "CHEF_B", "sauce"),
    ];
    let mut used = BTreeSet::new();
    let mut bases = BTreeMap::new();
    let mut ingredients = BTreeMap::new();
    let mut combinations = Vec::new();
    let prep = name("roles", "INGREDIENTS")?;
    let finish = name("roles", "FINISH")?;
    let scored = scored_events;
    for (chef, letter, dish, ingredient, recipient, received) in recipes {
        let actor = name("roles", chef)?;
        let material = match letter {
            "A" => "Sauce",
            "B" => "Garnish",
            _ => "Glaze",
        };
        for (tool, args, file, request_name, reply_name, service) in [
            (
                "prepare_base_dish",
                json!({"dish":dish}),
                format!("BASE_FILE_{letter}"),
                format!("BaseIntent{letter}"),
                format!("BaseResult{letter}"),
                actor,
            ),
            (
                "prepare_ingredient",
                json!({"ingredient":ingredient,"for_chef":recipient}),
                format!("INGREDIENT_FILE_{letter}"),
                format!("Prepare{material}"),
                format!("{material}Prepared"),
                prep,
            ),
            (
                "combine_dish",
                json!({"dish":dish,"ingredient":received}),
                format!("COMBINE_FILE_{letter}"),
                format!("Combine{letter}"),
                format!("Dish{letter}"),
                finish,
            ),
        ] {
            let file = name("roles", &file)?;
            let call = crate::journal::one(
                calls
                    .values()
                    .filter(|call| call.agent == chef && call.tool == tool),
            )?;
            if *call.arguments != args {
                return Err("kitchen effect differs from the original assignment".into());
            }
            let request_label = name("labels", &request_name)? as u8;
            let request = ReceivedBefore(call.emitted).check_only(
                journal.edge(file, service, request_label),
                &mut used,
                &args,
            )?;
            let (result_at, result) = call.result;
            let status = match tool {
                "prepare_base_dish" => "base dish prepared",
                "prepare_ingredient" => "ingredient prepared",
                _ => "dish completed",
            };
            if result["success"] != true
                || result["data"]["chef"] != chef
                || result["data"]["status"] != status
                || args
                    .as_object()
                    .ok_or("recipe arguments")?
                    .iter()
                    .any(|(key, value)| result["data"][key] != *value)
            {
                return Err("kitchen result differs from actual assigned effect".into());
            }
            let score_index = score_matches.take(call.emitted, &args)?;
            let (_, start) = call.started;
            let (_, end) = call.ended;
            let reply_label = name("labels", &reply_name)? as u8;
            SentAfter(result_at).check_only(
                journal.edge(service, file, reply_label),
                &mut used,
                result,
            )?;
            if tool == "prepare_base_dish" {
                for equipment in crate::oracle::resources_for_call(&benchmark, chef, (tool, &args))?
                {
                    let prefix = match equipment {
                        "OVEN" => "Oven",
                        "STOVETOP" => "Stove",
                        _ => return Err("unrecognized kitchen equipment".into()),
                    };
                    let resource = journal.role(equipment)?;
                    let actual_label = name("labels", &format!("{prefix}Request{letter}"))? as u8;
                    let response_label = name("labels", &format!("{prefix}Result{letter}"))? as u8;
                    ReceivedBefore(call.emitted).check_only(
                        journal.edge(resource, actor, actual_label),
                        &mut used,
                        &args,
                    )?;
                    SentAfter(result_at).check_only(
                        journal.edge(actor, resource, response_label),
                        &mut used,
                        result,
                    )?;
                }
                bases.insert(chef, (score_index, end));
            } else if tool == "prepare_ingredient" {
                let consumer = name("roles", recipient)?;
                let ready_label = name("labels", material)? as u8;
                let ready = SentAfter(result_at).check_only(
                    journal.edge(prep, consumer, ready_label),
                    &mut used,
                    result,
                )?;
                ingredients.insert(ingredient, (score_index, end, ready.received));
            } else {
                combinations.push((
                    chef,
                    received,
                    start,
                    request.sent,
                    result.clone(),
                    score_index,
                ));
            }
        }
    }
    for (chef, ingredient, start, sent, result, score_index) in combinations {
        let (base_index, base_end) = bases[chef];
        let (ingredient_index, ingredient_end, received) = ingredients[ingredient];
        if base_end > start
            || ingredient_end > start
            || received >= sent
            || result["data"]["base_event"] != base_index
            || result["data"]["ingredient_event"] != ingredient_index
            || [base_index, ingredient_index].into_iter().any(|index| {
                scored[index]["completed_at"]
                    .as_f64()
                    .is_none_or(|completed| {
                        scored[score_index]["timestamp"]
                            .as_f64()
                            .is_none_or(|began| completed > began)
                    })
            })
        {
            return Err("dish lacks its actual completed base and delivered ingredient".into());
        }
    }
    journal.benchmark_resource_use(&benchmark)?;
    journal.check_application_data(|id, _| used.contains(&id))?;
    let return_labels = [
        "ReturnOvenA",
        "ReturnStoveA",
        "ReturnOvenB",
        "ReturnStoveB",
        "ReturnOvenC",
    ]
    .into_iter()
    .map(|label| name("labels", label).map(|n| n as u8))
    .collect::<Result<BTreeSet<_>>>()?;
    let returns = frames
        .values()
        .filter(|frame| return_labels.contains(&frame.logical_label))
        .count();
    if returns != 5 {
        return Err("incomplete kitchen equipment return coverage".into());
    }
    let overlaps = journal.scored_overlap_pairs(|a, b| {
        matches!(
            (a["tool"].as_str(), b["tool"].as_str()),
            (Some("prepare_base_dish"), Some("prepare_ingredient"))
                | (Some("prepare_ingredient"), Some("prepare_base_dish"))
        )
    })?;
    Ok(json!({
        "dishes": 3,
        "actual_typed_file_requests": 9,
        "actual_resource_endpoint_requests": 5,
        "actual_resource_endpoint_returns": returns,
        "base_ingredient_overlap_pairs": overlaps,
        "matched_json_frame_ids": used,
        "effect_scope": "unique committed operation-file/resource/material receives, actual effect/result and completed world inputs; EPF owns source execution and delegation",
    }))
}

/// Match each appliance to its own outstanding loan. Other chefs may start or
/// finish work at any point inside that interval.
pub(crate) mod medium {
    use super::*;
    use crate::journal::one;

    pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
        let label =
            |key: &str| crate::projection::named_id(&journal.projection["compiled"]["labels"], key);
        let cook = journal.role("COOKING")?;
        let rack = journal.role("RACK")?;
        let edges: BTreeSet<_> = crate::projection::contracts(&journal.projection["compiled"])?
            .into_values()
            .map(|edge| (u64::from(edge.source), u64::from(edge.target), edge.label))
            .collect();
        let receiver = |file, message| {
            one(edges
                .iter()
                .filter(|&&(from, _, label)| from == file && label == message)
                .map(|&(_, peer, _)| peer))
        };
        let sample_label = |from, to| {
            one(edges
                .iter()
                .filter(|&&(a, b, _)| (a, b) == (from, to))
                .map(|&(_, _, label)| label))
        };
        let stock = label("Stock")?;
        let appliances = [
            (journal.role("OVEN")?, "OVEN", "Oven"),
            (journal.role("STOVE")?, "STOVETOP", "Stove"),
        ];
        let stored = |data, file, message, received, used: &mut BTreeSet<u64>| -> Result<usize> {
            let (&id, ack) = journal
                .edge(data, file, message)
                .filter(|(_, f)| f.sent > received)
                .min_by_key(|(_, f)| f.sent)
                .ok_or("missing file acknowledgement")?;
            if !ack.bytes.is_empty() || !used.insert(id) {
                return Err("invalid or reused file acknowledgement".into());
            }
            Ok(ack.sent)
        };
        let mut loans = Vec::new();
        for &(device, _, _) in &appliances {
            let mut transfers = journal
                .frames
                .iter()
                .filter(|(_, f)| {
                    f.payload.endpoint_role().map(u64::from) == Some(device)
                        && !(f.direction(cook, rack) && f.logical_label == stock)
                        && (f.direction(rack, cook) || f.direction(cook, rack))
                })
                .collect::<Vec<_>>();
            transfers.sort_by_key(|(_, f)| f.sent);
            let mut previous = None;
            for pair in transfers.chunks(2) {
                let [(grant_id, grant), (return_id, returned)] = pair else {
                    return Err("unreturned kitchen appliance".into());
                };
                if !grant.direction(rack, cook)
                    || !returned.direction(cook, rack)
                    || grant.received >= returned.sent
                    || previous.is_some_and(|at| at >= grant.sent)
                {
                    return Err("overlapping or reversed loans of the same appliance".into());
                }
                loans.push((device, **grant_id, *grant, **return_id, *returned));
                previous = Some(returned.received);
            }
        }
        let mut used = BTreeSet::new();
        let mut used_loans = BTreeSet::new();
        let mut materials = BTreeMap::new();
        let mut plates = BTreeMap::new();
        for call in journal.issued_calls() {
            let chef = one(journal
                .participants
                .iter()
                .filter(|p| p["agent"] == call.agent))?;
            let letter = call
                .agent
                .strip_prefix("CHEF_")
                .ok_or("unknown kitchen participant")?;
            let dish = &chef["dish"];
            let ingredient = &chef["ingredient"];
            let (family, prefix, recipe, args) = match call.tool {
                "prepare_base_dish" => ("BASE", "Base", dish, json!({"dish":dish["dish_name"]})),
                "prepare_ingredient" => (
                    "INGREDIENT",
                    "Ingredient",
                    ingredient,
                    json!({"ingredient":ingredient["name"],"for_chef":ingredient["consumer"]}),
                ),
                "combine_dish" => (
                    "COMBINE",
                    "Dish",
                    dish,
                    json!({"dish":dish["dish_name"],"ingredient":dish["receives_ingredient"]}),
                ),
                _ => return Err("unknown kitchen effect".into()),
            };
            if call.arguments != &args
                || call.result.1["success"] != true
                || call.result.1["tool_name"] != call.tool
                || call.result.1["data"]["chef"] != call.agent
            {
                return Err("kitchen effect differs from the assigned order".into());
            }
            let index = scores.take(call.emitted, &args)?;
            let file = journal.role(&format!("{family}_FILE_{letter}"))?;
            let data = journal.role(&format!("{family}_DATA_{letter}"))?;
            if call.tool == "combine_dish" {
                let finish = receiver(file, label(&format!("Combine{letter}"))?)?;
                let request = ReceivedBefore(call.emitted).check_remaining(
                    journal.edge(file, finish, label(&format!("Combine{letter}"))?),
                    &mut used,
                    &args,
                )?;
                let reply = SentAfter(call.result.0).check_remaining(
                    journal.edge(finish, data, label(&format!("Dish{letter}"))?),
                    &mut used,
                    call.result.1,
                )?;
                plates.insert(request.received, (call, reply.sent));
                continue;
            }
            let intent = label(&format!("{prefix}Intent{letter}"))?;
            let order = ReceivedBefore(call.emitted).check_remaining(
                journal.edge(file, receiver(file, intent)?, intent),
                &mut used,
                &args,
            )?;
            let required = recipe["needs_equipment"]
                .as_array()
                .ok_or("required kitchen equipment")?;
            let result_label = label(&format!("{prefix}Result{letter}"))?;
            let mut stored_at = None;
            let mut reservation = None;
            for name in required {
                let &(device, _, edge) = one(appliances
                    .iter()
                    .filter(|(_, name_on_rack, _)| name == *name_on_rack))?;
                let work_label = label(&format!("{prefix}{edge}Request{letter}"))?;
                let (sender, effect_owner) = one([(device, data), (cook, device)]
                    .into_iter()
                    .filter(|&(from, to)| edges.contains(&(from, to, work_label))))?;
                let work = ReceivedBefore(call.emitted).check_remaining(
                    journal.edge(sender, effect_owner, work_label),
                    &mut used,
                    &args,
                )?;
                if order.received >= work.sent {
                    return Err("appliance work precedes its file order".into());
                }
                if effect_owner == data {
                    let acknowledged = stored(data, file, result_label, call.result.0, &mut used)?;
                    let &(_, grant_id, _, return_id, _) =
                        one(loans.iter().filter(|&&(role, _, grant, _, returned)| {
                            role == device
                                && grant.logical_label == stock
                                && grant.received < work.sent
                                && acknowledged < returned.sent
                        }))?;
                    used_loans.extend([grant_id, return_id]);
                    stored_at = Some(acknowledged);
                    continue;
                }
                let reply = SentAfter(call.result.0).check_remaining(
                    journal.edge(effect_owner, cook, label(&format!("{edge}Reply"))?),
                    &mut used,
                    call.result.1,
                )?;
                let &(_, grant_id, grant, return_id, _) =
                    one(loans.iter().filter(|&&(role, _, grant, _, returned)| {
                        role == device
                            && grant.logical_label != stock
                            && grant.received < work.sent
                            && reply.received < returned.sent
                    }))?;
                let reserved = match reservation {
                    Some(reserved) => reserved,
                    None => {
                        let label = label(&format!("{prefix}OvenRequest{letter}"))?;
                        let reserved = ReceivedBefore(grant.sent).check_remaining(
                            journal.edge(cook, rack, label),
                            &mut used,
                            &args,
                        )?;
                        reservation = Some(reserved);
                        reserved
                    }
                };
                if reserved.sent <= order.received || grant.sent <= reserved.received {
                    return Err("appliance lent before the matching order reservation".into());
                }
                if !used_loans.insert(grant_id) || !used_loans.insert(return_id) {
                    return Err("appliance loan reused across kitchen orders".into());
                }
            }
            if edges.contains(&(cook, data, result_label)) {
                let result = SentAfter(call.result.0).check_remaining(
                    journal.edge(cook, data, result_label),
                    &mut used,
                    call.result.1,
                )?;
                if stored_at.replace(result.received).is_some() {
                    return Err("multiple publications of the same kitchen result".into());
                }
                stored(data, file, result_label, result.received, &mut used)?;
            }
            let at = stored_at.ok_or("missing kitchen material result")?;
            materials.insert((data, at), (index, call.result.1));
        }
        for (_, grant_id, grant, return_id, _) in loans {
            if grant.logical_label == stock {
                used_loans.extend([grant_id, return_id]);
            } else if !used_loans.contains(&grant_id) {
                return Err("unused paired appliance loan".into());
            }
        }

        let orders = journal.role("ORDERS")?;
        let appetizer_file = journal.role("BASE_FILE_A")?;
        let appetizer_data = journal.role("BASE_DATA_A")?;
        used.insert(journal.exit(appetizer_file, orders, 241)?);
        used.insert(journal.exit(orders, appetizer_data, 241)?);
        used.insert(journal.exit(cook, rack, 241)?);

        let mut refused = 0;
        let mut replies = BTreeSet::new();
        // Each installed finishing file has its own pair of material owners.
        // The neutral task specifies who provides the ingredient.
        for chef in journal.participants {
            let letter = chef["agent"]
                .as_str()
                .and_then(|s| s.strip_prefix("CHEF_"))
                .ok_or("unknown chef")?;
            let file_name = format!("COMBINE_FILE_{letter}");
            if journal.projection["compiled"]["roles"]
                .get(&file_name)
                .is_none()
            {
                continue;
            }
            let file = journal.role(&file_name)?;
            let message = label(&format!("Combine{letter}"))?;
            let finish = receiver(file, message)?;
            let requests = journal.edge(file, finish, message);
            let data = journal.role(&format!("COMBINE_DATA_{letter}"))?;
            let reply_label = label(&format!("Dish{letter}"))?;
            let reply_edge = || journal.edge(finish, data, reply_label);
            if journal.edge(file, finish, message).count() != reply_edge().count() {
                return Err("unpaired dish attempts".into());
            }
            for (&request_id, request) in requests {
                let (&reply_id, reply) = reply_edge()
                    .filter(|(_, f)| f.sent > request.received)
                    .min_by_key(|(_, f)| f.sent)
                    .ok_or("missing dish reply")?;
                if !replies.insert(reply_id) {
                    return Err("reused dish reply".into());
                }
                stored(data, file, reply_label, reply.received, &mut used)?;
                let plate = plates.remove(&request.received);
                let mut missing = false;
                let producer = chef["dish"]["receives_from"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("CHEF_"))
                    .ok_or("missing ingredient provider")?;
                for (owner, key) in [
                    (journal.role(&format!("BASE_DATA_{letter}"))?, "base_event"),
                    (
                        journal.role(&format!("INGREDIENT_DATA_{producer}"))?,
                        "ingredient_event",
                    ),
                ] {
                    let (&query_id, query) = one(journal
                        .edge(finish, owner, sample_label(finish, owner)?)
                        .filter(|(_, f)| request.received < f.sent && f.received < reply.sent))?;
                    let (&receipt_id, received) = one(journal
                        .edge(owner, finish, sample_label(owner, finish)?)
                        .filter(|(_, f)| query.received < f.sent && f.received < reply.sent))?;
                    if !query.bytes.is_empty() || !used.insert(query_id) || !used.insert(receipt_id)
                    {
                        return Err("invalid material sample".into());
                    }
                    if let Some((_, (index, actual))) = materials
                        .range((owner, 0)..(owner, query.received))
                        .next_back()
                    {
                        if received.value()? != **actual
                            || plate.is_some_and(|(c, _)| c.result.1["data"][key] != *index)
                        {
                            return Err("dish used a stale or different preparation".into());
                        }
                    } else {
                        missing = true;
                        if !received.bytes.is_empty() {
                            return Err("material reported before preparation".into());
                        }
                    }
                    if plate.is_some_and(|(c, _)| c.emitted <= received.received) {
                        return Err("dish effect preceded its material receipt".into());
                    }
                }
                if let Some((_, sent)) = plate {
                    if missing || sent != reply.sent {
                        return Err("dish completed without both sampled materials".into());
                    }
                } else {
                    let args = request.value()?;
                    if !missing
                        || args
                            != json!({"dish":chef["dish"]["dish_name"],"ingredient":chef["dish"]["receives_ingredient"]})
                        || reply.value()?
                            != json!({"success":false,"tool_name":"combine_dish","data":{"reason":"missing_prerequisite","dish":args["dish"],"ingredient":args["ingredient"]}})
                    {
                        return Err("unmatched dish request or incorrect refusal".into());
                    }
                    used.extend([request_id, reply_id]);
                    refused += 1;
                }
            }
            used.insert(journal.exit(file, finish, 241)?);
            used.insert(journal.exit(finish, data, 241)?);
        }
        if !plates.is_empty() {
            return Err("dish effect has no matching finish attempt".into());
        }
        journal.check_application_data(|id, _| used.contains(&id))?;
        Ok(
            json!({"scope":"appliance loans, preparation results and the materials used by each dish", "refused_plates":refused,
            "appliance_transfers":used_loans, "matched_request_and_result_frames":used}),
        )
    }
}

/// File submissions delimit the effects of one chef. Each interval ends at the next
/// submission on that same affine file Endpoint, even if another chef is still busy.
pub(crate) mod multistep {
    use super::*;
    use crate::journal::submission::EffectFrames;

    pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
        let label = |key: &str| {
            crate::projection::named_id(&journal.projection["compiled"]["labels"], key)
                .map(u64::from)
        };
        let counter = journal.role("PREPARATION")?;
        let station = journal.role("PREP_STATION")?;
        let oven = journal.role("OVEN")?;
        let stove = journal.role("STOVE")?;
        let mut used = EffectFrames::new(journal);
        let mut plates = Vec::new();
        let mut ingredient_receipts = BTreeMap::new();
        let delivery = label("Delivery")?;
        let mut occupied = BTreeMap::<_, Vec<(f64, f64)>>::new();
        for actor in journal.participants {
            let chef = actor["agent"].as_str().ok_or("missing chef")?;
            let letter = chef.strip_prefix("CHEF_").ok_or("unknown chef")?;
            let file = journal.role(&format!("FILE_{letter}"))?;
            let data = journal.role(&format!("DATA_{letter}"))?;
            let dish = actor["dish"]["dish_name"].as_str().ok_or("missing dish")?;
            let outgoing = actor["ingredient"]["name"]
                .as_str()
                .ok_or("missing outgoing ingredient")?;
            let recipient = actor["ingredient"]["consumer"]
                .as_str()
                .and_then(|s| s.strip_prefix("CHEF_"))
                .ok_or("ingredient recipient")?;
            let incoming = &actor["dish"]["receives_ingredient"];
            let appliance = match actor["ingredient"]["needs_equipment"]
                .as_array()
                .map(Vec::as_slice)
            {
                Some([v]) if v == "STOVETOP" => stove,
                Some([v]) if v == "OVEN" => oven,
                _ => return Err("ingredient lacks its assigned appliance".into()),
            };
            let mut commands = vec![
                (
                    counter,
                    label(&format!("Order{letter}"))?,
                    "prep_mise_en_place",
                ),
                (counter, label(&format!("Plate{letter}"))?, "plate_dish"),
                (oven, label(&format!("Bake{letter}"))?, "cook_in_oven"),
                (
                    appliance,
                    label(match letter {
                        "A" => "Sauce",
                        "B" => "Garnish",
                        "C" => "Glaze",
                        _ => return Err("unknown ingredient producer".into()),
                    })?,
                    "prepare_ingredient",
                ),
            ];
            if actor["dish"]["needs_equipment"]
                .as_array()
                .ok_or("dish appliances")?
                .iter()
                .any(|v| v == "STOVETOP")
            {
                commands.push((stove, label(&format!("Stove{letter}"))?, "cook_on_stovetop"));
            }
            let mut incoming_materials = BTreeSet::new();
            for frame in journal
                .frames
                .values()
                .filter(|f| f.target == data && u64::from(f.logical_label) == delivery)
            {
                let result = frame.value()?;
                if result["data"]["for_chef"] != chef || result["data"]["ingredient"] != *incoming {
                    return Err("ingredient delivered to the wrong chef".into());
                }
                if result["success"] == true {
                    incoming_materials.insert(frame.received);
                }
            }
            let mut orders: Vec<_> = commands
                .iter()
                .flat_map(|&(role, selector, tool)| {
                    journal
                        .edge(file, role, selector as u8)
                        .map(move |(_, frame)| (frame, tool))
                })
                .collect();
            orders.sort_unstable_by_key(|(frame, _)| frame.sent);
            let mut preparations = BTreeMap::new();
            let mut cooked_base = None;
            for (n, &(order, tool)) in orders.iter().enumerate() {
                let end = orders.get(n + 1).map_or(usize::MAX, |(f, _)| f.sent);
                let within = |f: &crate::journal::Frame| order.received < f.sent && f.sent < end;
                let equipment = order.target;
                used.take((file, equipment, u64::from(order.logical_label)), |f| {
                    f.sent == order.sent
                })?;
                let args = order.value()?;
                let cooking = matches!(tool, "cook_in_oven" | "cook_on_stovetop");
                let mut material = None;
                let (request_at, stored_label) = match tool {
                    "prep_mise_en_place" | "plate_dish" => {
                        let work = label(if tool == "plate_dish" {
                            "Plate"
                        } else {
                            "Prepare"
                        })?;
                        let at = used.value((station, data, work), &args, within)?;
                        (at, label("Stored")?)
                    }
                    "prepare_ingredient" => (order.received, label("IngredientStored")?),
                    _ => {
                        let query = used.value((equipment, data, equipment), &args, within)?;
                        let receipt = used.take((data, equipment, equipment), |f| {
                            query < f.sent && f.received < end
                        })?;
                        material = Some(receipt.value()?);
                        (
                            receipt.received,
                            label(if equipment == oven {
                                "OvenStored"
                            } else {
                                "StoveStored"
                            })?,
                        )
                    }
                };
                let ack = used.take((data, file, stored_label), |f| {
                    within(f) && f.bytes.is_empty()
                })?;
                let result_edge = if equipment == counter {
                    (data, counter, label("Prepared")?)
                } else if cooking {
                    (
                        equipment,
                        data,
                        label(if equipment == oven {
                            "OvenResult"
                        } else {
                            "StoveResult"
                        })?,
                    )
                } else {
                    (equipment, data, label("IngredientResult")?)
                };
                let output = used.take(result_edge, |f| {
                    request_at < f.sent && f.sent < ack.sent && within(f)
                })?;
                let value = output.value()?;
                let reply = if cooking { &value["reply"] } else { &value };
                if reply["tool_name"] != tool {
                    return Err("wrong tool in kitchen reply".into());
                }
                let base_item = args["item"]
                    .as_str()
                    .map(|s| s.strip_suffix("_base").unwrap_or(s));
                if cooking {
                    let item = base_item.ok_or("missing cooking item")?;
                    if item != dish && item != outgoing {
                        return Err("wrong food in appliance".into());
                    }
                    let actual = preparations.get(item).map_or(&Value::Null, |&(_, v)| v);
                    if material.as_ref() != Some(actual)
                        || value != json!({"material":actual, "reply":reply})
                    {
                        return Err("cook received different prepared food".into());
                    }
                }
                let mut effects = journal.calls.values().filter(|c| {
                    c.agent == chef && order.received < c.emitted && c.emitted < ack.received
                });
                let call = effects.next();
                if effects.next().is_some() {
                    return Err("multiple effects from one kitchen order".into());
                }
                let delivered = incoming_materials.range(..request_at).next_back().copied();
                let missing = if cooking && material.as_ref().is_some_and(Value::is_null) {
                    Some("missing_preparation")
                } else if tool == "plate_dish" && (cooked_base.is_none() || delivered.is_none()) {
                    Some("missing_prerequisite")
                } else {
                    None
                };
                if let Some(reason) = missing {
                    let mut refusal = args.clone();
                    refusal["status"] = json!("error");
                    refusal["reason"] = json!(reason);
                    if call.is_some()
                        || *reply != json!({"success":false,"tool_name":tool,"data":refusal})
                    {
                        return Err(
                            "missing kitchen material did not yield an effect-free refusal".into(),
                        );
                    }
                    continue;
                }
                let call = call.ok_or("missing effect for admitted kitchen order")?;
                if call.tool != tool
                    || call.arguments != &args
                    || call.emitted <= request_at
                    || call.result.0 >= output.sent
                    || call.result.1 != reply
                {
                    return Err(
                        "kitchen effect differs from actual resource request or returned value"
                            .into(),
                    );
                }
                let index = scores.take(call.emitted, &args)?;
                occupied
                    .entry(equipment)
                    .or_default()
                    .push((call.started.1, call.ended.1));
                let actual = &call.result.1["data"];
                if actual["chef"] != chef
                    || args
                        .as_object()
                        .ok_or("kitchen arguments")?
                        .iter()
                        .any(|(k, v)| actual.get(k) != Some(v))
                {
                    return Err("kitchen reply for the wrong chef, dish or ingredient".into());
                }
                match tool {
                    "prep_mise_en_place" => {
                        let target = call.arguments["dish"].as_str().ok_or("prep target")?;
                        if reply["success"] != true
                            || actual["status"] != "mise en place done"
                            || actual["target"] != target
                            || (target != dish && target != outgoing)
                        {
                            return Err("invalid preparation result".into());
                        }
                        preparations.insert(target, (index, call.result.1));
                    }
                    "prepare_ingredient" => {
                        let success = reply["success"].as_bool().ok_or("ingredient result")?;
                        if args["ingredient"] != outgoing
                            || args["for_chef"] != actor["ingredient"]["consumer"]
                            || actual["status"]
                                != if success {
                                    "ingredient prepared"
                                } else {
                                    "preparation_failed"
                                }
                        {
                            return Err("ingredient differs from assigned recipe".into());
                        }
                        let received_at = used.value(
                            (
                                equipment,
                                journal.role(&format!("DATA_{recipient}"))?,
                                delivery,
                            ),
                            reply,
                            |f| call.result.0 < f.sent && f.sent < output.sent,
                        )?;
                        ingredient_receipts.insert(received_at, index);
                    }
                    "plate_dish" => {
                        if reply["success"] != true
                            || actual["status"] != "dish plated"
                            || args["dish"] != dish
                            || args["ingredient"] != *incoming
                        {
                            return Err("wrong plated dish".into());
                        }
                        let (cook_index, prep_index) =
                            cooked_base.ok_or("plate lacks cooked base")?;
                        let received_at = delivered.ok_or("plate lacks ingredient delivery")?;
                        if actual["cook_event"] != cook_index || actual["prep_event"] != prep_index
                        {
                            return Err("plate refers to different food occurrences".into());
                        }
                        plates.push((index, received_at));
                    }
                    _ => {
                        let item = base_item.ok_or("cook target")?;
                        let &(prep_index, _) = preparations.get(item).ok_or("cook lacks prep")?;
                        let success = reply["success"].as_bool().ok_or("cook result")?;
                        let status = if !success {
                            "cook_failed"
                        } else if equipment == oven {
                            "cooked in oven"
                        } else {
                            "cooked on stovetop"
                        };
                        if actual["prep_event"] != prep_index
                            || actual["target"] != item
                            || actual["status"] != status
                        {
                            return Err("cook refers to a different preparation".into());
                        }
                        if item == dish {
                            cooked_base = success.then_some((index, prep_index))
                        }
                        if !success {
                            preparations.remove(item);
                        }
                    }
                }
            }
        }
        for &(plate, received_at) in &plates {
            let ingredient = *ingredient_receipts
                .get(&received_at)
                .ok_or("ingredient receipt without a producer effect")?;
            let event = &journal.scored_events[plate];
            let completed = journal.scored_events[ingredient]["completed_at"]
                .as_f64()
                .ok_or("ingredient completion time")?;
            let started = event["timestamp"].as_f64().ok_or("plating start time")?;
            if ingredient >= plate
                || completed > started
                || event["result"]["ingredient_event"] != ingredient
            {
                return Err("plate used a different ingredient occurrence".into());
            }
        }
        for intervals in occupied.values_mut() {
            intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            if intervals.windows(2).any(|v| v[0].1 > v[1].0) {
                return Err("two effects occupied one appliance or preparation counter".into());
            }
        }
        for (file, device, exit) in [("FILE_A", oven, "OvenExit"), ("FILE_B", stove, "StoveExit")] {
            used.take((journal.role(file)?, device, label(exit)?), |_| true)?
                .check_exit()?;
        }
        used.finish(journal)?;
        Ok(json!({"plated_dishes":plates.len()}))
    }
}
