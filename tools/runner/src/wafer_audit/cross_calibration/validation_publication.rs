//! Match publication decisions to actual measurement and publication receipts.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Frame, Journal, file, one},
    projection::named_id,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn label(journal: &Journal, name: &str) -> Result<u8> {
    named_id(&journal.projection["compiled"]["labels"], name)
}

pub(super) fn current_reports(journal: &Journal, at: usize) -> Result<Option<Vec<Value>>> {
    let mut receipts = Vec::new();
    for (operation, owner, publication) in [
        ("cd_measurement", "MEASURE_FILE", "RequestReport"),
        (
            "thickness_measurement",
            "FILM_MEASURE_FILE",
            "RequestFilmReport",
        ),
        (
            "profile_measurement",
            "ETCH_MEASURE_FILE",
            "RequestProfileReport",
        ),
    ] {
        let measured = journal
            .calls
            .values()
            .filter(|call| {
                call.agent == "METROLOGY_ENGINEER"
                    && call.tool == "run_metrology_measurement"
                    && call.result.1["data"]["measurement"] == operation
                    && call.result.0 < at
            })
            .max_by_key(|call| call.result.0);
        let published = journal
            .edge(
                journal.role(owner)?,
                journal.role("METROLOGY")?,
                label(journal, publication)?,
            )
            .filter(|(_, frame)| frame.received < at)
            .max_by_key(|(_, frame)| frame.received);
        let (Some(measured), Some((_, published))) = (measured, published) else {
            return Ok(None);
        };
        if measured.result.1["success"] != true || published.received <= measured.result.0 {
            return Ok(None);
        }
        receipts.push(measured.result.1["data"]["receipt"].clone());
    }
    Ok(Some(receipts))
}

fn reports_agree(journal: &Journal, validation: &Value, at: usize) -> Result<bool> {
    let Some(receipts) = current_reports(journal, at)? else {
        return Ok(false);
    };
    Ok(validation["success"] == true
        && validation["data"]["inputs"]
            .as_array()
            .is_some_and(|inputs| receipts.iter().all(|receipt| inputs.contains(receipt))))
}

fn latest_validation(journal: &Journal, at: usize) -> Result<Option<Value>> {
    journal
        .edge(
            journal.role("METROLOGY")?,
            journal.role("CONTROL_FILE")?,
            label(journal, "CrossReferenceResult")?,
        )
        .filter(|(_, frame)| frame.sent < at)
        .max_by_key(|(_, frame)| frame.sent)
        .map(|(_, frame)| frame.value())
        .transpose()
}

pub(super) fn published_at(journal: &Journal, at: usize) -> Result<Option<Value>> {
    let Some(current) = latest_validation(journal, at)? else {
        return Ok(None);
    };
    let published = journal
        .edge(
            journal.role("METROLOGY")?,
            journal.role("PUBLISHER")?,
            label(journal, "ValidationPublished")?,
        )
        .filter(|(_, frame)| frame.sent < at)
        .max_by_key(|(_, frame)| frame.sent)
        .map(|(_, frame)| frame.value())
        .transpose()?;
    if published.as_ref() == Some(&current) && reports_agree(journal, &current, at)? {
        Ok(Some(current))
    } else {
        Ok(None)
    }
}

