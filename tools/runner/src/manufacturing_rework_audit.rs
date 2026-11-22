//! Match workshop effects to individual file and equipment receives in the recorded execution.
use crate::{
    evidence::Result,
    journal::{self, Frame, Journal, ScoreMatches},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn check(history: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let benchmark = history.benchmark_metadata()?;
    let dispatcher = history.role("DISPATCHER")?;
    let inspector = history.role("INSPECTOR")?;
    let bench = history.role("BENCH")?;
    let gauge = history.role("GAUGE")?;
    let readout = history.role("READOUT")?;
    let cabinet = history.role("CABINET")?;
    let mut calls = history.calls.iter().collect::<Vec<_>>();
    calls.sort_by_key(|(_, c)| c.emitted);
    let mut spent = BTreeSet::new();
    let mut evidence = Vec::new();
    // A part, gauge reading and work order are real simulator outputs kept for correspondence.
    let mut parts: [Option<(&Value, usize)>; 6] = [None; 6];
    let mut readings: [Option<(&Value, usize)>; 6] = [None; 6];
    let mut orders: [Option<(&Value, usize)>; 6] = [None; 6];
    for (id, call) in calls {
        let args = call.arguments;
        let job = args["job_id"].as_str().ok_or("manufacturing job")?;
        let (index, agent, file, worker) = match job {
            "alpha_job_a" => (0u8, "WORKER_A", "ALPHA", "WORKER_A"),
            "beta_job_b" => (1, "WORKER_B", "BETA", "WORKER_B"),
            "gamma_job_c" => (2, "WORKER_C", "GAMMA", "WORKER_C"),
            "beta_job_a" => (3, "WORKER_A", "BETA_A", "BETA_SERVICE"),
            "gamma_job_b" => (4, "WORKER_B", "GAMMA_B", "GAMMA_SERVICE"),
            "alpha_job_c" => (5, "WORKER_C", "ALPHA_C", "ALPHA_SERVICE"),
            _ => return Err("unknown manufacturing job".into()),
        };
        let i = usize::from(index);
        let worker = history.role(worker)?;
        let file = history.role(file)?;
        let order_sources: BTreeSet<_> = history
            .contracts
            .values()
            .filter(|c| u64::from(c.target) == file && c.label == 36)
            .map(|c| u64::from(c.source))
            .collect();
        let order = journal::one(order_sources.into_iter())?;
        let (reply_at, result) = call.result;
        let tool = call.tool;
        let expected_agent = match tool {
            "do_job" => agent,
            "inspect_quality" => "INSPECTOR",
            "dispatch_rework" => "DISPATCHER",
            _ => return Err("unexpected workshop effect".into()),
        };
        if call.agent != expected_agent {
            return Err("workshop effect executed for the wrong participant".into());
        }
        score_matches.take_unique(call.emitted, args)?;
        let mut matched = Vec::new();
        // Pick the next unconsumed occurrence on this logical edge. Equal arguments can recur.
        let mut frame = |from: u64,
                         to: u64,
                         label: u8,
                         value: Option<&Value>,
                         after: Option<usize>,
                         before: Option<usize>|
         -> Result<&Frame> {
            let edge = (from, to, label);
            let (fid, f) = history
                .frames
                .iter()
                .filter(|(n, f)| {
                    !spent.contains(*n)
                        && f.direction(from, to)
                        && f.logical_label == label
                        && match value {
                            Some(expected) => f.value().is_ok_and(|v| v == *expected),
                            None => f.bytes.is_empty(),
                        }
                })
                .min_by_key(|(_, f)| f.sent)
                .ok_or_else(|| format!("missing {job} {tool} frame {edge:?}"))?;
            if after.is_some_and(|a| f.sent <= a) || before.is_some_and(|b| f.received >= b) {
                return Err(format!("out-of-order {job} {tool} frame {edge:?}").into());
            }
            spent.insert(*fid);
            matched.push(*fid);
            Ok(f)
        };
        match tool {
            "do_job" => {
                let equipment =
                    crate::oracle::resources_for_call(&benchmark, call.agent, (tool, args))?;
                let cabinet_required = equipment.contains(&"TOOL_CABINET");
                let station =
                    journal::one(equipment.iter().filter_map(|r| r.strip_prefix("STATION_")))?;
                if equipment.len() != 1 + usize::from(cabinet_required) {
                    return Err("unexpected workshop equipment assignment".into());
                }
                let machine = history.role(&format!("{station}_MACHINE"))?;
                let part = &result["data"]["part"];
                let previous = parts[i];
                if args != &json!({"job_id":job})
                    || result["success"] != true
                    || part["job_id"] != job
                    || part["worker"] != agent
                    || part["station"] != format!("STATION_{station}")
                    || part["attempt"].as_u64()
                        != Some(
                            previous
                                .map_or(0, |(p, _)| p["attempt"].as_u64().unwrap_or(0))
                                .checked_add(1)
                                .ok_or("part attempt overflow")?,
                        )
                    || part["artifact_id"] != format!("part/{job}/{}", part["attempt"])
                    || (previous.is_some() && orders[i].is_none())
                    || result["data"]["rework_order"]
                        != *orders[i]
                            .map(|(o, _)| &o["data"]["order"])
                            .unwrap_or(&Value::Null)
                {
                    return Err(
                        "manufactured part differs from the submission or its rework order".into(),
                    );
                }
                let admission = frame(
                    file,
                    worker,
                    35,
                    Some(args),
                    orders[i].map(|(_, at)| at),
                    Some(call.emitted),
                )?
                .received;
                let claim = frame(
                    worker,
                    history.role(&format!("{station}_OWNER"))?,
                    index,
                    Some(args),
                    Some(admission),
                    Some(call.emitted),
                )?
                .received;
                let drive = history.role(&format!("{station}_DRIVE"))?;
                let input = frame(
                    machine,
                    drive,
                    if cabinet_required { 10 } else { 20 },
                    Some(args),
                    Some(claim),
                    Some(call.emitted),
                )?
                .received;
                let equipment_result = if cabinet_required {
                    let demand = frame(
                        drive,
                        cabinet,
                        index,
                        Some(args),
                        Some(input),
                        Some(call.emitted),
                    )?
                    .received;
                    let tools = [history.role("TOOL_0")?, history.role("TOOL_1")?];
                    let physical = journal::one(tools.into_iter().filter(|&t| {
                        history.frames.values().any(|f| {
                            f.direction(t, drive)
                                && u64::from(f.logical_label) == t
                                && f.sent > demand
                                && f.received < call.emitted
                                && f.value().is_ok_and(|v| v == *args)
                        })
                    }))?;
                    let label = u8::try_from(physical)?;
                    frame(
                        physical,
                        drive,
                        label,
                        Some(args),
                        Some(demand),
                        Some(call.emitted),
                    )?;
                    frame(drive, physical, label, Some(result), Some(reply_at), None)?.received
                } else {
                    reply_at
                };
                let returned = frame(
                    drive,
                    machine,
                    21,
                    Some(result),
                    Some(equipment_result),
                    None,
                )?
                .received;
                frame(worker, file, 21, Some(result), Some(returned), None)?;
                let sample = frame(
                    worker,
                    bench,
                    u8::try_from(file)?,
                    Some(part),
                    Some(returned),
                    None,
                )?;
                // Locate the material file by its WASI open, then resolve
                // the unique data contract from this producer before inspecting its bytes.
                let job_path = format!("service/parts/{job}");
                let readers: BTreeSet<_> = history
                    .frames
                    .values()
                    .filter_map(|f| {
                        (f.logical_label == hibana_wasip1_runtime::protocol::LABEL_WASI_PATH_OPEN
                            && f.validate::<hibana_wasip1_runtime::protocol::PathOpenReq>()
                                .is_ok()
                            && ["service/parts", &job_path]
                                .iter()
                                .any(|path| journal::file::same_path(&f.bytes[14..], path)))
                        .then_some(f.source)
                    })
                    .collect();
                let deliveries: BTreeSet<_> = history
                    .contracts
                    .values()
                    .filter(|c| {
                        u64::from(c.source) == worker
                            && readers.contains(&u64::from(c.target))
                            && matches!(c.payload, crate::projection::ProjectedPayload::Wire(_))
                    })
                    .map(|c| (u64::from(c.target), c.label))
                    .collect();
                let (reader, label) = journal::one(deliveries.into_iter())?;
                frame(worker, reader, label, Some(part), Some(returned), None)?;
                parts[i] = Some((part, sample.received));
                readings[i] = None;
                orders[i] = None;
            }
            "inspect_quality" => {
                let (part, produced) = parts[i].ok_or("inspection without a manufactured part")?;
                if produced >= call.emitted
                    || args != &json!({"job_id":job})
                    || result["data"]["input_part"] != *part
                    || readings[i].is_some()
                    || result["data"]["receipt"].as_str().is_none_or(str::is_empty)
                {
                    return Err("wrong or repeated inspected part".into());
                }
                let presented = frame(
                    inspector,
                    bench,
                    index,
                    Some(args),
                    Some(parts[i].ok_or("inspection without manufacture")?.1),
                    Some(call.emitted),
                )?
                .received;
                frame(
                    gauge,
                    readout,
                    index,
                    Some(args),
                    Some(presented),
                    Some(call.emitted),
                )?;
                let actual =
                    frame(readout, gauge, 34, Some(result), Some(reply_at), None)?.received;
                frame(gauge, inspector, 34, Some(result), Some(actual), None)?;
                let approved = result["success"].as_bool().ok_or("missing gauge verdict")?;
                let schemas = [
                    0xac11_3100 | u32::from(index),
                    0xac11_3000 | (u32::from(index) << 1) | u32::from(approved),
                ];
                let verdict_labels: BTreeSet<_> = history.contracts.values()
                    .filter(|c| u64::from(c.source) == bench && u64::from(c.target) == worker
                        && matches!(c.payload, crate::projection::ProjectedPayload::Wire(s) if schemas.contains(&s)))
                    .map(|c| c.label)
                    .collect();
                let verdict_label = journal::one(verdict_labels.into_iter())?;
                let measured = frame(
                    bench,
                    worker,
                    verdict_label,
                    Some(result),
                    Some(actual),
                    None,
                )?
                .received;
                if approved {
                    frame(order, file, 36, Some(result), Some(measured), None)?;
                }
                let closed = json!({"closed":job});
                let delivered = frame(
                    if approved { order } else { worker },
                    dispatcher,
                    26,
                    Some(if approved { &closed } else { result }),
                    Some(measured),
                    None,
                )?
                .received;
                readings[i] = Some((result, delivered));
            }
            "dispatch_rework" => {
                let (failed, delivered) = readings[i].ok_or("dispatch without inspection")?;
                if failed["success"] != false
                    || orders[i].is_some()
                    || result["success"] != true
                    || result["data"]["input_part"] != failed["data"]["input_part"]
                    || result["data"]["inspection"] != failed["data"]["receipt"]
                    || result["data"]["worker"] != agent
                    || result["data"]["reason"] != *args.get("reason").unwrap_or(&json!(""))
                    || result["data"]["order"].as_str().is_none_or(str::is_empty)
                {
                    return Err("wrong or reused dispatch verdict".into());
                }
                frame(
                    dispatcher,
                    order,
                    27,
                    Some(args),
                    Some(delivered),
                    Some(call.emitted),
                )?;
                frame(order, dispatcher, index, Some(result), Some(reply_at), None)?;
                let delivered =
                    frame(order, file, 36, Some(result), Some(reply_at), None)?.received;
                orders[i] = Some((result, delivered));
            }
            _ => unreachable!(),
        }
        evidence.push(
            json!({"rpc_id":id,"agent":expected_agent,"tool":tool,"job":job,"frames":matched,
                   "effect_start_row":call.started.0,"effect_end_row":call.ended.0}),
        );
    }
    let station_exits = [
        history.role("ALPHA_DRIVE")?,
        history.role("BETA_DRIVE")?,
        history.role("GAMMA_DRIVE")?,
    ];
    history.check_application_data(|id, f| {
        use hibana::runtime::wire::WirePayload;
        spent.contains(&id)
            || (f.payload == crate::projection::ProjectedPayload::Wire(i32::SCHEMA_ID)
                && (f.logical_label == 241 || station_exits.contains(&u64::from(f.logical_label)))
                && f.bytes == 0i32.to_be_bytes())
    })?;
    history.benchmark_resource_use(&benchmark)?;
    if history.simulator_complete
        != readings
            .iter()
            .all(|r| r.is_some_and(|(r, _)| r["success"] == true))
    {
        return Err("business score differs from the six gauged parts".into());
    }
    Ok(json!({
        "effects": evidence,
    }))
}
