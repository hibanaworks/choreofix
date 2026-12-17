//! Bind resolver observations to actual retained application data.
//!
//! EPF checks source membership, actor authority, choices and unfolding. This
//! module reads its checked provenance and verifies only the data predicate
//! supplied by the application's resolver callback. It does not replay owners,
//! cursor movement, request phases, or an alternative protocol state machine.
use super::{checked_position, checked_route_visit};
use crate::{
    evidence::Result,
    journal::{Frame, Journal, one},
    projection::{
        ProjectedPayload::{Endpoint, Wire},
        named_id,
    },
};
use hibana::runtime::tap;
use hibana::runtime::wire::WirePayload;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const ALIGNMENT: u32 = 1522;
const LOAD: u32 = 1524;
const FILM: u32 = 1525;
const EXPOSURE: u32 = 1526;
const RATE: u32 = 1527;
const DEPOSITION_INPUT: u32 = 1528;
const ETCH_LOAD: u32 = 1529;
const PATTERN_PUBLICATION: u32 = 1531;
const PROFILE_CONTINUATION: u32 = 1532;

struct Datum {
    position: usize,
    frame: u64,
    value: Value,
}

fn latest(values: &[Datum], before: usize) -> Option<&Datum> {
    values
        .iter()
        .filter(|value| value.position < before)
        .max_by_key(|value| value.position)
}

/// These values are copied immediately after the named actual Endpoint
/// operation returns Ready, without an intervening await. Sender completion is
/// deliberately distinct from receiver completion and physical RPC arrival.
fn data_stream(
    journal: &Journal,
    order: &[Value],
    edge: (&str, &str, &[&str]),
    commit_name: &str,
    actor: u64,
) -> Result<Vec<Datum>> {
    let (from, to, names) = edge;
    let from = journal.role(from)?;
    let to = journal.role(to)?;
    let labels = &journal.projection["compiled"]["labels"];
    let mut values = Vec::new();
    for name in names {
        for (&id, frame) in journal.edge(from, to, named_id(labels, name)?) {
            let commit = &frame.receipt[commit_name];
            if commit["actor"] != actor {
                return Err(format!("{name} resolver datum has a different actual owner").into());
            }
            let position = checked_position(order, commit)?;
            values.push(Datum {
                position,
                frame: id,
                value: frame.value()?,
            });
        }
    }
    values.sort_by_key(|value| value.position);
    Ok(values)
}

fn poll_position(order: &[Value], frame: &Frame<'_>) -> Result<usize> {
    checked_position(
        order,
        &json!({
            "producer":frame.receipt["producer"],
            "ordinal":frame.receipt["first_poll"],
            "source_event":frame.receipt["receive_commit"]["source_event"],
            "occurrence":frame.receipt["occurrence"],
        }),
    )
}

/// The latest received DEP argument or true Exit status is retained verbatim.
/// An Exit is an i32 wire payload, not JSON and not a local completion flag.
fn deposition_input_stream(journal: &Journal, order: &[Value], actor: u64) -> Result<Vec<Datum>> {
    let mut values = data_stream(
        journal,
        order,
        (
            "DEP_INBOX",
            "CVD_STAGE",
            &["Growth", "Rate", "ReadAlignment", "ReleaseFilm"],
        ),
        "receive_commit",
        actor,
    )?;
    let from = journal.role("DEP_INBOX")?;
    let to = journal.role("CVD_STAGE")?;
    for (&id, frame) in &journal.frames {
        if !frame.direction(from, to) || frame.payload != Wire(i32::SCHEMA_ID) {
            continue;
        }
        frame.validate::<i32>()?;
        let commit = &frame.receipt["receive_commit"];
        if commit["actor"] != actor {
            return Err("DEP Exit datum has a different actual owner".into());
        }
        let status = i32::from_be_bytes(frame.bytes.as_slice().try_into()?);
        values.push(Datum {
            position: checked_position(order, commit)?,
            frame: id,
            value: Value::from(status),
        });
    }
    values.sort_by_key(|value| value.position);
    Ok(values)
}

