//! Match requests that were refused before a simulator invocation.
use super::validation_publication::published_at;
use crate::{
    evidence::Result,
    journal::{Journal, file, one},
    projection::named_id,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn label(journal: &Journal, name: &str) -> Result<u8> {
    named_id(&journal.projection["compiled"]["labels"], name)
}

pub(super) fn overlay_at(journal: &Journal, at: usize) -> Option<Value> {
    let mounted = journal
        .calls
        .values()
        .filter(|call| {
            call.agent == "INTEGRATION_ENGINEER"
                && call.tool == "run_stepper_exposure"
                && call.result.1["data"]["process"] == "overlay_alignment"
                && call.result.1["success"] == true
                && call.result.0 < at
        })
        .max_by_key(|call| call.result.0)?;
    journal
        .calls
        .values()
        .filter(|call| {
            call.agent == "INTEGRATION_ENGINEER"
                && call.tool == "run_metrology_measurement"
                && call.result.1["data"]["measurement"] == "overlay_alignment"
                && call.result.1["success"] == true
                && mounted.result.0 < call.result.0
                && call.result.0 < at
        })
        .max_by_key(|call| call.result.0)
        .map(|call| call.result.1.clone())
}

pub(super) fn check(journal: &Journal, used: &mut BTreeSet<u64>) -> Result<Value> {
    let met = journal.role("METROLOGY")?;
    let stepper = journal.role("STEPPER")?;
    let mut refused = Vec::new();
    // The three validation-refusal labels are part of medium.rs's wire ABI.
    for (owner, request_name, reply_name, refusal_label, reason) in [
        (
            "REFERENCE_FILE",
            "Mount",
            "Mounted",
            182,
            "current published validation is required to load the reference wafer",
        ),
        (
            "FINAL_CD_FILE",
            "FinalCd",
            "FinalCd",
            183,
            "current published validation is required to measure final CD",
        ),
        (
            "THICKNESS_FILE",
            "ThicknessVerification",
            "ThicknessVerification",
            184,
            "current published validation is required to verify thickness",
        ),
    ] {
        let owner = journal.role(owner)?;
        let request_label = label(journal, request_name)?;
        let reply_label = label(journal, reply_name)?;
        for ((id, request), (reply_id, reply)) in file::exchanges(
            &journal.frames,
            |frame| frame.direction(owner, met) && frame.logical_label == request_label,
            |frame| frame.direction(met, owner) && frame.logical_label == reply_label,
        )? {
            if used.contains(&id) {
                continue;
            }
            if published_at(journal, request.received)?.is_some() {
                return Err("eligible reference request has no matched simulator effect".into());
            }
            let (&branch_id, branch) =
                one(journal
                    .edge(met, stepper, refusal_label)
                    .filter(|(_, frame)| {
                        request.received < frame.first_poll && frame.sent < reply.first_poll
                    }))?;
            let expected = json!({"success":false,"message":reason});
            if branch.value()? != expected
                || reply.value()? != expected
                || reply.first_poll <= request.received
            {
                return Err(
                    "reference refusal differs from its actual publication precondition".into(),
                );
            }
            used.extend([id, branch_id, reply_id]);
            refused
                .push(json!({"request_frame":id,"branch_frame":branch_id,"reply_frame":reply_id}));
        }
    }
    let wafer = journal.role("WAFER")?;
    let failure =
        json!({"success":false,"message":"a current successful overlay measurement is required"});
    for (owner_name, request_name, reply_name, hops) in [
        (
            "CVD_STAGE",
            "FilmIntegrity",
            "FilmIntegrityResult",
            &[
                ("CVD_STAGE", "METROLOGY", "FilmIntegrity", false),
                ("METROLOGY", "CVD_STAGE", "FilmOverlayMissing", true),
                ("CVD_STAGE", "METROLOGY", "FilmInspection", true),
            ][..],
        ),
        (
            "RIE",
            "EtchUniformity",
            "EtchUniformityResult",
            &[
                ("RIE", "METROLOGY", "EtchUniformity", false),
                ("METROLOGY", "ETCH_POWER", "OverlayMissing", true),
                ("ETCH_POWER", "RIE", "OverlayMissing", true),
                ("RIE", "METROLOGY", "EtchInspection", true),
            ][..],
        ),
    ] {
        let owner = journal.role(owner_name)?;
        let request_label = label(journal, request_name)?;
        let reply_label = label(journal, reply_name)?;
        for ((id, request), (reply_id, reply)) in file::exchanges(
            &journal.frames,
            |frame| frame.direction(wafer, owner) && frame.logical_label == request_label,
            |frame| frame.direction(met, wafer) && frame.logical_label == reply_label,
        )? {
            if used.contains(&id) {
                continue;
            }
            let arguments = request.value()?;
            let mut after = request.received;
            let mut hop_ids = Vec::new();
            for &(from, to, name, is_reply) in hops {
                let (&hop_id, hop) = one(journal
                    .edge(
                        journal.role(from)?,
                        journal.role(to)?,
                        label(journal, name)?,
                    )
                    .filter(|(id, frame)| {
                        !used.contains(*id)
                            && after < frame.first_poll
                            && frame.sent < reply.first_poll
                    }))?;
                if hop.value()? != *if is_reply { &failure } else { &arguments } {
                    return Err("inspection refusal changed its actual request or failure".into());
                }
                if !is_reply && overlay_at(journal, hop.received).is_some() {
                    return Err(
                        "inspection with a current overlay has no matched simulator effect".into(),
                    );
                }
                after = hop.received;
                used.insert(hop_id);
                hop_ids.push(hop_id);
            }
            if reply.value()? != failure || reply.first_poll <= after {
                return Err(
                    "inspection refusal reply precedes or changes its actual failure".into(),
                );
            }
            used.extend([id, reply_id]);
            refused.push(json!({"request_frame":id,"reply_frame":reply_id,"hops":hop_ids}));
        }
    }
    Ok(json!(refused))
}
