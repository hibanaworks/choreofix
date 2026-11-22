//! Actual report requests, content and results; EPF checks source execution.
//! Effect boundaries use checked Endpoint receives. Queued transport log rows
//! do not establish source ordering or the time at which a request was accepted.
use crate::{
    evidence::{Result, save},
    journal::{Call, Journal, ScoreMatches, one, submission::EffectFrames},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn name(compiled: &Value, group: &str, key: &str) -> Result<u64> {
    compiled[group][key]
        .as_u64()
        .filter(|value| *value <= 255)
        .ok_or_else(|| format!("missing compiled {group} {key}").into())
}
fn target<'a>(call: &Call<'a>) -> Result<&'a str> {
    let key = match call.tool {
        "research_topic" => "topic",
        "write_section" | "revise_section" | "update_references" | "review_sections" => {
            "section_name"
        }
        "combine_sections" => "sections",
        _ => return Err("unknown report effect".into()),
    };
    call.arguments[key]
        .as_str()
        .ok_or_else(|| "missing report target".into())
}
fn sections(value: &str) -> Vec<&str> {
    value.split(',').map(str::trim).collect()
}
fn assignment(call: &Call, fixture: &Value) -> Result<()> {
    let tool = call.tool;
    let schema = fixture["tool_schemas"]
        .as_array()
        .ok_or("original report schemas")?
        .iter()
        .map(|item| &item["function"])
        .find(|item| item["name"] == tool)
        .ok_or("unknown original report tool")?;
    if !schema["agent_ids"]
        .as_array()
        .ok_or("original tool participants")?
        .iter()
        .any(|agent| agent == call.agent)
    {
        return Err("report tool belongs to another participant".into());
    }
    let arguments = call.arguments.as_object().ok_or("report argument object")?;
    let parameters = &schema["parameters"];
    if parameters["required"]
        .as_array()
        .ok_or("required original arguments")?
        .iter()
        .any(|key| key.as_str().is_none_or(|key| !arguments.contains_key(key)))
        || arguments.iter().any(|(key, value)| {
            parameters["properties"][key]["type"] != "string" || !value.is_string()
        })
    {
        return Err("report arguments differ from the recorded schema".into());
    }
    let actor = fixture["fixtures"]
        .as_array()
        .ok_or("report participants")?
        .iter()
        .find(|actor| actor["agent"] == call.agent)
        .ok_or("unknown report participant")?;
    for expected in actor["calls"]
        .as_array()
        .ok_or("original report assignments")?
        .iter()
        .filter(|expected| expected["tool"] == tool)
    {
        if tool == "combine_sections" {
            let mut actual = sections(target(call)?);
            let mut expected = sections(
                expected["arguments"]["sections"]
                    .as_str()
                    .ok_or("original report sections")?,
            );
            actual.sort_unstable();
            expected.sort_unstable();
            if actual == expected {
                return Ok(());
            }
        } else if expected["arguments"]
            .as_object()
            .ok_or("original report argument object")?
            .iter()
            .all(|(key, value)| call.arguments[key] == *value)
        {
            return Ok(());
        }
    }
    Err("report target differs from its original assignment".into())
}

// Evidence consumption, never application authority or protocol progress.

