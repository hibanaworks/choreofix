//! A physical M result belongs to the material that authorized its actual input.
use super::checked_position;
use crate::{
    evidence::Result,
    journal::{Call, Frame, Journal, one},
    projection::named_id,
};
use serde_json::{Value, json};

pub(super) fn check(journal: &Journal, request: &Frame<'_>, call: &Call<'_>) -> Result<Value> {
    let compiled = &journal.projection["compiled"];
    let labels = &compiled["labels"];
    let session_id = compiled["session"].as_u64().ok_or("15M session")?;
    let session = one(journal.execution["sessions"]
        .as_array()
        .ok_or("15M EPF sessions")?
        .iter()
        .filter(|session| session["session"] == session_id))?;
    let order = session["order"].as_array().ok_or("15M EPF order")?;
    let input_position = checked_position(order, &request.receipt["receive_commit"])?;

    // These are actual received material values, not effect completion counts,
    // a phase flag, or the latest physical result at the time M later finishes.
    // Use checked producer/ordinal order because a capture row may batch more
    // than one receive. Never silently select an older matching value.
    let mut requested_growth = None;
    for (&id, frame) in journal.edge(
        journal.role("GROWN_DATA")?,
        journal.role("FILM_GROWTH_DATA")?,
        named_id(labels, "GrowthMaterial")?,
    ) {
        let position = checked_position(order, &frame.receipt["receive_commit"])?;
        if position < input_position
            && requested_growth.is_none_or(|(previous, _, _)| position > previous)
        {
            requested_growth = Some((position, id, frame));
        }
    }
    let mut terminal_growth = None;
    for (&id, frame) in journal.edge(
        journal.role("CVD_STAGE")?,
        journal.role("FILM_GROWTH_DATA")?,
        named_id(labels, "Grown")?,
    ) {
        let position = checked_position(order, &frame.receipt["receive_commit"])?;
        if position < input_position
            && terminal_growth.is_none_or(|(previous, _, _)| position > previous)
        {
            terminal_growth = Some((position, id, frame));
        }
    }
    // The true terminal61 value cannot be overwritten by a delayed250 from
    // the independent FIFO. Bind the same actual-value precedence as policy21.
    let growth = terminal_growth.or(requested_growth);
    let mut alignment = None;
    let dose = journal.role("DOSE_MONITOR")?;
    let cvd = journal.role("CVD_STAGE")?;
    for (&id, frame) in journal
        .edge(dose, cvd, named_id(labels, "AlignmentPassed")?)
        .chain(journal.edge(dose, cvd, named_id(labels, "AlignmentFailed")?))
    {
        let position = checked_position(order, &frame.receipt["receive_commit"])?;
        if position < input_position && alignment.is_none_or(|(previous, _, _)| position > previous)
        {
            alignment = Some((position, id, frame));
        }
    }
    let (_, growth_id, growth) = growth.ok_or("M lacks actual received Film Growth material")?;
    let (_, alignment_id, alignment) =
        alignment.ok_or("M lacks an actual received Alignment result")?;
    let g = growth.value()?;
    let a = alignment.value()?;
    let growth_receipt = g["data"]["receipt"]
        .as_u64()
        .filter(|value| *value != 0)
        .ok_or("Film Growth material has no actual receipt")?;
    let alignment_receipt = a["data"]["receipt"]
        .as_u64()
        .filter(|value| *value != 0)
        .ok_or("Film Alignment material has no actual receipt")?;
    let wafer = json!({"cvd_growth":growth_receipt});
    let result = call.result.1;
    if g["success"] != true
        || a["success"] != true
        || g["data"]["wafer_loads"] != wafer
        || a["data"]["wafer_loads"] != wafer
        || result["data"]["wafer_loads"] != wafer
        || result["data"]["inputs"] != json!([growth_receipt, alignment_receipt])
    {
        return Err("M physical result differs from its actual input's received material".into());
    }
    // The primary audit binds this exact result to its physical call and252;
    // the public FIFO audit binds its eventual Reading to that received252.
    // A subsequent G may replace the current wafer before this M returns.
    Ok(json!({
        "request_frame":request.receipt["frame_id"],
        "growth_material_frame":growth_id,"alignment_frame":alignment_id,
        "terminal_growth_frame":terminal_growth.map(|(_, id, _)|id),
        "requested_growth_frame":requested_growth.map(|(_, id, _)|id),
        "growth_receipt":growth_receipt,"alignment_receipt":alignment_receipt,
        "physical_start_row":call.started.0,"physical_return_row":call.result.0,
    }))
}
