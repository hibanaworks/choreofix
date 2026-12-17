//! Ground forwarded simulator results in their actual recorded returns.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Journal, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::json;
use std::collections::BTreeSet;

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let confirmation = named_id(
        &journal.projection["compiled"]["labels"],
        "ConfirmValidation",
    )?;
    let control = journal.role("CONTROL_FILE")?;
    let metrology = journal.role("METROLOGY")?;
    let mut forwarded = Vec::new();
    let mut exits = 0;
    let mut checked = BTreeSet::new();
    for (id, frame) in journal.application_data() {
        if frame.payload == Wire(i32::SCHEMA_ID) {
            frame.check_exit()?;
            exits += 1;
            checked.insert(*id);
            continue;
        }
        // Public confirmation is an untrusted claim. Its acceptance/refusal
        // is checked against the current publication separately.
        if frame.direction(control, metrology) && frame.logical_label == confirmation {
            continue;
        }
        let Ok(value) = frame.value() else {
            continue;
        };
        if value.get("tool_name").is_none() {
            continue;
        }
        let receipt = value["data"]["receipt"]
            .as_u64()
            .filter(|receipt| *receipt != 0)
            .ok_or("forwarded result has no actual receipt")?;
        let actual = one(journal
            .calls
            .values()
            .filter(|call| call.result.1["data"]["receipt"].as_u64() == Some(receipt)))?;
        if value != *actual.result.1 || frame.first_poll <= actual.result.0 {
            return Err(
                format!("forwarded result frame {id} differs from its actual return").into(),
            );
        }
        if let Wire(schema @ (0xac06_1000 | 0xac06_1001)) = frame.payload
            && value["success"] != json!(schema & 1 == 1)
        {
            return Err("forwarded review result contradicts its success branch".into());
        }
        forwarded.push(json!({"frame_id":id,"receipt":receipt,"returned_at":actual.result.0}));
        checked.insert(*id);
    }
    Ok(DataAudit {
        report: json!({"results":forwarded,"successful_exit_frames":exits}),
        frames: checked,
    })
}