fn material(calls: &[&Call], before: usize) -> Result<Value> {
    let mut completed = calls
        .iter()
        .copied()
        .filter(|call| call.result.0 < before)
        .collect::<Vec<_>>();
    completed.sort_by_key(|call| call.result.0);
    let mut snapshot = json!({"sections":{},"references":{}});
    for call in completed {
        let category = match call.tool {
            "write_section" | "revise_section" => "sections",
            "update_references" => "references",
            _ => continue,
        };
        let scope = target(call)?;
        let (_, result) = call.result;
        if !matches!(scope, "section_a" | "section_b")
            || result["success"] != true
            || !result["data"]["artifact"]["id"].is_string()
            || !result["data"]["artifact"]["content"].is_string()
        {
            return Err("report material lacks its actual successful artifact".into());
        }
        snapshot[category][scope] = result["data"]["artifact"].clone();
    }
    Ok(snapshot)
}
fn scoped(snapshot: &Value, scope: &str) -> Value {
    json!({"sections":{scope:snapshot["sections"][scope]},"references":{scope:snapshot["references"][scope]}})
}
pub(crate) fn check(journal: &Journal, score_matches: &mut ScoreMatches) -> Result<Value> {
    let dynamic = journal.execution;
    let artifact = journal.projection;
    let compiled = &artifact["compiled"];
    let fixture = journal.fixture();
    let actors = journal.participants;

    let Journal {
        calls,
        simulator_complete,
        ..
    } = journal;
    if calls.is_empty() || !simulator_complete {
        return Err("report session or actual outcome differs".into());
    }
    let role = |key| name(compiled, "roles", key);
    let label = |key| name(compiled, "labels", key);
    let (a, b, editor, doc, doc_service, db, db_service) = (
        role("RESEARCHER_A")?,
        role("RESEARCHER_B")?,
        role("EDITOR")?,
        role("DOCUMENT")?,
        role("DOCUMENT_SERVICE")?,
        role("DATABASE")?,
        role("DATABASE_SERVICE")?,
    );
    let initial_doc = role("INITIAL_DOCUMENT")?;
    let ordered = journal.issued_calls();
    let mut receipts = EffectFrames::new(journal);
    let mut resource_requests = 0;
    let mut review_count = 0;
    let mut publications = 0;
    for call in &ordered {
        assignment(call, fixture)?;
        let agent = call.agent;
        let tool = call.tool;
        let args = call.arguments;
        let (_, result) = call.result;
        let actor = role(agent)?;
        let (file, section) = match agent {
            "RESEARCHER_A" => (role("A_FILE")?, "section_a"),
            "RESEARCHER_B" => (role("B_FILE")?, "section_b"),
            "EDITOR" => (role("EDITOR_FILE")?, ""),
            _ => return Err("unassigned report actor".into()),
        };
        if tool != "review_sections" && result["success"] != true {
            return Err("unexpected report effect failure".into());
        }
        match tool {
            "research_topic" => {
                let research = actor;
                let request_label = label(if agent == "RESEARCHER_A" {
                    "ResearchA"
                } else {
                    "ResearchB"
                })?;
                let research_result_label = label("ResearchResult")?;
                receipts.request((file, research, request_label), None, call)?;
                receipts.reply((research, file, research_result_label), call)?;
                if !result["data"]["artifact"]["id"].is_string() {
                    return Err("research result lacks its actual request and artifact".into());
                }
            }
            "write_section" | "revise_section" | "update_references" | "combine_sections" => {
                let (
                    resource,
                    service,
                    request_name,
                    admitted_name,
                    forward_name,
                    result_name,
                    file_result,
                ) = match (agent, tool) {
                    ("RESEARCHER_A", "write_section") => (
                        doc,
                        initial_doc,
                        "WriteOnDocument",
                        "WriteA",
                        Some("WriteArgumentsA"),
                        "DocumentResult",
                        "WriteResultA",
                    ),
                    ("RESEARCHER_B", "write_section") => (
                        doc,
                        initial_doc,
                        "WriteOnDocument",
                        "WriteB",
                        Some("WriteArgumentsB"),
                        "DocumentResult",
                        "WriteResultB",
                    ),
                    ("RESEARCHER_A", "revise_section") => (
                        doc,
                        doc_service,
                        "ReviseOnDocument",
                        "ReviseA",
                        Some("RevisionArgumentsA"),
                        "DocumentResult",
                        "RevisionResultA",
                    ),
                    ("RESEARCHER_B", "revise_section") => (
                        doc,
                        doc_service,
                        "ReviseOnDocument",
                        "ReviseB",
                        Some("RevisionArgumentsB"),
                        "DocumentResult",
                        "RevisionResultB",
                    ),
                    ("RESEARCHER_A", "update_references") => (
                        db,
                        db_service,
                        "ReferencesOnDatabase",
                        "ReferencesA",
                        Some("ReferenceArgumentsA"),
                        "DatabaseResult",
                        "ReferenceResultA",
                    ),
                    ("RESEARCHER_B", "update_references") => (
                        db,
                        db_service,
                        "ReferencesOnDatabase",
                        "ReferencesB",
                        Some("ReferenceArgumentsB"),
                        "DatabaseResult",
                        "ReferenceResultB",
                    ),
                    ("EDITOR", "combine_sections") => (
                        doc,
                        doc_service,
                        "CombineOnDocument",
                        "Combine",
                        None,
                        "DocumentResult",
                        "CombinedReply",
                    ),
                    _ => return Err("report resource effect belongs to another participant".into()),
                };
                let request_label = label(request_name)?;
                receipts.request((resource, service, request_label), None, call)?;
                let admission_label = label(admitted_name)?;
                let admission_target = match tool {
                    "write_section" => name(compiled, "roles", "WRITE_REQUESTS")?,
                    "update_references" => name(compiled, "roles", "REFERENCE_REQUESTS")?,
                    _ => service,
                };
                let sender = if tool == "combine_sections" {
                    editor
                } else {
                    file
                };
                receipts.request((sender, admission_target, admission_label), None, call)?;
                if let Some(forward_name) = forward_name {
                    let forwarded_label = label(forward_name)?;
                    receipts.request((service, actor, forwarded_label), None, call)?;
                } else {
                    receipts.request((file, editor, admission_label), None, call)?;
                }
                let reply_label = label(result_name)?;
                receipts.reply((service, resource, reply_label), call)?;
                let file_reply_label = label(file_result)?;
                receipts.reply((actor, file, file_reply_label), call)?;
                resource_requests += 1;
                if tool == "update_references" {
                    let forwarded_label = label(if section == "section_a" {
                        "ReferenceMaterialA"
                    } else {
                        "ReferenceMaterialB"
                    })?;
                    receipts.reply((db_service, initial_doc, forwarded_label), call)?;
                }
                if tool == "revise_section" {
                    let prior = ordered
                        .iter()
                        .filter(|p| {
                            p.tool == "review_sections"
                                && target(p).ok() == Some(section)
                                && p.result.0 < call.emitted
                        })
                        .max_by_key(|p| p.emitted)
                        .ok_or("revision lacks its actual review")?;
                    let (_, value) = prior.result;
                    if value["success"] != false
                        || value["data"]["input_snapshot"]
                            != scoped(&material(&ordered, call.emitted)?, section)
                    {
                        return Err("revision reused a stale or positive review".into());
                    }
                }
                if tool == "combine_sections" {
                    publications += 1;
                    let current = material(&ordered, call.emitted)?;
                    let mut names = sections(target(call)?);
                    names.sort_unstable();
                    if names != ["section_a", "section_b"]
                        || result["data"]["input_snapshot"] != current
                        || !result["data"]["artifact_id"].is_string()
                    {
                        return Err("published report differs from current material".into());
                    }
                    for (section, service, confirmation, notice, author) in [
                        (
                            "section_a",
                            role("RESEARCH_A")?,
                            "ConfirmApprovedA",
                            "CombinedA",
                            a,
                        ),
                        (
                            "section_b",
                            role("RESEARCH_B")?,
                            "ConfirmApprovedB",
                            "CombinedB",
                            b,
                        ),
                    ] {
                        let prior = ordered
                            .iter()
                            .filter(|p| {
                                p.tool == "review_sections"
                                    && target(p).ok() == Some(section)
                                    && p.result.0 < call.emitted
                            })
                            .max_by_key(|p| p.emitted)
                            .ok_or("publication lacks a current review")?;
                        let (at, value) = prior.result;
                        if value["success"] != true
                            || value["data"]["input_snapshot"] != scoped(&current, section)
                            || result["data"]["review_receipts"][section]
                                != value["data"]["review_id"]
                        {
                            return Err(
                                "publication reused stale or negative review material".into()
                            );
                        }
                        let confirmation = label(confirmation)?;
                        for edge in [
                            (editor, service, confirmation),
                            (service, doc_service, confirmation),
                        ] {
                            receipts.value(edge, value, |f| {
                                at < f.received && f.received < call.emitted
                            })?;
                        }
                        let notice = label(notice)?;
                        receipts.reply((editor, author, notice), call)?;
                    }
                } else {
                    if result["data"]["section"] != section || result["data"]["agent"] != agent {
                        return Err("report material belongs to another section".into());
                    }
                    let research = ordered
                        .iter()
                        .find(|p| p.tool == "research_topic" && p.agent == agent)
                        .ok_or("material lacks actual research")?;
                    if research.result.0 >= call.emitted
                        || result["data"]["artifact"]["research_inputs"][target(research)?]
                            != research.result.1["data"]["artifact"]
                    {
                        return Err("material did not consume its actual research".into());
                    }
                }
            }
            "review_sections" => {
                review_count += 1;
                let section = target(call)?;
                let (service, outcome, own, other, own_file, feedback, result_name) = match section
                {
                    "section_a" => (
                        role("RESEARCH_A")?,
                        role("REVIEW_A")?,
                        a,
                        b,
                        role("A_FILE")?,
                        "FeedbackA",
                        "ReviewResultA",
                    ),
                    "section_b" => (
                        role("RESEARCH_B")?,
                        role("REVIEW_B")?,
                        b,
                        a,
                        role("B_FILE")?,
                        "FeedbackB",
                        "ReviewResultB",
                    ),
                    _ => return Err("review has another report scope".into()),
                };
                let request_label = label(if section == "section_a" {
                    "ReviewA"
                } else {
                    "ReviewB"
                })?;
                for (from, to) in [(file, editor), (editor, own), (own, service)] {
                    receipts.request((from, to, request_label), None, call)?;
                }
                // The author admits the review of its own prepared material.
                receipts.value((editor, doc_service, request_label), args, |f| {
                    f.sent < call.emitted
                })?;
                let verdict = result["success"]
                    .as_bool()
                    .ok_or("review lacks an actual verdict")?;
                if result["data"]["agent"] != "EDITOR"
                    || result["data"]["scope"] != section
                    || !result["data"]["review_id"].is_string()
                    || result["data"]["input_snapshot"]
                        != scoped(&material(&ordered, call.emitted)?, section)
                {
                    return Err("review does not refer to its current actual section".into());
                }
                let response_name = match (section, verdict) {
                    ("section_a", true) => "ApprovedA",
                    ("section_a", false) => "RejectedA",
                    (_, true) => "ApprovedB",
                    (_, false) => "RejectedB",
                };
                let reply_label = label(response_name)?;
                if review_count == 1 {
                    let forwarded =
                        receipts.reply((doc_service, initial_doc, reply_label), call)?;
                    let handoff_label = label("ReportMaterial")?;
                    let handoff = receipts
                        .take((initial_doc, doc_service, handoff_label), |f| {
                            f.sent > forwarded
                        })?;
                    let actual = material(&ordered, handoff.sent)?;
                    if ["section_a", "section_b"].into_iter().any(|key| {
                        actual["sections"][key].is_null() || actual["references"][key].is_null()
                    }) || handoff.value()? != actual
                    {
                        return Err(
                            "document transfer differs from the actual initial material".into()
                        );
                    }
                }
                for recipient in [doc_service, own, other, editor] {
                    receipts.reply((outcome, recipient, reply_label), call)?;
                    if recipient == own || recipient == other {
                        receipts.reply((recipient, outcome, reply_label), call)?;
                    }
                    if recipient == own {
                        let feedback = label(feedback)?;
                        receipts.reply((own, own_file, feedback), call)?;
                    }
                    if recipient == editor {
                        let file_result = label(result_name)?;
                        receipts.reply((editor, file, file_result), call)?;
                    }
                }
            }
            _ => return Err("unexpected report operation".into()),
        }
        score_matches.take(call.emitted, args)?;
    }
    if publications != 1 {
        return Err("unmatched report effect or publication".into());
    }
    receipts.finish(journal)?;
    Ok(
        json!({"status":"passed","task":"3E","kind":"direct_file_actual_wasi_report_trace","scored_benchmark":false,"domain_calls":calls.len(),"actual_resource_endpoint_requests":resource_requests,"actual_review_requests":review_count,"forwarded_approvals":2,"guest_exits":actors.len(),"simulator_complete":true,"violations":0,"overlapping_effect_pairs":journal.overlapping_effect_pairs(),"dynamic_protocol":dynamic}),
    )
}

