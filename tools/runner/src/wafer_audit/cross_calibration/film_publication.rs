//! Bind each film notice to the actual metrology input that produced it.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Journal, file, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let labels = &journal.projection["compiled"]["labels"];
    let alignment = named_id(labels, "AlignmentPassed")?;
    let closed = named_id(labels, "FilmClosed")?;
    let unreleased = named_id(labels, "FilmUnreleased")?;
    let notice = named_id(labels, "FilmNotice")?;
    let cvd = journal.role("CVD_STAGE")?;
    let metrology = journal.role("METROLOGY")?;
    let material = journal.role("FILM_GROWTH_DATA")?;
    let file_role = journal.role("FILM_MEASURE_FILE")?;
    let depositor = journal.role("DEP_INBOX")?;
    let stepper = journal.role("STEPPER")?;
    let exit_labels: BTreeSet<_> = journal
        .contracts
        .values()
        .filter(|row| {
            u64::from(row.source) == depositor
                && u64::from(row.target) == cvd
                && row.payload == Wire(i32::SCHEMA_ID)
        })
        .map(|row| row.label)
        .collect();
    let exit_label = *one(exit_labels.iter())?;
    let mut frames = BTreeSet::new();
    let mut consumed_exits = BTreeSet::new();
    let mut publications = Vec::new();
    let mut origins = BTreeMap::new();
    for ((origin_id, origin), (forward_id, forward)) in file::exchanges(
        &journal.frames,
        |frame| {
            frame.direction(cvd, material) && [alignment, unreleased].contains(&frame.logical_label)
        },
        |frame| {
            frame.direction(material, metrology)
                && [alignment, unreleased].contains(&frame.logical_label)
        },
    )? {
        if origin.logical_label != forward.logical_label
            || origin.payload != forward.payload
            || origin.bytes != forward.bytes
            || origin.received >= forward.first_poll
        {
            return Err("Film startup forward differs from DATA82's actual input".into());
        }
        if origins.insert(forward_id, (origin_id, origin)).is_some() {
            return Err("Film startup forward repeats an input".into());
        }
    }
    for ((input_id, input), (notice_id, output)) in file::exchanges(
        &journal.frames,
        |frame| {
            frame.direction(material, metrology)
                && [alignment, unreleased].contains(&frame.logical_label)
        },
        |frame| frame.direction(metrology, file_role) && frame.logical_label == notice,
    )? {
        if input.received >= output.first_poll || output.payload != Wire(<&[u8]>::SCHEMA_ID) {
            return Err("film notice does not follow its actual metrology input".into());
        }
        let (origin_id, origin) = origins
            .remove(&input_id)
            .ok_or("Film notice lacks its actual CVD startup input")?;
        let mut publication = json!({"input_frame":input_id,"origin_frame":origin_id,
            "notice_frame":notice_id});
        if input.logical_label == alignment {
            if input.payload != Wire(0xac06_1001)
                || input.value()?["success"] != true
                || output.bytes != input.bytes
            {
                return Err("film notice differs from its received successful alignment".into());
            }
            let dose = journal.role("DOSE_MONITOR")?;
            let failed = named_id(labels, "AlignmentFailed")?;
            let (&actual_id, actual) = journal
                .edge(dose, cvd, alignment)
                .chain(journal.edge(dose, cvd, failed))
                .filter(|(_, frame)| frame.received < origin.first_poll)
                .max_by_key(|(_, frame)| frame.received)
                .ok_or("Film release lacks an actual received Alignment result")?;
            if actual.logical_label != alignment || actual.bytes != origin.bytes {
                return Err("Film startup differs from the latest actual Alignment result".into());
            }
            frames.insert(actual_id);
            publication["alignment_frame"] = json!(actual_id);
            publication["kind"] = json!("alignment");
        } else {
            input.check_exit()?;
            if !output.bytes.is_empty() {
                return Err("withdrawn film notice must carry the actual empty publication".into());
            }
            // CVD closes after an actual depositor Exit, or the stepper's
            // actual Exit after failed alignment. Mere lack of a result is
            // not evidence that publication was withdrawn.
            let (&exit_id, exit) = journal
                .frames
                .iter()
                .filter(|(_, frame)| {
                    (frame.direction(depositor, cvd) || frame.direction(stepper, cvd))
                        && frame.logical_label == exit_label
                        && frame.received < origin.first_poll
                })
                .max_by_key(|(_, frame)| frame.received)
                .ok_or("withdrawn film has no received closing input")?;
            exit.check_exit()?;
            if origin.bytes != exit.bytes {
                return Err("unreleased Film status differs from the actual closing input".into());
            }
            if !consumed_exits.insert(exit_id) {
                return Err("a closing input was reused for two film withdrawals".into());
            }
            publication["kind"] = json!("withdrawn");
            publication["exit_frame"] = json!(exit_id);
            frames.insert(exit_id);
        }
        frames.extend([origin_id, input_id, notice_id]);
        publications.push(publication);
    }
    if !origins.is_empty() {
        return Err("Film startup input lacks its actual notice".into());
    }
    let mut public_closures = Vec::new();
    for (&id, closure) in journal.edge(cvd, file_role, closed) {
        closure.check_exit()?;
        let (&exit_id, exit) = journal
            .frames
            .iter()
            .filter(|(_, frame)| {
                (frame.direction(depositor, cvd) || frame.direction(stepper, cvd))
                    && frame.logical_label == exit_label
                    && frame.received < closure.first_poll
            })
            .max_by_key(|(_, frame)| frame.received)
            .ok_or("public Film EOF lacks its actual closing input")?;
        exit.check_exit()?;
        if closure.bytes != exit.bytes {
            return Err("public Film EOF differs from its actual received status".into());
        }
        frames.extend([id, exit_id]);
        public_closures.push(json!({"eof_frame":id,"exit_frame":exit_id}));
    }
    Ok(DataAudit {
        report: json!({"notices":publications,"public_closures":public_closures}),
        frames,
    })
}