/// This is the application's actual material predicate, evaluated from the
/// latest real values at their writes. A newer malformed/mismatched datum is
/// never replaced with an older matching receipt. No request clears the data.
fn matching_material(
    growth: Option<&Datum>,
    rate: Option<&Datum>,
    alignment: Option<&Datum>,
) -> bool {
    let (Some(growth), Some(rate), Some(alignment)) = (growth, rate, alignment) else {
        return false;
    };
    let (g, r, a) = (&growth.value, &rate.value, &alignment.value);
    let receipt = g["data"]["receipt"].as_u64();
    let rate_receipt = r["data"]["receipt"].as_u64();
    g["success"] == true
        && r["success"] == true
        && a["success"] == true
        && receipt.is_some_and(|value| value != 0)
        && rate_receipt.is_some_and(|value| value != 0)
        && g["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && r["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && a["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && r["data"]["inputs"]
            .as_array()
            .is_some_and(|values| values.len() == 1 && values[0].as_u64() == receipt)
        && a["data"]["inputs"].as_array().is_some_and(|values| {
            values.len() == 2 && values[0].as_u64() == receipt && values[1].as_u64() == rate_receipt
        })
}

/// Match the application's Ready predicate against the most recent actual
/// Endpoint result and calibrated exposure. The physical audit has already
/// checked the complete E/Dose/Profile tuple before recording its receipt.
/// Retaining older successful data never substitutes it for a newer value.
fn pattern_publication_arm(pattern: Option<&Datum>, exposure: Option<&Datum>) -> u8 {
    let Some(pattern) = pattern else {
        return 254;
    };
    let pattern = &pattern.value;
    match pattern["success"].as_bool() {
        Some(false) => return 254,
        Some(true) => {}
        None => return 255,
    }
    let Some(exposure) = exposure else {
        return 254;
    };
    let Some(current_exposure) = exposure.value["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
    else {
        return 255;
    };
    let Some(pattern_wafer) = pattern["data"]["wafer_loads"]["pattern_transfer_etch"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
    else {
        return 255;
    };
    if pattern["tool_name"] != "check_monitoring"
        || pattern["data"]["engineer"] != "LITHOGRAPHER"
        || pattern["data"]["check_type"] != "etch_endpoint"
        || pattern["data"]["receipt"]
            .as_u64()
            .is_none_or(|receipt| receipt == 0)
        || pattern["data"]["inputs"] != json!([pattern_wafer])
    {
        return 255;
    }
    if pattern["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(current_exposure) {
        return 254;
    }
    0
}

/// In addition to the actual Endpoint inspection, Ready requires that the
/// latest physical Pattern85 is the wafer inspected by that exact99. The
/// calibrated tuple was already checked against real effects and received
/// arguments; this function compares only its actual business identities.
fn fresh_pattern_publication_arm(
    inspection: Option<&Datum>,
    exposure: Option<&Datum>,
    pattern: Option<&Datum>,
) -> u8 {
    let previous = pattern_publication_arm(inspection, exposure);
    if previous != 0 {
        return previous;
    }
    let Some(pattern) = pattern else {
        return 254;
    };
    let pattern = &pattern.value;
    match pattern["success"].as_bool() {
        Some(false) => return 254,
        Some(true) => {}
        None => return 255,
    }
    let (Some(inspection), Some(exposure)) = (inspection, exposure) else {
        return 254;
    };
    let exposure_receipt = exposure.value["receipt"].as_u64();
    let profile = exposure.value["calibration"]["profile"]["result"]["data"]["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0);
    let actual_pattern = pattern["data"]["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0);
    let (Some(exposure_receipt), Some(profile), Some(actual_pattern)) =
        (exposure_receipt, profile, actual_pattern)
    else {
        return 255;
    };
    if pattern["tool_name"] != "run_etch_process"
        || pattern["data"]["engineer"] != "LITHOGRAPHER"
        || pattern["data"]["process"] != "pattern_transfer_etch"
        || pattern["data"]["wafer_loads"]["pattern_transfer_etch"].as_u64() != Some(actual_pattern)
    {
        return 255;
    }
    if pattern["data"]["inputs"] != json!([exposure_receipt, profile])
        || pattern["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(exposure_receipt)
        || inspection.value["data"]["wafer_loads"]["pattern_transfer_etch"].as_u64()
            != Some(actual_pattern)
        || inspection.value["data"]["inputs"] != json!([actual_pattern])
    {
        return 254;
    }
    0
}

/// Mirror the whole-input1532 predicate at its actual data writes. Initial
/// absence of both records selects the ordinary input arm. An actual newer E
/// selects Profile; a fully equal calibrated E selects ordinary input. No
/// old matching value is substituted for the latest publication.
fn profile_continuation_arm(publication: Option<&Datum>, calibrated: Option<&Datum>) -> u8 {
    let Some(publication) = publication else {
        return if calibrated.is_none() { 1 } else { 255 };
    };
    let publication = &publication.value;
    let result = &publication["result"];
    let Some(receipt) = result["data"]["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
    else {
        return 255;
    };
    if !publication["arguments"].is_object()
        || result["success"] != true
        || result["tool_name"] != "run_stepper_exposure"
        || result["data"]["engineer"] != "LITHOGRAPHER"
        || result["data"]["process"] != "photo_exposure"
        || result["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(receipt)
    {
        return 255;
    }
    let Some(calibrated) = calibrated else {
        return 0;
    };
    let Some(previous) = calibrated.value["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
    else {
        return 255;
    };
    if receipt != previous {
        0
    } else if publication == &calibrated.value["completion"] {
        1
    } else {
        255
    }
}

pub(super) fn check(journal: &Journal, effects: &[Value]) -> Result<Value> {
    let compiled = &journal.projection["compiled"];
    let rows = compiled["programs"]
        .as_array()
        .and_then(|programs| programs.first())
        .and_then(|program| program["rows"].as_array())
        .ok_or("15M compiled source rows")?;
    let mut sites = BTreeMap::new();
    for row in rows {
        let row = crate::projection::tap_event(row)?;
        if row.id() != tap::PROJECTED_CHOICE || row.arg1() == 0 {
            continue;
        }
        let resolver = row.arg1() - 1;
        if !matches!(
            resolver,
            ALIGNMENT
                | LOAD
                | FILM
                | EXPOSURE
                | RATE
                | DEPOSITION_INPUT
                | ETCH_LOAD
                | PATTERN_PUBLICATION
                | PROFILE_CONTINUATION
        ) || sites
            .insert(row.causal_key(), (resolver, row.arg0()))
            .is_some()
        {
            return Err("unknown or duplicated 15M data resolver source site".into());
        }
    }
    let decisions = journal.resolver_decisions()?;
    if sites.is_empty() {
        if !decisions.is_empty() {
            return Err("15M resolver observation without a compiled resolver".into());
        }
        return Ok(json!({"compiled_sites":0,"decisions":[],"rejections":[]}));
    }
    let session_id = compiled["session"].as_u64().ok_or("15M session")?;
    let session = one(journal.execution["sessions"]
        .as_array()
        .ok_or("15M EPF sessions")?
        .iter()
        .filter(|session| session["session"] == session_id))?;
    let order = session["order"].as_array().ok_or("15M EPF order")?;
    let actor = journal.role("CVD_OPERATOR")?;
    let alignment = data_stream(
        journal,
        order,
        (
            "DOSE_MONITOR",
            "CVD_STAGE",
            &["AlignmentPassed", "AlignmentFailed"],
        ),
        "receive_commit",
        actor,
    )?;
    let physical_growth = data_stream(
        journal,
        order,
        ("CVD_STAGE", "GROWN_DATA", &["GrowthCompletion"]),
        "receive_commit",
        actor,
    )?;
    let film_growth = data_stream(
        journal,
        order,
        ("GROWN_DATA", "FILM_GROWTH_DATA", &["GrowthMaterial"]),
        "receive_commit",
        actor,
    )?;
    // A true partial-load guest Exit carries its actual terminal G result.
    // Retain that received value separately: an older requested250 may arrive
    // later, and must not erase the current terminal Growth evidence.
    let withdrawn_growth = data_stream(
        journal,
        order,
        ("CVD_STAGE", "FILM_GROWTH_DATA", &["Grown"]),
        "receive_commit",
        actor,
    )?;
    let rate = data_stream(
        journal,
        order,
        ("PROBE", "MONITOR_INPUT", &["RatePassed", "RateFailed"]),
        "send_commit",
        actor,
    )?;
    let deposition_input = if sites
        .values()
        .any(|&(resolver, _)| resolver == DEPOSITION_INPUT)
    {
        deposition_input_stream(journal, order, actor)?
    } else {
        Vec::new()
    };
    // Actual service owner118 retains the physical result at RIE44's typed
    // send, before POWER45 receives it. The guest remains the actual Etcher;
    // moving its real input Endpoint did not move this write to a peer Cell.
    let etch_actor = actor;
    let etch_load = if sites.values().any(|&(resolver, _)| resolver == ETCH_LOAD) {
        data_stream(
            journal,
            order,
            ("RIE", "ETCH_POWER", &["EtchLoaded", "EtchFailed"]),
            "send_commit",
            etch_actor,
        )?
    } else {
        Vec::new()
    };
    // MONITOR21 is a real view loaned to actor67. Its failure receive and
    // successful99 send write this actor's own data. DATA66 is owned by49;
    // its later receive is not the callback's write boundary.
    let pattern_actor = actor;
    let pattern_material = if sites
        .values()
        .any(|&(resolver, _)| resolver == PATTERN_PUBLICATION)
    {
        let mut values = data_stream(
            journal,
            order,
            ("MONITOR", "PHOTO_FINISH_DATA", &["ClearedPattern"]),
            "send_commit",
            pattern_actor,
        )?;
        values.extend(data_stream(
            journal,
            order,
            ("ETCH_POWER", "MONITOR", &["PatternFailed"]),
            "receive_commit",
            pattern_actor,
        )?);
        values.sort_by_key(|datum| datum.position);
        values
    } else {
        Vec::new()
    };

    // RIE44 writes its own actual85/first86 immediately after its send to47.
    // These are physical Pattern outcomes, not P requests or completion flags.
    let pattern_load = if sites
        .values()
        .any(|&(resolver, _)| resolver == PATTERN_PUBLICATION)
    {
        data_stream(
            journal,
            order,
            ("RIE", "PLASMA_INPUT", &["PatternLoaded", "PatternFailed"]),
            "send_commit",
            pattern_actor,
        )?
    } else {
        Vec::new()
    };
    let exposure_publication = if sites
        .values()
        .any(|&(resolver, _)| resolver == PROFILE_CONTINUATION)
    {
        data_stream(
            journal,
            order,
            ("STEPPER", "EXPOSURE_RESULT_DATA", &["ExposurePublication"]),
            "send_commit",
            actor,
        )?
    } else {
        Vec::new()
    };

    // The primary physical audit already binds each of these complete tuples
    // to the exact successful E, Dose and Profile calls and their request bytes.
    // Only the final E Stage8 return44→6 installs that tuple in the Cell.
    // The earlier Dose return53→6 and A return53→67 are not this write.
    let mut calibrated_exposures = Vec::new();
    for effect in effects {
        if let Some(returned) = effect["returned_stage_frame"].as_u64() {
            let frame = journal
                .frames
                .get(&returned)
                .ok_or("E Stage return frame")?;
            let stepper = journal.role("STEPPER")?;
            let stage = u8::try_from(journal.role("STAGE")?)?;
            if !frame.direction(journal.role("RIE")?, stepper)
                || frame.payload != Endpoint(stage)
                || frame.receipt["receive_commit"]["actor"] != actor
            {
                return Err("calibrated exposure write lacks its actual E Stage return".into());
            }
            let position = checked_position(order, &frame.receipt["receive_commit"])?;
            let completed = effect["completion_frame"]
                .as_u64()
                .ok_or("E completion frame")?;
            let calibration = effect["calibration_material_frame"]
                .as_u64()
                .ok_or("E calibration frame")?;
            for input in [completed, calibration] {
                let input = journal
                    .frames
                    .get(&input)
                    .ok_or("calibrated E input frame")?;
                if checked_position(order, &input.receipt["receive_commit"])? >= position {
                    return Err("calibrated E write precedes its actual tuple material".into());
                }
            }
            let completed_value = journal.frames[&completed].value()?;
            let calibration_value = journal.frames[&calibration].value()?;
            let receipt = completed_value["result"]["data"]["receipt"]
                .as_u64()
                .filter(|receipt| *receipt != 0)
                .ok_or("calibrated exposure lacks its actual nonzero receipt")?;
            calibrated_exposures.push(Datum {
                position,
                frame: returned,
                value: json!({"completion_frame":completed,"calibration_frame":calibration,
                    "receipt":receipt,"completion":completed_value,
                    "calibration":calibration_value}),
            });
        }
        if let Some(typed) = effect["rate_decision_frame"].as_u64() {
            let typed = journal
                .frames
                .get(&typed)
                .ok_or("typed Rate result frame")?;
            let reply = effect["reply_frame"]
                .as_u64()
                .ok_or("Rate public result frame")?;
            let reply = journal
                .frames
                .get(&reply)
                .ok_or("Rate public result frame")?;
            if checked_position(order, &typed.receipt["send_commit"])?
                >= poll_position(order, reply)?
            {
                return Err(
                    "Rate result publication precedes its actual retained-value write".into(),
                );
            }
        }
    }

    let mut records = BTreeSet::new();
    let mut matched = Vec::new();
    let mut rejected = Vec::new();
    let mut unavailable = Vec::new();
    for (at, record) in decisions {
        let [observed_actor, arm] = record.causal_key().to_be_bytes();
        let scope = (record.arg1() >> 16) as u16;
        let &(resolver, controller) = sites.get(&scope).ok_or("unknown 15M resolver scope")?;
        let expected_actor = match resolver {
            ETCH_LOAD => etch_actor,
            PATTERN_PUBLICATION => pattern_actor,
            _ => actor,
        };
        if u32::from(record.arg1() as u16) != resolver
            || u64::from(record.arg0()) != session_id
            || u64::from(observed_actor) != expected_actor
            || !matches!(arm, 0 | 1 | 254 | 255)
        {
            return Err("15M resolver ID, actor, session or arm differs".into());
        }
        let checked = journal.resolver_source(at, record)?;
        let position = checked_position(order, checked)?;
        let producer = checked["producer"].as_u64().ok_or("resolver producer")?;
        let (span, observed_arm) = checked_route_visit(checked, scope)?;
        if !records.insert((producer, record.ts())) {
            return Err("15M resolver repeats checked observation provenance".into());
        }
        let a = latest(&alignment, position);
        let r = latest(&rate, position);
        let physical_g = latest(&physical_growth, position);
        let withdrawn_g = latest(&withdrawn_growth, position);
        let requested_g = latest(&film_growth, position);
        let film_g = withdrawn_g.or(requested_g);
        let load_g = withdrawn_g.or(physical_g);
        let exposure = latest(&calibrated_exposures, position);
        let input = latest(&deposition_input, position);
        let etch = latest(&etch_load, position);
        let pattern = latest(&pattern_material, position);
        let loaded_pattern = latest(&pattern_load, position);
        let published_exposure = latest(&exposure_publication, position);
        let expected = match resolver {
            // No A has been received on a valid E-only/no-G shutdown. Its
            // right arm still requires the genuine DEP Exit; it grants no F
            // or M. An actual malformed result remains a resolver rejection.
            ALIGNMENT => match a {
                None => 1,
                Some(datum) => match datum.value["success"].as_bool() {
                    Some(true) => 0,
                    Some(false) => 1,
                    None => 255,
                },
            },
            LOAD => u8::from(a.is_some() && !matching_material(load_g, r, a)),
            FILM => u8::from(!matching_material(film_g, r, a)),
            EXPOSURE => u8::from(exposure.is_none()),
            RATE => match r.and_then(|datum| datum.value["success"].as_bool()) {
                Some(true) => 0,
                Some(false) => 1,
                None => 255,
            },
            DEPOSITION_INPUT => match input.map(|datum| &datum.value) {
                None | Some(Value::Object(_)) => 0,
                Some(Value::Number(value))
                    if value.as_i64().is_some_and(|n| i32::try_from(n).is_ok()) =>
                {
                    1
                }
                _ => 255,
            },
            ETCH_LOAD => match etch {
                None => 1,
                Some(value) => match value.value["success"].as_bool() {
                    Some(true) => 0,
                    Some(false) => 1,
                    None => 255,
                },
            },
            PATTERN_PUBLICATION => fresh_pattern_publication_arm(pattern, exposure, loaded_pattern),
            PROFILE_CONTINUATION => profile_continuation_arm(published_exposure, exposure),
            _ => unreachable!("compiled resolver inventory checked above"),
        };
        // Both nonselecting observations retain their distinct outcomes. The
        // EPF visit attributes the observation without allowing either to
        // select its arm or authorize a source send.
        if arm != expected || (matches!(arm, 0 | 1) && arm != observed_arm) {
            return Err(format!(
                "15M resolver {resolver} at scope {scope} differs from its actual retained data: observed {arm}, expected {expected}"
            ).into());
        }
        let audit = json!({
            "journal_row":at,"producer":producer,"ordinal":record.ts(),
            "actor":expected_actor,"session":session_id,"resolver":resolver,
            "logical_controller":controller,"scope":scope,"span":span,"arm":arm,
            "source_event":checked["source_event"],"occurrence":checked["occurrence"],
            "alignment_frame":a.map(|datum|datum.frame),
            "rate_sender_commit_frame":r.map(|datum|datum.frame),
            "physical_growth_frame":physical_g.map(|datum|datum.frame),
            "load_growth_frame":load_g.map(|datum|datum.frame),
            "film_growth_frame":film_g.map(|datum|datum.frame),
            "requested_film_growth_frame":requested_g.map(|datum|datum.frame),
            "terminal_growth_frame":withdrawn_g.map(|datum|datum.frame),
            "calibrated_stage_return_frame":exposure.map(|datum|datum.frame),
            "calibrated_exposure":exposure.map(|datum|&datum.value),
            "deposition_received_input_frame":input.map(|datum|datum.frame),
            "etch_outcome_write_frame":etch.map(|datum|datum.frame),
            "pattern_material_write_frame":pattern.map(|datum|datum.frame),
            "physical_pattern_write_frame":loaded_pattern.map(|datum|datum.frame),
            "exposure_publication_write_frame":published_exposure.map(|datum|datum.frame),
        });
        if arm == 255 {
            rejected.push(audit);
        } else if arm == 254 {
            unavailable.push(audit);
        } else {
            matched.push(audit);
        }
    }
    Ok(json!({
        "compiled_sites":sites.len(),"decisions":matched,"rejections":rejected,
        "temporary_unavailable":unavailable,
        "actual_alignment_values":alignment.len(),"actual_rate_values":rate.len(),
        "actual_growth_values":physical_growth.len(),"actual_film_growth_values":film_growth.len(),
        "actual_terminal_growth_values":withdrawn_growth.len(),
        "actual_calibrated_exposures":calibrated_exposures.len(),
        "actual_deposition_inputs":deposition_input.len(),
        "actual_etch_load_results":etch_load.len(),
        "actual_pattern_material_values":pattern_material.len(),
        "actual_physical_pattern_values":pattern_load.len(),
        "actual_exposure_publications":exposure_publication.len(),
        "authority_and_source_checked_by":"hibana-epf",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<Value> {
        let value: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/wafer-ready-domain101.json"
        ))
        .unwrap();
        let calls = value["calls"].as_array().unwrap();
        assert_eq!(calls.len(), 12);
        assert_eq!(calls[7]["success"], false);
        assert_eq!(calls[7]["data"]["status"], "missing_wafer_result");
        assert_eq!(calls[11]["success"], true);
        calls.clone()
    }

    fn material(call: &Value, position: usize) -> Datum {
        Datum {
            position,
            frame: position as u64,
            value: json!({"tool_name":call["tool"],"success":call["success"],
                "data":call["data"]}),
        }
    }

    fn exposure(call: &Value) -> Datum {
        Datum {
            position: 0,
            frame: 0,
            value: json!({"receipt":call["data"]["receipt"]}),
        }
    }

    fn completed(call: &Value) -> Value {
        json!({"arguments":call["arguments"],"result":material(call, 0).value})
    }

    fn calibrated(calls: &[Value], exposed: usize, dose: usize, profile: usize) -> Datum {
        Datum {
            position: 0,
            frame: 0,
            value: json!({"receipt":calls[exposed]["data"]["receipt"],
                "completion":completed(&calls[exposed]),
                "calibration":{"dose":completed(&calls[dose]),
                    "profile":completed(&calls[profile])}}),
        }
    }

    #[test]
    fn fresh_pattern_requires_the_current_physical_wafer() {
        let calls = fixture();
        let e1 = calibrated(&calls, 0, 1, 2);
        let e2 = calibrated(&calls, 4, 5, 8);
        let old_inspection = material(&calls[6], 1);
        let new_inspection = material(&calls[10], 2);
        let old_pattern = material(&calls[3], 1);
        let new_pattern = material(&calls[9], 2);
        assert_eq!(
            fresh_pattern_publication_arm(Some(&old_inspection), Some(&e1), Some(&old_pattern)),
            0
        );
        assert_eq!(
            fresh_pattern_publication_arm(Some(&old_inspection), Some(&e2), Some(&new_pattern)),
            254
        );
        assert_eq!(
            fresh_pattern_publication_arm(Some(&new_inspection), Some(&e2), Some(&old_pattern)),
            254
        );
        assert_eq!(
            fresh_pattern_publication_arm(Some(&new_inspection), Some(&e2), Some(&new_pattern)),
            0
        );
        assert_eq!(
            fresh_pattern_publication_arm(Some(&new_inspection), Some(&e2), None),
            254
        );
        let mut failed = material(&calls[9], 3);
        failed.value["success"] = json!(false);
        let history = [new_pattern, failed];
        assert_eq!(
            fresh_pattern_publication_arm(Some(&new_inspection), Some(&e2), latest(&history, 4)),
            254
        );
        let mut malformed = material(&calls[9], 4);
        malformed.value["data"]["wafer_loads"]["pattern_transfer_etch"] = json!(0);
        assert_eq!(
            fresh_pattern_publication_arm(Some(&new_inspection), Some(&e2), Some(&malformed)),
            255
        );
    }

    #[test]
    fn profile_continuation_uses_latest_published_and_calibrated_material() {
        let calls = fixture();
        let e1 = calibrated(&calls, 0, 1, 2);
        let e2 = calibrated(&calls, 4, 5, 8);
        let publication1 = Datum {
            position: 1,
            frame: 1,
            value: completed(&calls[0]),
        };
        let publication2 = Datum {
            position: 2,
            frame: 2,
            value: completed(&calls[4]),
        };
        assert_eq!(profile_continuation_arm(None, None), 1);
        assert_eq!(profile_continuation_arm(None, Some(&e1)), 255);
        assert_eq!(profile_continuation_arm(Some(&publication1), None), 0);
        assert_eq!(profile_continuation_arm(Some(&publication1), Some(&e1)), 1);
        assert_eq!(profile_continuation_arm(Some(&publication2), Some(&e1)), 0);
        assert_eq!(profile_continuation_arm(Some(&publication2), Some(&e2)), 1);
        let mut changed = Datum {
            position: 3,
            frame: 3,
            value: completed(&calls[4]),
        };
        changed.value["result"]["data"]["status"] = json!("different actual bytes");
        assert_eq!(profile_continuation_arm(Some(&changed), Some(&e2)), 255);
        changed.value["result"]["success"] = json!(false);
        let history = [publication1, publication2, changed];
        assert_eq!(
            profile_continuation_arm(latest(&history, 4), Some(&e2)),
            255
        );
    }

    #[test]
    fn actual_old_endpoint_is_current_for_e1_but_stale_for_e2() {
        let calls = fixture();
        let old = material(&calls[6], 1);
        let new = material(&calls[10], 2);
        let e1 = exposure(&calls[0]);
        let e2 = exposure(&calls[4]);
        assert_eq!(pattern_publication_arm(Some(&old), Some(&e1)), 0);
        assert_eq!(pattern_publication_arm(Some(&old), Some(&e2)), 254);
        assert_eq!(pattern_publication_arm(Some(&new), Some(&e2)), 0);
        assert_eq!(pattern_publication_arm(None, Some(&e2)), 254);
        assert_eq!(pattern_publication_arm(Some(&new), None), 254);
    }

    #[test]
    fn newer_failed_or_malformed_pattern_never_uses_an_older_success() {
        let calls = fixture();
        let e2 = exposure(&calls[4]);
        let valid = material(&calls[10], 1);
        let mut failed = material(&calls[10], 2);
        failed.value["success"] = json!(false);
        let values = [valid, failed];
        assert_eq!(pattern_publication_arm(latest(&values, 3), Some(&e2)), 254);

        let mut malformed = material(&calls[10], 3);
        malformed.value["data"]["inputs"] = calls[6]["data"]["inputs"].clone();
        assert_eq!(pattern_publication_arm(Some(&malformed), Some(&e2)), 255);
        malformed.value["data"]["inputs"] = calls[10]["data"]["inputs"].clone();
        malformed.value["success"] = json!("true");
        assert_eq!(pattern_publication_arm(Some(&malformed), Some(&e2)), 255);
    }
}
