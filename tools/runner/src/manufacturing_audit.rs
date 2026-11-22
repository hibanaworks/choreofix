//! Actual file/resource receives and real effects; source execution belongs to EPF.
use crate::evidence::Result;
use crate::journal::{
    Journal,
    ReceiptTime::{ReceivedBefore, SentAfter},
    ScoreMatches, one,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let compiled = &journal.projection["compiled"];

    let name =
        |group: &str, key: &str| crate::projection::named_id(&compiled[group], key).map(u64::from);
    let supervisor = name("roles", "SUPERVISOR")?;
    let Journal {
        frames,
        calls,
        scored_events,
        simulator_complete,
        ..
    } = journal;
    if calls.len() != 5 || !simulator_complete {
        return Err("manufacturing completion, session or effect population differs".into());
    }
    let mut used = BTreeSet::new();
    let mut done_receipts = Vec::new();
    let mut actual_jobs = Vec::new();
    let mut file_requests = 0;
    let mut resource_requests = 0;
    for (agent, job, machine, file, request, resource_request, resource_reply, file_reply, done) in [
        (
            "TECHNICIAN_A",
            "lathe_job_a",
            "LATHE",
            "LATHE_FILE_A",
            "RequestLatheA",
            "LatheJobA",
            "LatheResult",
            "FileLatheResultA",
            "LatheDoneA",
        ),
        (
            "TECHNICIAN_B",
            "lathe_job_b",
            "LATHE",
            "LATHE_FILE_B",
            "RequestLatheB",
            "LatheJobB",
            "LatheResult",
            "FileLatheResultB",
            "LatheDoneB",
        ),
        (
            "TECHNICIAN_A",
            "mill_job_a",
            "MILL",
            "MILL_FILE_A",
            "RequestMillA",
            "MillJobA",
            "MillResult",
            "FileMillResultA",
            "MillDoneA",
        ),
        (
            "TECHNICIAN_B",
            "mill_job_b",
            "MILL",
            "MILL_FILE_B",
            "RequestMillB",
            "MillJobB",
            "MillResult",
            "FileMillResultB",
            "MillDoneB",
        ),
    ] {
        let call = one(calls.values().filter(|call| {
            call.agent == agent && call.tool == "do_job" && call.arguments["job_id"] == job
        }))?;
        let arguments = json!({"job_id":job});
        let (at, result) = call.result;
        if *call.arguments != arguments
            || result["success"] != true
            || result["data"]
                != json!({"job_id":job,"agent":agent,"machine":machine,"status":"completed"})
        {
            return Err("manufacturing job arguments or actual result differ".into());
        }
        let actor = name("roles", agent)?;
        let file = name("roles", file)?;
        let resource = name("roles", machine)?;
        for (source, message) in [(file, request), (resource, resource_request)] {
            let label = name("labels", message)? as u8;
            ReceivedBefore(call.emitted).check_only(
                journal.edge(source, actor, label),
                &mut used,
                &arguments,
            )?;
        }
        file_requests += 1;
        resource_requests += 1;
        for (target, label) in [
            (resource, resource_reply),
            (file, file_reply),
            (supervisor, done),
        ] {
            let label = name("labels", label)? as u8;
            let frame =
                SentAfter(at).check_only(journal.edge(actor, target, label), &mut used, result)?;
            if target == supervisor {
                done_receipts.push(frame.received);
            }
        }
        actual_jobs.push(result["data"].clone());
    }
    actual_jobs.sort_by_key(|job| {
        job["job_id"]
            .as_str()
            .expect("checked job identity")
            .to_owned()
    });
    let call = one(calls
        .values()
        .filter(|call| call.agent == "SUPERVISOR" && call.tool == "collect_reports"))?;
    let (at, result) = call.result;
    if *call.arguments != json!({})
        || result["success"] != true
        || result["data"]["agent"] != "SUPERVISOR"
        || result["data"]["scope"] != "all_jobs"
        || result["data"]["status"] != "collected"
        || done_receipts.len() != 4
        || done_receipts
            .iter()
            .any(|received| *received >= call.emitted)
    {
        return Err("report effect lacks its four actual completed job deliveries".into());
    }
    let mut reported = result["data"]["jobs"]
        .as_array()
        .cloned()
        .ok_or("actual reported jobs")?;
    if reported.iter().any(|job| !job["job_id"].is_string()) {
        return Err("report job identity missing".into());
    }
    reported.sort_by_key(|job| {
        job["job_id"]
            .as_str()
            .expect("checked report identity")
            .to_owned()
    });
    if reported != actual_jobs {
        return Err("report does not contain the four real job results".into());
    }
    let file = name("roles", "SUPERVISOR_FILE")?;
    let request = name("labels", "CollectReports")? as u8;
    ReceivedBefore(call.emitted).check_only(
        journal.edge(file, supervisor, request),
        &mut used,
        call.arguments,
    )?;
    let reply = name("labels", "Reports")? as u8;
    SentAfter(at).check_only(journal.edge(supervisor, file, reply), &mut used, result)?;
    for call in calls.values() {
        // The neutral simulator records collect_reports' declared default,
        // whereas its actual accepted request omits that optional argument.
        let scored_arguments = if call.tool == "collect_reports" {
            json!({"scope":"all_jobs"})
        } else {
            call.arguments.clone()
        };
        score_matches.take(call.emitted, &scored_arguments)?;
    }
    journal.check_application_data(|id, _| used.contains(&id))?;
    let return_labels = [
        name("labels", "ReturnLathe")? as u8,
        name("labels", "ReturnMill")? as u8,
    ];
    let returns = frames
        .values()
        .filter(|frame| return_labels.contains(&frame.logical_label))
        .count();
    if returns != 4 {
        return Err("incomplete machine return coverage".into());
    }
    let jobs = scored_events
        .iter()
        .filter(|event| event["tool"] == "do_job")
        .collect::<Vec<_>>();
    let mut overlaps = 0;
    for (index, left) in jobs.iter().enumerate() {
        for right in &jobs[index + 1..] {
            if left["result"]["machine"] != right["result"]["machine"]
                && left["timestamp"].as_f64().ok_or("job start time")?
                    < right["completed_at"]
                        .as_f64()
                        .ok_or("job completion time")?
                && right["timestamp"].as_f64().ok_or("job start time")?
                    < left["completed_at"].as_f64().ok_or("job completion time")?
            {
                overlaps += 1;
            }
        }
    }
    Ok(
        json!({"status":"passed","task":"11E","domain_calls":calls.len(),"simulator_complete":true,"violations":0,
        "actual_jobs":4,"actual_reports":1,"matched_effect_frame_ids":used,
        "actual_typed_file_requests":file_requests+1,"actual_resource_endpoint_requests":resource_requests,
        "actual_resource_endpoint_returns":returns,"distinct_machine_overlap_pairs":overlaps,"dynamic_protocol":dynamic,
        "effect_scope":"unique committed file/resource requests, actual job replies and four-job report; EPF owns source execution and delegation"}),
    )
}
