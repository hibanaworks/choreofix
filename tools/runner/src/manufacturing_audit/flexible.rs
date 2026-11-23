//! Match observed 11H effects to their committed requests, physical inputs and replies.
use crate::evidence::Result;
use crate::journal::{Journal, ScoreMatches, exclusive_use, one};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn check(j: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let role = |name: &str| j.role(name);
    let (supply, stock, handler, depot, bench) = (
        role("SUPPLY")?,
        role("STOCKROOM")?,
        role("HANDLER")?,
        role("DEPOT")?,
        role("BENCH")?,
    );
    let tools = [role("TOOL_1")?, role("TOOL_2")?, role("TOOL_3")?];
    let mut used = BTreeSet::new();
    let mut bound = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut uses = Vec::new();
    let mut deliveries = Vec::new();
    let mut jobs = Vec::new();
    let mut measures = Vec::new();
    let mut packages = Vec::new();
    let end = j.row_count();
    let score = j.scored_events;
    for (index, letter) in ('A'..='D').enumerate() {
        let worker_name = format!("WORKER_{letter}");
        let worker = role(&worker_name)?;
        let file = role(&format!("REQUEST_{letter}"))?;
        let drive = role(&format!("DRIVE_{letter}"))?;
        let port = role(&format!("PORT_{letter}"))?;
        edges.insert((file, supply, file));
        edges.insert((supply, stock, worker));
        edges.insert((stock, supply, worker));
        for tool in tools {
            edges.insert((tool, port, tool));
        }
        for (&order_id, order) in j.edge(supply, stock, worker as u8) {
            let (_, demand) = j.take_receive(
                (file, supply, &[file]),
                None,
                0..order.first_poll,
                &mut used,
            )?;
            let (_, ack) = j.take_receive(
                (stock, supply, &[worker]),
                None,
                order.received..end,
                &mut used,
            )?;
            let (&id, call) = one(j.calls.iter().filter(|(_, c)| {
                c.tool == "replenish_material"
                    && order.received < c.emitted
                    && c.result.0 < ack.first_poll
            }))?;
            if !used.insert(order_id)
                || !bound.insert(id)
                || !demand.actors(worker, handler)
                || !order.actors(handler, stock)
                || !ack.actors(stock, handler)
                || !ack.bytes.is_empty()
                || call.agent != "MATERIAL_HANDLER"
                || *call.arguments != demand.value()?
                || *call.arguments != order.value()?
                || call.result.1["data"]["units"] != 1
            {
                return Err(
                    "material delivery differs from the worker demand, replenishment or receipt"
                        .into(),
                );
            }
            deliveries.push(json!({"worker":letter,"demand_occurrence":demand.receipt["occurrence"],"order_occurrence":order.receipt["occurrence"],"effect_id":id,"receipt":call.result.1["data"]["receipt"]}));
        }
        for col in 1..=4 {
            let station_name = format!("STATION_{col}");
            let station = role(&station_name)?;
            let machine = role(&format!("MACHINE_{col}"))?;
            let label = 192 + 4 * index as u64 + col - 1;
            for (a, b, l) in [
                (file, station, label),
                (station, file, label),
                (station, stock, label),
                (stock, file, label),
                (machine, drive, label),
                (machine, bench, machine),
                (bench, machine, machine),
            ] {
                edges.insert((a, b, l));
            }
            for (&sent_id, sent) in j.edge(file, station, label as u8) {
                let (_, posted) = j.take_receive(
                    (station, stock, &[label]),
                    None,
                    sent.received..end,
                    &mut used,
                )?;
                let (_, ack) = j.take_receive(
                    (stock, file, &[label]),
                    None,
                    posted.received..end,
                    &mut used,
                )?;
                let (_, cut) = j.take_receive(
                    (machine, drive, &[label]),
                    None,
                    sent.received..end,
                    &mut used,
                )?;
                let (_, returned) = j.take_receive(
                    (station, file, &[label]),
                    None,
                    cut.received..end,
                    &mut used,
                )?;
                let (&id, call) = one(j.calls.iter().filter(|(_, c)| {
                    c.tool == "do_job"
                        && c.agent == worker_name
                        && cut.received < c.emitted
                        && c.result.0 < returned.first_poll
                }))?;
                let (&tool_id, tool) = one(j.frames.iter().filter(|(_, f)| {
                    tools.contains(&f.source)
                        && f.target == port
                        && u64::from(f.logical_label) == f.source
                        && cut.received < f.received
                        && f.received < call.emitted
                }))?;
                let (_, deposit) = j.take_receive(
                    (machine, bench, &[machine]),
                    None,
                    call.result.0..returned.first_poll,
                    &mut used,
                )?;
                let (_, recorded) = j.take_receive(
                    (bench, machine, &[machine]),
                    None,
                    deposit.received..returned.first_poll,
                    &mut used,
                )?;
                let args = sent.value()?;
                let mut normalized = args.clone();
                if !args.is_object() || args.get("station").is_some_and(|v| v != &station_name) {
                    return Err("station selection differs from the submitted job".into());
                }
                normalized["station"] = json!(station_name);
                if !used.insert(sent_id)
                    || !used.insert(tool_id)
                    || !bound.insert(id)
                    || !sent.actors(worker, station)
                    || !posted.actors(station, stock)
                    || !ack.actors(stock, worker)
                    || !cut.actors(station, depot)
                    || !tool.actors(depot, depot)
                    || !returned.actors(station, worker)
                    || !deposit.actors(station, bench)
                    || !recorded.actors(bench, station)
                    || posted.first_poll <= sent.received
                    || ack.first_poll <= posted.received
                    || deposit.first_poll <= call.result.0
                    || recorded.first_poll <= deposit.received
                    || posted.bytes != sent.bytes
                    || !ack.bytes.is_empty()
                    || !recorded.bytes.is_empty()
                    || normalized != *call.arguments
                    || cut.value()? != normalized
                    || tool.value()? != normalized
                    || returned.value()? != *call.result.1
                    || deposit.value()? != *call.result.1
                {
                    return Err("manufacturing effect differs from the submitted job, machine, tool or returned specimen".into());
                }
                uses.push(([machine, tool.source], call));
                jobs.push(json!({"order":{"worker":worker_name,"station":station_name,"arguments":args},"effect_id":id,"submit":sent.receipt["occurrence"],"post":posted.receipt["occurrence"],"ack":ack.receipt["occurrence"],"machine":cut.receipt["occurrence"],"tool":tool.receipt["occurrence"],"deposited":deposit.receipt["occurrence"],"recorded":recorded.receipt["occurrence"],"result":returned.receipt["occurrence"]}));
            }
        }
        let suffix = letter.to_ascii_lowercase();
        let expected_jobs = [format!("job_{suffix}1"), format!("job_{suffix}2")];
        let batch = format!("worker_{suffix}_batch");
        for (owner_name, view, tool, key, label, checks) in [
            (
                "INSPECTOR",
                "PARTS",
                "inspect_quality",
                "job_id",
                worker,
                &mut measures,
            ),
            (
                "PACKAGER",
                "BATCHES",
                "package_goods",
                "batch_id",
                172 + index as u64,
                &mut packages,
            ),
        ] {
            let owner = role(owner_name)?;
            let view = role(view)?;
            edges.insert((view, drive, label));
            edges.insert((drive, view, label));
            for (&fid, submit) in j.edge(view, drive, label as u8) {
                let (_, ack) = j.take_receive(
                    (drive, view, &[label]),
                    None,
                    submit.received..end,
                    &mut used,
                )?;
                let (_, answer) =
                    j.take_receive((drive, view, &[label]), None, ack.received..end, &mut used)?;
                let args = submit.value()?;
                let target = args[key].as_str().ok_or("missing item identifier")?;
                let reply = answer.value()?;
                if !used.insert(fid)
                    || args != json!({(key):target})
                    || !submit.actors(owner, depot)
                    || !ack.actors(depot, owner)
                    || !answer.actors(depot, owner)
                    || ack.first_poll <= submit.received
                    || answer.first_poll <= ack.first_poll
                    || !ack.bytes.is_empty()
                    || (tool == "package_goods" && target != batch)
                    || (tool == "inspect_quality" && !expected_jobs.iter().any(|id| id == target))
                {
                    return Err("invalid specimen request or response".into());
                }
                let mut effects = j.calls.iter().filter(|(_, c)| {
                    c.tool == tool && submit.received < c.emitted && c.emitted < ack.first_poll
                });
                let id = if let Some((&id, call)) = effects.next() {
                    if effects.next().is_some()
                        || !bound.insert(id)
                        || call.agent != owner_name
                        || *call.arguments != args
                        || call.result.0 >= ack.first_poll
                        || *call.result.1 != reply
                        || !reply["data"]["receipt"].is_u64()
                    {
                        return Err("inspection or packaging effect differs from its unique request and result".into());
                    }
                    let event = &score[scores.take_unique(call.emitted, call.arguments)?];
                    let start = event["timestamp"].as_f64().ok_or("effect timestamp")?;
                    let current = |job: &str| -> Result<&Value> {
                        let part = score
                            .iter()
                            .filter(|e| {
                                e["tool"] == "do_job"
                                    && e["success"] == true
                                    && e["args"]["job_id"] == job
                                    && e["timestamp"].as_f64().is_some_and(|t| t <= start)
                            })
                            .max_by_key(|e| e["result"]["receipt"].as_u64())
                            .ok_or("no manufactured specimen")?;
                        if !part["completed_at"].as_f64().is_some_and(|t| t <= start) {
                            return Err("unfinished specimen".into());
                        }
                        Ok(&part["result"]["receipt"])
                    };
                    if tool == "inspect_quality" {
                        if reply["data"]["part"] != *current(target)? {
                            return Err("inspected a different specimen".into());
                        }
                    } else {
                        let mut goods = Vec::new();
                        for job in &expected_jobs {
                            let part = current(job)?;
                            let readings = score.iter().filter(|e| {
                                e["tool"] == "inspect_quality"
                                    && e["args"]["job_id"] == *job
                                    && e["result"]["part"] == *part
                                    && e["completed_at"].as_f64().is_some_and(|t| t <= start)
                            });
                            if !readings.clone().all(|e| e["success"] == true) {
                                return Err("packaged a failed specimen".into());
                            }
                            let last = readings
                                .max_by_key(|e| e["result"]["receipt"].as_u64())
                                .ok_or("packaged an uninspected specimen")?;
                            goods.push(json!({"job_id":job,"part":part,"inspection":last["result"]["receipt"]}));
                        }
                        if reply["data"]["goods"] != json!(goods) {
                            return Err(
                                "packed goods differ from the current inspected specimens".into()
                            );
                        }
                    }
                    Some(id)
                } else {
                    let valid_refusal = match (tool, reply["data"]["status"].as_str()) {
                        ("inspect_quality", Some("no_finished_part")) => {
                            reply["data"] == json!({"status":"no_finished_part"})
                        }
                        ("inspect_quality", Some("rework_required")) => {
                            reply["data"]["part"].is_u64()
                        }
                        ("package_goods", Some("uninspected_or_missing_goods")) => {
                            reply["data"]["batch_id"] == batch
                        }
                        _ => false,
                    };
                    if reply["success"] != false
                        || reply["data"].get("receipt").is_some()
                        || !valid_refusal
                    {
                        return Err("physical result without a corresponding effect".into());
                    }
                    None
                };
                checks.push(json!({"job":target,"request":submit.receipt["occurrence"],"response":answer.receipt["occurrence"],"effect_id":id,"result":reply}));
            }
        }
    }
    if bound.len() != j.calls.len() {
        return Err("unmatched manufacturing effect".into());
    }
    for c in j
        .calls
        .values()
        .filter(|c| matches!(c.tool, "do_job" | "replenish_material"))
    {
        scores.take(c.emitted, c.arguments)?;
    }
    j.check_receipt_edges(&edges, &used)?;
    let peak = exclusive_use(&uses)?.peak;
    let intervals = uses
        .iter()
        .map(|([machine, tool], c)| json!([machine, tool, c.started.1, c.ended.1]))
        .collect::<Vec<_>>();
    Ok(
        json!({"deliveries":deliveries,"workstation_receipts":jobs,"quality_receipts":measures,"packing_receipts":packages,"workstation_tool_intervals":intervals,"peak":peak}),
    )
}
