//! Match refused cross-reference requests to the actual three-hop reply.
use super::validation_publication::current_reports;
use crate::{
    evidence::Result,
    journal::{Journal, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn check(journal: &Journal, used: &mut BTreeSet<u64>) -> Result<Value> {
    let file = journal.role("CONTROL_FILE")?;
    let metrology = journal.role("METROLOGY")?;
    let monitor = journal.role("MONITOR_INPUT")?;
    let labels = &journal.projection["compiled"]["labels"];
    let request_label = named_id(labels, "CrossReference")?;
    let reply_label = named_id(labels, "CrossReferenceResult")?;
    let failed: BTreeSet<_> = journal
        .contracts
        .values()
        .filter(|row| {
            u64::from(row.source) == metrology
                && u64::from(row.target) == monitor
                && row.payload == Wire(0xac06_1000)
        })
        .map(|row| row.label)
        .collect();
    let failure_label = *one(failed.iter())?;
    let requests: Vec<_> = journal.edge(file, metrology, request_label).collect();
    let mut refused = Vec::new();
    let expected = json!({"success":false,
        "message":"three published measurement results are required"});
    for (id, request) in &requests {
        if used.contains(id) {
            continue;
        }
        if current_reports(journal, request.received)?.is_some() {
            return Err("cross-reference with three current reports has no matched effect".into());
        }
        let end = requests
            .iter()
            .filter(|(_, later)| later.received > request.received)
            .map(|(_, later)| later.received)
            .min()
            .unwrap_or(usize::MAX);
        let (&failure_id, failure) =
            one(journal
                .edge(metrology, monitor, failure_label)
                .filter(|(id, frame)| {
                    !used.contains(*id)
                        && request.received < frame.first_poll
                        && frame.received < end
                }))?;
        let (&returned_id, returned) =
            one(journal
                .edge(monitor, metrology, reply_label)
                .filter(|(id, frame)| {
                    !used.contains(*id)
                        && failure.received < frame.first_poll
                        && frame.received < end
                }))?;
        let (&published_id, published) =
            one(journal
                .edge(metrology, file, reply_label)
                .filter(|(id, frame)| {
                    !used.contains(*id)
                        && returned.received < frame.first_poll
                        && frame.received < end
                }))?;
        for frame in [failure, returned, published] {
            if frame.value()? != expected {
                return Err("refused cross-reference reply differs from the actual refusal".into());
            }
        }
        for id in [**id, failure_id, returned_id, published_id] {
            if !used.insert(id) {
                return Err("cross-reference refusal reused an effect frame".into());
            }
        }
        refused.push(json!({"request_frame":id,"refusal_frame":failure_id,
            "returned_frame":returned_id,"published_frame":published_id}));
    }
    Ok(json!(refused))
}
