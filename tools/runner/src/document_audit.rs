//! Actual document requests, material and receipts; EPF checks source execution.
use crate::{
    evidence::Result,
    journal::{
        Call, Journal,
        ReceiptTime::{ReceivedBefore, SentAfter},
        ScoreMatches,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CHAPTERS: [&str; 2] = ["CHAPTER_1", "CHAPTER_2"];

fn snapshot(calls: &[&Call], before: usize) -> Result<Value> {
    let mut completed = calls
        .iter()
        .filter(|call| call.result.0 < before)
        .copied()
        .collect::<Vec<_>>();
    completed.sort_by_key(|call| call.result.0);
    let mut material = json!({"sections":{},"references":{}});
    for call in completed {
        let tool = call.tool;
        let category = match tool {
            "write_section" | "revise_section" => "sections",
            "update_references" => "references",
            _ => continue,
        };
        let (_, result) = call.result;
        let chapter = call.arguments["section_name"]
            .as_str()
            .filter(|name| CHAPTERS.contains(name))
            .ok_or("material chapter")?;
        if result["success"] != true
            || !result["data"]["artifact"]["id"].is_string()
            || !result["data"]["artifact"]["content"].is_string()
        {
            return Err("material lacks its actual successful result".into());
        }
        material[category][chapter] = result["data"]["artifact"].clone();
    }
    Ok(material)
}

pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];

    let name =
        |group: &str, key: &str| crate::projection::named_id(&compiled[group], key).map(u64::from);
    let service = name("roles", "DOCUMENT_SERVICE")?;
    let document = name("roles", "DOCUMENT")?;
    let editor = name("roles", "EDITOR")?;
    let writer_a = name("roles", "WRITER_A")?;
    let editor_file = name("roles", "ALLOCATION_FILE")?;
    let writer_b = name("roles", "WRITER_B")?;
    let file_a = name("roles", "A_FILE")?;
    let file_b = name("roles", "B_FILE")?;
    let edge = |from, to, message: &str| {
        crate::projection::named_id(&compiled["labels"], message)
            .map(|label| journal.edge(from, to, label))
    };
    let Journal {
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.is_empty() || !simulator_complete {
        return Err("document session or completion differs".into());
    }
    let ordered = journal.issued_calls();
    let mut used = BTreeSet::new();
    let mut resources = 0;
    let mut reviews = 0;
    let mut publications = 0;
    let mut material_ids = BTreeSet::new();
    let mut review_ids = BTreeSet::new();
    for call in &ordered {
        let agent = call.agent;
        let tool = call.tool;
        let args = call.arguments;
        let (result_at, result) = call.result;
        let actor = name("roles", agent)?;
        let (file, chapter) = match agent {
            "WRITER_A" => ("A_FILE", CHAPTERS[0]),
            "WRITER_B" => ("B_FILE", CHAPTERS[1]),
            "EDITOR" => ("ALLOCATION_FILE", ""),
            _ => return Err("unassigned document actor".into()),
        };
        let file = name("roles", file)?;
        let object = args.as_object().ok_or("document arguments")?;
        let primary = if tool == "combine_sections" {
            "sections"
        } else {
            "section_name"
        };
        let optional = match tool {
            "write_section" => Some("content_notes"),
            "revise_section" => Some("feedback"),
            _ => None,
        };
        if !args[primary].is_string()
            || object.iter().any(|(key, value)| {
                !value.is_string() || (key != primary && Some(key.as_str()) != optional)
            })
        {
            return Err("document argument codec differs".into());
        }
        let scope = args["section_name"].as_str().unwrap_or("");
        let (admission, request, reply, target) = match (agent, tool) {
            ("WRITER_A", "write_section") if scope == chapter => {
                (Some("WriteA"), "WriteOnDocument", "Written", document)
            }
            ("WRITER_B", "write_section") if scope == chapter => {
                (Some("WriteB"), "WriteOnDocument", "Written", document)
            }
            ("WRITER_A", "revise_section") if CHAPTERS.contains(&scope) => {
                (Some("ReviseA"), "ReviseOnDocument", "Revised", document)
            }
            ("WRITER_B", "revise_section") if CHAPTERS.contains(&scope) => {
                (Some("ReviseB"), "ReviseOnDocument", "Revised", document)
            }
            ("WRITER_A", "update_references") if scope == chapter => {
                (None, "ReferencesA", "ReferencedA", file)
            }
            ("WRITER_B", "update_references") if scope == chapter => {
                (None, "ReferencesB", "ReferencedB", file)
            }
            ("EDITOR", "review_sections") if scope == CHAPTERS[0] => {
                (None, "ReviewA", "ReviewedA", file)
            }
            ("EDITOR", "review_sections") if scope == CHAPTERS[1] => {
                (None, "ReviewB", "ReviewedB", file)
            }
            ("EDITOR", "combine_sections") => {
                (Some("Combine"), "CombineOnDocument", "Combined", document)
            }
            _ => return Err("unassigned document effect".into()),
        };
        let request =
            ReceivedBefore(call.emitted).check(edge(target, service, request)?, &mut used, args)?;
        if let Some(admission) = admission {
            resources += 1;
            let sender = if tool == "combine_sections" {
                actor
            } else {
                file
            };
            let admitted = ReceivedBefore(call.emitted).check(
                edge(sender, service, admission)?.filter(|(_, frame)| frame.sent < request.sent),
                &mut used,
                args,
            )?;
            if tool == "revise_section" {
                let labels = if agent == "WRITER_A" {
                    ["RequestReconsiderA", "ReconsiderA"]
                } else {
                    ["RequestReconsiderB", "ReconsiderB"]
                };
                let (id, chosen) = edge(editor_file, editor, labels[0])?
                    .filter(|(_, frame)| frame.received < admitted.sent)
                    .max_by_key(|(_, frame)| frame.received)
                    .ok_or("revision lacks an actual reconsideration request")?;
                let actual_review = ordered
                    .iter()
                    .filter(|review| {
                        review.tool == "review_sections"
                            && review.arguments["section_name"] == chapter
                            && review.result.0 < chosen.sent
                    })
                    .max_by_key(|review| review.result.0)
                    .ok_or("reconsideration lacks its actual review")?;
                let (_, actual_review) = actual_review.result;
                if chosen.value()? != json!({"review_id":actual_review["data"]["review_id"]})
                    || actual_review["data"]["input_snapshot"] != snapshot(&ordered, call.emitted)?
                    || !used.insert(*id)
                {
                    return Err("reconsideration reused or altered its current review".into());
                }
                ReceivedBefore(admitted.sent).check(
                    edge(editor, service, labels[1])?
                        .filter(|(_, frame)| frame.sent > chosen.received),
                    &mut used,
                    actual_review,
                )?;
                let notices = if agent == "WRITER_A" {
                    ["RevisionReviewA", "RevisionReviewAForB"]
                } else {
                    ["RevisionReviewBForA", "RevisionReviewB"]
                };
                for (writer, file, notice, feedback) in [
                    (writer_a, file_a, notices[0], "FeedbackA"),
                    (writer_b, file_b, notices[1], "FeedbackB"),
                ] {
                    let delivered = SentAfter(chosen.received).check(
                        edge(editor, writer, notice)?,
                        &mut used,
                        actual_review,
                    )?;
                    SentAfter(delivered.received).check(
                        edge(writer, file, feedback)?,
                        &mut used,
                        actual_review,
                    )?;
                }
            }
            if matches!(tool, "write_section" | "revise_section") {
                let message = match (agent, tool) {
                    ("WRITER_A", "write_section") => "WriteArgumentsA",
                    ("WRITER_B", "write_section") => "WriteArgumentsB",
                    ("WRITER_A", "revise_section") => "RevisionArgumentsA",
                    ("WRITER_B", "revise_section") => "RevisionArgumentsB",
                    _ => unreachable!(),
                };
                ReceivedBefore(request.sent).check(
                    edge(service, actor, message)?
                        .filter(|(_, frame)| frame.sent > admitted.received),
                    &mut used,
                    args,
                )?;
            } else {
                ReceivedBefore(admitted.sent).check(
                    edge(editor_file, editor, "CombineInput")?,
                    &mut used,
                    args,
                )?;
            }
        }
        let reply = SentAfter(result_at).check(edge(service, target, reply)?, &mut used, result)?;
        let mut delivered = |from, to, message, after| -> Result<usize> {
            Ok(SentAfter(after)
                .check(edge(from, to, message)?, &mut used, result)?
                .received)
        };
        match tool {
            "write_section" => {
                let (copy, material) = if actor == writer_a {
                    ("WriteResultA", "MaterialA")
                } else {
                    ("WriteResultB", "MaterialB")
                };
                delivered(actor, file, copy, reply.received)?;
                delivered(service, editor, material, result_at)?;
            }
            "revise_section" => {
                let (copy, ack) = if actor == writer_a {
                    ("RevisionResultA", "RevisionAckA")
                } else {
                    ("RevisionResultB", "RevisionAckB")
                };
                delivered(actor, file, copy, reply.received)?;
                let updated = delivered(service, editor, "UpdatedDocument", result_at)?;
                delivered(editor, editor_file, ack, updated)?;
            }
            "review_sections" => {
                let message = if scope == CHAPTERS[0] {
                    "ReviewEvidenceA"
                } else {
                    "ReviewEvidenceB"
                };
                delivered(service, editor, message, result_at)?;
            }
            "update_references" => {
                let message = if actor == writer_a {
                    "ReferenceMaterialA"
                } else {
                    "ReferenceMaterialB"
                };
                delivered(service, editor, message, result_at)?;
            }
            "combine_sections" => {
                let published = delivered(writer_a, editor, "CombinedForEditor", reply.received)?;
                delivered(writer_a, file_a, "FeedbackA", reply.received)?;
                delivered(editor, editor_file, "CombinedReply", published)?;
                let finished = delivered(editor, writer_b, "FinishedB", published)?;
                delivered(writer_b, file_b, "FeedbackB", finished)?;
            }
            _ => unreachable!(),
        }
        score_matches.take(call.emitted, args)?;
        if result["data"]["agent"] != agent {
            return Err("document result actor differs".into());
        }
        match tool {
            "write_section" | "revise_section" | "update_references" => {
                let data = &result["data"];
                if result["success"] != true
                    || data["section"] != scope
                    || !data["artifact"]["content"].is_string()
                    || !material_ids.insert(
                        data["artifact"]["id"]
                            .as_str()
                            .ok_or("material identity")?
                            .to_owned(),
                    )
                {
                    return Err("document material altered or reused".into());
                }
            }
            "review_sections" => {
                reviews += 1;
                let current = snapshot(&ordered, call.emitted)?;
                if CHAPTERS.iter().any(|name| {
                    !current["sections"][name]["id"].is_string()
                        || !current["references"][name]["id"].is_string()
                }) || result["data"]["input_snapshot"] != current
                    || result["data"]["scope"] != scope
                    || !result["success"].is_boolean()
                    || result["data"]["status"]
                        != if result["success"] == true {
                            "reviewed"
                        } else {
                            "needs_revision"
                        }
                    || !review_ids.insert(
                        result["data"]["review_id"]
                            .as_str()
                            .ok_or("review identity")?
                            .to_owned(),
                    )
                {
                    return Err("review differs from its complete current material".into());
                }
            }
            "combine_sections" => {
                publications += 1;
                let mut chapters = args["sections"]
                    .as_str()
                    .ok_or("combined chapters")?
                    .split(',')
                    .map(str::trim)
                    .collect::<Vec<_>>();
                chapters.sort_unstable();
                let current = snapshot(&ordered, call.emitted)?;
                let mut actual = result["data"]["sections"]
                    .as_array()
                    .ok_or("published chapters")?
                    .iter()
                    .map(|s| s.as_str().ok_or("published chapter"))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                actual.sort_unstable();
                if chapters != CHAPTERS
                    || actual != CHAPTERS
                    || result["success"] != true
                    || result["data"]["input_snapshot"] != current
                    || !result["data"]["artifact_id"].is_string()
                {
                    return Err("published document differs from current material".into());
                }
                for (scope, confirmation) in CHAPTERS
                    .into_iter()
                    .zip(["FinalApprovedA", "FinalApprovedB"])
                {
                    let review = ordered
                        .iter()
                        .filter(|review| {
                            review.tool == "review_sections"
                                && review.arguments["section_name"] == scope
                                && review.result.0 < call.emitted
                        })
                        .max_by_key(|review| review.result.0)
                        .ok_or("publication without actual review")?;
                    let (at, value) = review.result;
                    if value["success"] != true
                        || value["data"]["input_snapshot"] != current
                        || result["data"]["review_receipts"][scope] != value["data"]["review_id"]
                    {
                        return Err("publication reused a stale or negative review".into());
                    }
                    ReceivedBefore(call.emitted).check(
                        edge(editor, service, confirmation)?.filter(|(_, frame)| frame.sent > at),
                        &mut used,
                        value,
                    )?;
                }
                ReceivedBefore(call.emitted).check(
                    edge(editor, writer_a, "CombineForward")?
                        .filter(|(_, frame)| frame.sent < request.sent),
                    &mut used,
                    args,
                )?;
            }
            _ => unreachable!(),
        }
    }
    if publications != 1 {
        return Err("unmatched effect or repeated publication".into());
    }
    let first_write = ordered
        .iter()
        .find(|call| call.tool == "write_section")
        .ok_or("missing first writer")?;
    let allocation = json!({"first_writer": first_write.agent});
    let choice = ReceivedBefore(first_write.emitted).check(
        edge(editor_file, service, "Allocate")?,
        &mut used,
        &allocation,
    )?;
    SentAfter(choice.received).check(
        edge(service, editor_file, "AllocationAccepted")?,
        &mut used,
        &allocation,
    )?;
    journal.check_application_data(|id, _| used.contains(&id))?;
    Ok(
        json!({"dynamic_protocol":dynamic,"status":"passed","task":"7E","domain_calls":calls.len(),
        "actual_resource_endpoint_requests":resources,"actual_review_requests":reviews,
        "simulator_complete":true,"violations":0,"matched_effect_frame_ids":used,
        "effect_scope":"one-use actual admitted requests and replies; current chapter/reference material; completed matching review receipts at publication"}),
    )
}
