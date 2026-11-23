//! Actual file/resource receives and real effects; source execution belongs to EPF.
pub(crate) mod flexible;

use crate::evidence::Result;
use crate::journal::{
    Journal,
    ReceiptTime::{ReceivedBefore, SentAfter},
    ScoreMatches, one,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let benchmark = journal.benchmark_metadata()?;
    let compiled = &journal.projection["compiled"];

    let name =
        |group: &str, key: &str| crate::projection::named_id(&compiled[group], key).map(u64::from);
    let supervisor = name("roles", "SUPERVISOR")?;
    let Journal {
        frames,
        calls,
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
    for (job, worker) in [
        ("lathe_job_a", "A"),
        ("lathe_job_b", "B"),
        ("mill_job_a", "A"),
        ("mill_job_b", "B"),
    ] {
        let agent = format!("TECHNICIAN_{worker}");
        let call = one(calls.values().filter(|call| {
            call.agent == agent && call.tool == "do_job" && call.arguments["job_id"] == job
        }))?;
        let arguments = json!({"job_id":job});
        let machine =
            one(
                crate::oracle::resources_for_call(&benchmark, &agent, ("do_job", &arguments))?
                    .into_iter(),
            )?;
        let prefix = match machine {
            "LATHE" => "Lathe",
            "MILL" => "Mill",
            _ => return Err("unknown job machine".into()),
        };
        let (at, result) = call.result;
        if *call.arguments != arguments
            || result["success"] != true
            || result["data"]
                != json!({"job_id":job,"agent":agent,"machine":machine,"status":"completed"})
        {
            return Err("manufacturing job arguments or actual result differ".into());
        }
        let actor = journal.role(&agent)?;
        let file = journal.role(&format!("{machine}_FILE_{worker}"))?;
        let resource = name("roles", machine)?;
        for (source, message) in [
            (file, format!("Request{prefix}{worker}")),
            (resource, format!("{prefix}Job{worker}")),
        ] {
            let label = name("labels", &message)? as u8;
            ReceivedBefore(call.emitted).check_only(
                journal.edge(source, actor, label),
                &mut used,
                &arguments,
            )?;
        }
        file_requests += 1;
        resource_requests += 1;
        for (target, label) in [
            (resource, format!("{prefix}Result")),
            (file, format!("File{prefix}Result{worker}")),
            (supervisor, format!("{prefix}Done{worker}")),
        ] {
            let label = name("labels", &label)? as u8;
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
    journal.benchmark_resource_use(&benchmark)?;
    let overlaps = journal.scored_overlap_pairs(|a, b| {
        a["tool"] == "do_job"
            && b["tool"] == "do_job"
            && a["result"]["machine"] != b["result"]["machine"]
    })?;
    Ok(json!({
        "actual_jobs": 4,
        "actual_reports": 1,
        "matched_effect_frame_ids": used,
        "actual_typed_file_requests": file_requests+1,
        "actual_resource_endpoint_requests": resource_requests,
        "actual_resource_endpoint_returns": returns,
        "distinct_machine_overlap_pairs": overlaps,
        "effect_scope": "unique committed file/resource requests, actual job replies and four-job report; EPF owns source execution and delegation",
    }))
}
