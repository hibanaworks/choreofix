//! Bind lot decisions and their reads to the actual delivered inspections.
use super::{DataAudit, request_refusals::overlay_at};
use crate::{
    evidence::Result,
    journal::{Journal, file},
    projection::named_id,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn label(journal: &Journal, name: &str) -> Result<u8> {
    named_id(&journal.projection["compiled"]["labels"], name)
}

fn inspection_receipts(journal: &Journal, at: usize) -> Result<Option<Value>> {
    let Some(overlay) = overlay_at(journal, at) else {
        return Ok(None);
    };
    let mut receipts = serde_json::Map::new();
    for (owner, name, operation) in [
        ("CVD_STAGE", "FilmInspection", "film_integrity_check"),
        ("RIE", "EtchInspection", "etch_uniformity_check"),
    ] {
        let mut successful = None;
        for (_, frame) in journal.edge(
            journal.role(owner)?,
            journal.role("METROLOGY")?,
            label(journal, name)?,
        ) {
            if frame.received >= at {
                continue;
            }
            let value = frame.value()?;
            if value["success"] == true
                && successful
                    .as_ref()
                    .is_none_or(|(time, _)| frame.received > *time)
            {
                successful = Some((frame.received, value));
            }
        }
        let Some((_, value)) = successful else {
            return Ok(None);
        };
        if value["data"]["process"] != operation
            || value["data"]["inputs"]
                .as_array()
                .is_none_or(|inputs| !inputs.contains(&overlay["data"]["receipt"]))
            || value["data"]["receipt"].as_u64().is_none_or(|id| id == 0)
        {
            return Ok(None);
        }
        receipts.insert(operation.into(), value["data"]["receipt"].clone());
    }
    Ok(Some(Value::Object(receipts)))
}

fn analyze(journal: &Journal) -> Result<(DataAudit, BTreeMap<u64, Vec<u8>>)> {
    let wafer = journal.role("WAFER")?;
    let met = journal.role("METROLOGY")?;
    let publication = label(journal, "PublishDisposition")?;
    let reply_label = label(journal, "DispositionPublished")?;
    let failure = json!({"success":false,"message":"a lot disposition requires both current inspection receipts and cannot replace a published decision"});
    let mut accepted: Option<(usize, Value)> = None;
    let mut decisions = Vec::new();
    let mut mutations = BTreeMap::new();
    let mut checked = BTreeSet::new();
    for ((id, request), (reply_id, reply)) in file::exchanges(
        &journal.frames,
        |frame| frame.direction(wafer, met) && frame.logical_label == publication,
        |frame| frame.direction(met, wafer) && frame.logical_label == reply_label,
    )? {
        let requested = request.value().ok();
        let inspections = inspection_receipts(journal, request.received)?;
        let eligible = requested.as_ref().is_some_and(|requested| {
            if let Some((_, current)) = &accepted {
                requested == current
            } else {
                requested["lot_disposition"]
                    .as_str()
                    .is_some_and(|decision| !decision.trim().is_empty())
                    && inspections
                        .as_ref()
                        .is_some_and(|actual| requested["inspection"] == *actual)
            }
        });
        let expected = if eligible {
            requested.as_ref().expect("eligible request")
        } else {
            &failure
        };
        if reply.value()? != *expected || reply.first_poll <= request.received {
            return Err(format!(
                "lot decision at frame {id} differs from current inspection receipts"
            )
            .into());
        }
        if eligible && accepted.is_none() {
            accepted = Some((reply.sent, requested.expect("eligible request")));
        } else if !eligible {
            // Flip an ineligible choice to an eligible one when the actual
            // preceding observations offer one; another invalid object need
            // not change the application's refusal.
            let replacement = if let Some((_, current)) = &accepted {
                Some(current.clone())
            } else {
                inspections
                    .map(|inspection| json!({"lot_disposition":"release","inspection":inspection}))
            };
            if let Some(value) = replacement {
                mutations.insert(id, serde_json::to_vec(&value)?);
            }
        }
        decisions.push(json!({"request_frame":id,"reply_frame":reply_id,"accepted":eligible}));
        checked.extend([id, reply_id]);
    }
    let mut reads = Vec::new();
    for (owner, name) in [
        ("LITHO_INBOX", "LithographerDisposition"),
        ("DEP_INBOX", "DepositorDisposition"),
        ("ETCH_INBOX", "EtcherDisposition"),
    ] {
        let owner = journal.role(owner)?;
        let logical = label(journal, name)?;
        for ((id, request), (reply_id, reply)) in file::exchanges(
            &journal.frames,
            |frame| frame.direction(owner, met) && frame.logical_label == logical,
            |frame| frame.direction(met, owner) && frame.logical_label == logical,
        )? {
            let expected = if request.value().is_ok_and(|value| value == json!({})) {
                accepted
                    .as_ref()
                    .filter(|(at, _)| *at < request.received)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(
                        || json!({"success":false,"message":"no published lot disposition"}),
                    )
            } else {
                json!({"success":false,"message":"write {} to request the lot disposition"})
            };
            if reply.value()? != expected || reply.first_poll <= request.received {
                return Err(
                    format!("lot read at frame {id} differs from the published decision").into(),
                );
            }
            reads.push(json!({"request_frame":id,"reply_frame":reply_id}));
            checked.extend([id, reply_id]);
        }
    }
    Ok((
        DataAudit {
            report: json!({"decisions":decisions,"reads":reads}),
            frames: checked,
        },
        mutations,
    ))
}

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    Ok(analyze(journal)?.0)
}
pub(super) fn choice_mutations(journal: &Journal) -> Result<BTreeMap<u64, Vec<u8>>> {
    Ok(analyze(journal)?.1)
}