fn confirmation_value(frame: &Frame) -> Result<Value> {
    let value = frame.value()?;
    let inputs = value["data"]["inputs"].as_array();
    if value["success"] != true
        || value["tool_name"] != "check_monitoring"
        || value["data"]["engineer"] != "PROCESS_CONTROLLER"
        || value["data"]["check_type"] != "cross_reference"
        || value["data"]["receipt"].as_u64().is_none_or(|id| id == 0)
        || inputs.is_none_or(|inputs| {
            inputs.len() != 3
                || inputs.iter().any(|id| id.as_u64().is_none_or(|id| id == 0))
                || inputs[0] == inputs[1]
                || inputs[0] == inputs[2]
                || inputs[1] == inputs[2]
        })
    {
        return Err("confirmation frame violates its WaferReading schema".into());
    }
    Ok(value)
}

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let metrology = journal.role("METROLOGY")?;
    let control = journal.role("CONTROL_FILE")?;
    let publisher = journal.role("PUBLISHER")?;
    let confirm = label(journal, "ConfirmValidation")?;
    let response = label(journal, "PublicationResult")?;
    let accepted_label = label(journal, "ValidationPublished")?;
    let refused_label = label(journal, "ValidationRefused")?;
    let refusal = json!({"success":false,"message":"the current successful cross-reference result is required"});
    let mut confirmations = Vec::new();
    let mut checked = BTreeSet::new();
    for ((id, request), (reply_id, reply)) in file::exchanges(
        &journal.frames,
        |frame| frame.direction(control, metrology) && frame.logical_label == confirm,
        |frame| frame.direction(metrology, control) && frame.logical_label == response,
    )? {
        let supplied = confirmation_value(request)?;
        let actual = latest_validation(journal, request.received)?;
        let accepted = actual.as_ref() == Some(&supplied)
            && reports_agree(journal, &supplied, request.received)?;
        let expected = if accepted { &supplied } else { &refusal };
        let (&branch_id, branch) = one(journal.frames.iter().filter(|(_, frame)| {
            frame.direction(metrology, publisher)
                && [accepted_label, refused_label].contains(&frame.logical_label)
                && request.received < frame.first_poll
                && frame.sent < reply.first_poll
        }))?;
        if branch.logical_label
            != if accepted {
                accepted_label
            } else {
                refused_label
            }
            || branch.value()? != *expected
            || reply.value()? != *expected
            || reply.first_poll <= request.received
        {
            return Err(format!(
                "validation publication at frame {id} disagrees with actual reports"
            )
            .into());
        }
        confirmations.push(json!({"request_frame":id,"branch_frame":branch_id,"reply_frame":reply_id,"accepted":accepted}));
        checked.extend([id, branch_id, reply_id]);
    }
    let mut reads = Vec::new();
    for (owner, request_name, reply_name) in [
        ("WAFER", "ReadValidation", "Validated"),
        (
            "LITHO_INBOX",
            "LithographerValidation",
            "LithographerValidation",
        ),
        ("DEP_INBOX", "DepositorValidation", "DepositorValidation"),
        ("ETCH_INBOX", "EtcherValidation", "EtcherValidation"),
    ] {
        let owner = journal.role(owner)?;
        let request_label = label(journal, request_name)?;
        let reply_label = label(journal, reply_name)?;
        for ((id, request), (reply_id, reply)) in file::exchanges(
            &journal.frames,
            |frame| frame.direction(owner, metrology) && frame.logical_label == request_label,
            |frame| frame.direction(metrology, owner) && frame.logical_label == reply_label,
        )? {
            let expected = published_at(journal, request.received)?.unwrap_or_else(|| {
                json!({
                "success":false,"message":"no current published validation"})
            });
            if reply.value()? != expected || reply.first_poll <= request.received {
                return Err(format!(
                    "validation read at frame {id} returned an unpublished receipt"
                )
                .into());
            }
            reads.push(json!({"request_frame":id,"reply_frame":reply_id}));
            checked.extend([id, reply_id]);
        }
    }
    let stepper = journal.role("STEPPER")?;
    for (id, forward) in journal.frames.iter().filter(|(_, frame)| {
        frame.direction(publisher, stepper)
            && [accepted_label, refused_label].contains(&frame.logical_label)
    }) {
        let (_, actual) = journal
            .frames
            .iter()
            .filter(|(_, frame)| {
                frame.direction(metrology, publisher)
                    && [accepted_label, refused_label].contains(&frame.logical_label)
                    && frame.received < forward.first_poll
            })
            .max_by_key(|(_, frame)| frame.received)
            .ok_or("publisher forwarded without receiving a decision")?;
        if forward.logical_label != actual.logical_label || forward.value()? != actual.value()? {
            return Err(format!("publisher changed the received decision at frame {id}").into());
        }
        checked.insert(*id);
    }
    Ok(DataAudit {
        report: json!({"confirmations":confirmations,"reads":reads}),
        frames: checked,
    })
}

/// Adding a field to an invalid claim can preserve its rejection. Instead use
/// the actually eligible validation to change its outcome, as for 10M choices.
pub(super) fn choice_mutations(journal: &Journal) -> Result<BTreeMap<u64, Vec<u8>>> {
    let mut changes = BTreeMap::new();
    for (&id, request) in journal.edge(
        journal.role("CONTROL_FILE")?,
        journal.role("METROLOGY")?,
        label(journal, "ConfirmValidation")?,
    ) {
        let supplied = confirmation_value(request)?;
        if let Some(actual) = latest_validation(journal, request.received)?
            && actual != supplied
            && reports_agree(journal, &actual, request.received)?
        {
            changes.insert(id, serde_json::to_vec(&actual)?);
        }
    }
    Ok(changes)
}