pub fn check_mutants(path: &Path, output: &Path) -> Result<Value> {
    let evidence = crate::journal::Evidence::open(path)?;
    evidence.audit_with("3E", |journal, audit| {
        let rows = &evidence.rows;
        let projection = journal.projection;
        fs::create_dir(output)?;
        save(&output.join("audit.json"), &audit)?;
        // These mutations change only frame rows. Producer captures are unchanged;
        // bind_receives still requires every changed journal to match the checked
        // receive occurrences. Real audits always check their own capture above.
        let mut rejected = journal.receipt_mutants()?;
        let call = journal
            .calls
            .values()
            .filter(|call| call.tool == "research_topic")
            .min_by_key(|call| call.emitted)
            .ok_or("missing actual research for effect-boundary counterexamples")?;
        let file = name(
            &projection["compiled"],
            "roles",
            if call.agent == "RESEARCHER_A" {
                "A_FILE"
            } else {
                "B_FILE"
            },
        )?;
        let request = one(journal.frames.values().filter(|frame| {
            frame.source == file && frame.value().is_ok_and(|value| value == *call.arguments)
        }))?;
        let (result_at, result) = call.result;
        let reply = one(journal.frames.values().filter(|frame| {
            frame.target == file && frame.value().is_ok_and(|value| value == *result)
        }))?;
        for (kind, from, to) in [
            (
                "effect_before_actual_receive",
                call.emitted,
                rows[..request.received]
                    .iter()
                    .rposition(|row| {
                        row["direction"] == "runtime" && row["message"]["type"] == "terminal"
                    })
                    .ok_or("missing earlier terminal output for effect-boundary counterexample")?,
            ),
            (
                "reply_before_actual_result",
                result_at,
                rows.iter()
                    .enumerate()
                    .skip(reply.received + 1)
                    .find(|(_, row)| {
                        row["direction"] == "to_runtime" && row["message"]["type"] == "command"
                    })
                    .map(|(index, _)| index)
                    .ok_or("missing later command for effect-boundary counterexample")?,
            ),
        ] {
            let mut changed = rows.clone();
            changed.swap(from, to);
            // Capture rows and their positions are unchanged. The journal must
            // remain internally valid; rejection must come from the actual
            // request/effect/result boundary, not malformed effect intervals.
            crate::journal::read(&changed, projection, journal.execution)?;
            let error = journal.check_changed_rows(&changed)
                .err()
                .ok_or_else(|| format!("accepted {kind}"))?;
            if !error.to_string().starts_with("missing matching frame") {
                return Err(format!("{kind} did not reach the effect-boundary check: {error}").into());
            }
            rejected.push(json!({"kind":kind,"rejected":true,"error":error.to_string()}));
        }
        let result = json!({"status":"passed","task":"3E","record_mutations_rejected":rejected.len(),"mutations":rejected});
        save(&output.join("summary.json"), &result)?;
        Ok(result)
    })
}
