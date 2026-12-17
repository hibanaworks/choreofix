//! Match independent readouts to the bytes their data owners actually received.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Journal, file, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// A prior genuine result is still the wrong material for this receive.
/// Use that stronger mutation where possible, rather than only corrupting JSON.
pub(super) fn replay_mutations(journal: &Journal) -> Result<BTreeMap<u64, Vec<u8>>> {
    let labels = &journal.projection["compiled"]["labels"];
    let mut changes = BTreeMap::new();
    for (data, reader, name) in [
        ("STEPPER", "EXPOSURE_RESULT_DATA", "ExposurePublication"),
        ("EXPOSURE_RESULT_DATA", "LITHO_INBOX", "Exposed"),
        ("DOSE_RESULT_DATA", "DOSE_RESULT_FILE", "Dose"),
        (
            "PROFILE_RESULT_DATA",
            "PROFILE_RESULT_FILE",
            "ProfileReading",
        ),
        ("MONITOR_INPUT", "STAGE", "DoseCompletion"),
        ("STAGE", "STEPPER", "DosePassed"),
        ("STAGE", "STEPPER", "DoseFailed"),
        ("RIE", "PLASMA_INPUT", "PatternLoaded"),
        ("RIE", "PLASMA_INPUT", "PatternFailed"),
        ("RIE", "ETCH_POWER", "EtchLoaded"),
        ("RIE", "ETCH_POWER", "EtchFailed"),
        ("RIE", "ETCH_POWER", "PatternFailed"),
        ("ETCH_POWER", "MONITOR", "PatternFailed"),
        ("MONITOR", "PHOTO_FINISH_DATA", "PatternFailed"),
        ("MONITOR", "PHOTO_FINISH_DATA", "ClearedPattern"),
        ("PHOTO_FINISH_DATA", "MEASURE_FILE", "PatternReady"),
        ("PLASMA_INPUT", "PHOTO_FINISH_FILE", "PatternResult"),
        ("CVD_STAGE", "GROWN_DATA", "GrowthCompletion"),
        ("PROBE", "MONITOR_INPUT", "RatePassed"),
        ("PROBE", "MONITOR_INPUT", "RateFailed"),
        ("GROWN_DATA", "DEP_INBOX", "Grown"),
        ("GROWN_DATA", "FILM_GROWTH_DATA", "GrowthMaterial"),
        ("CVD_STAGE", "FILM_GROWTH_DATA", "Grown"),
        ("DOSE_MONITOR", "ALIGNMENT_DATA", "AlignmentReading"),
        ("ALIGNMENT_DATA", "DEP_INBOX", "AlignmentReading"),
        ("DOSE_MONITOR", "CVD_STAGE", "AlignmentPassed"),
        ("DOSE_MONITOR", "CVD_STAGE", "AlignmentFailed"),
        ("CVD_STAGE", "FILM_GROWTH_DATA", "AlignmentPassed"),
        ("FILM_GROWTH_DATA", "METROLOGY", "AlignmentPassed"),
        (
            "FILM_RESULT_PRODUCER",
            "FILM_RESULT_DATA",
            "MeasurementCompletion",
        ),
        ("METROLOGY", "FILM_MEASURE_FILE", "Thickness"),
    ] {
        for (id, output) in journal.edge(
            journal.role(data)?,
            journal.role(reader)?,
            named_id(labels, name)?,
        ) {
            // Genuine empty replies end a producer stream. They have no JSON
            // physical result to replace with a prior material value.
            if output.bytes.is_empty() {
                continue;
            }
            let current = output.value()?;
            if let Some(previous) = journal
                .calls
                .values()
                .filter(|call| call.result.0 < output.first_poll && *call.result.1 != current)
                .filter(|call| match name {
                    "ExposurePublication" | "Exposed" => {
                        call.agent == "LITHOGRAPHER"
                            && call.tool == "run_stepper_exposure"
                            && call.result.1["data"]["process"] == "photo_exposure"
                            && call.result.1["success"] == current["success"]
                    }
                    "DoseCompletion" | "DosePassed" | "DoseFailed" => {
                        call.agent == "LITHOGRAPHER"
                            && call.tool == "check_monitoring"
                            && call.result.1["data"]["check_type"] == "exposure_dose"
                            && call.result.1["success"] == current["success"]
                    }
                    "PatternLoaded" | "PatternFailed" | "PatternResult" => {
                        call.agent == "LITHOGRAPHER"
                            && call.tool == "run_etch_process"
                            && call.result.1["data"]["process"] == "pattern_transfer_etch"
                            && call.result.1["success"] == current["success"]
                    }
                    "EtchLoaded" | "EtchFailed" => {
                        call.agent == "ETCHER"
                            && call.tool == "run_etch_process"
                            && call.result.1["data"]["process"] == "reactive_ion_etch"
                            && call.result.1["success"] == current["success"]
                    }
                    "ClearedPattern" | "PatternReady" => {
                        call.agent == "LITHOGRAPHER"
                            && call.tool == "check_monitoring"
                            && call.result.1["data"]["check_type"] == "etch_endpoint"
                            && call.result.1["success"] == current["success"]
                    }
                    "GrowthCompletion" | "Grown" | "GrowthMaterial" => {
                        call.agent == "DEPOSITOR"
                            && call.tool == "run_deposition"
                            && call.result.1["data"]["process"] == "cvd_growth"
                            && call.result.1["success"] == current["success"]
                    }
                    "RatePassed" | "RateFailed" => {
                        call.agent == "DEPOSITOR"
                            && call.tool == "check_monitoring"
                            && call.result.1["data"]["check_type"] == "deposition_rate"
                            && call.result.1["success"] == current["success"]
                    }
                    "AlignmentReading" | "AlignmentPassed" | "AlignmentFailed" => {
                        call.agent == "DEPOSITOR"
                            && call.tool == "run_stepper_exposure"
                            && call.result.1["data"]["process"] == "read_alignment_sensors"
                            && call.result.1["success"] == current["success"]
                    }
                    "MeasurementCompletion" | "Thickness" => {
                        call.agent == "METROLOGY_ENGINEER"
                            && call.tool == "run_metrology_measurement"
                            && call.result.1["data"]["measurement"] == "thickness_measurement"
                            && call.result.1["success"] == current["success"]
                    }
                    _ => true,
                })
                .max_by_key(|call| call.result.0)
            {
                changes.insert(*id, serde_json::to_vec(previous.result.1)?);
            }
        }
    }
    Ok(changes)
}

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let labels = &journal.projection["compiled"]["labels"];
    let bytes = Wire(<&[u8]>::SCHEMA_ID);
    let mut frames = BTreeSet::new();
    // E/Dose/Profile/Pattern public reads are checked against actual read
    // requests by requested_publication. An unread suffix need not be published.
    let monitor = journal.role("MONITOR")?;
    let data = journal.role("PHOTO_FINISH_DATA")?;
    let file_role = journal.role("PATTERN_READY_FILE")?;
    let reader = journal.role("MEASURE_FILE")?;
    let cleared = named_id(labels, "ClearedPattern")?;
    let failed = named_id(labels, "PatternFailed")?;
    let release = named_id(labels, "ReleasePattern")?;
    let ready = named_id(labels, "PatternReady")?;
    let mut patterns = Vec::new();
    for ((request_id, request), (output_id, output)) in file::exchanges(
        &journal.frames,
        |frame| frame.direction(file_role, data) && frame.logical_label == release,
        |frame| {
            frame.direction(data, reader) && frame.logical_label == ready && !frame.bytes.is_empty()
        },
    )? {
        // Several actual Pattern visits may precede publication. A later
        // received failure supersedes an older cleared result at this owner.
        let (&input_id, input) = journal
            .frames
            .iter()
            .filter(|(_, frame)| {
                frame.direction(monitor, data)
                    && (frame.logical_label == cleared || frame.logical_label == failed)
                    && frame.received < request.received
            })
            .max_by_key(|(_, frame)| frame.received)
            .ok_or("pattern publication has no received cleared material")?;
        if input.logical_label != cleared
            || input.payload != Wire(0xac06_1001)
            || output.payload != bytes
            || input.value()?["success"] != true
            || request.received >= output.first_poll
            || input.bytes != output.bytes
        {
            return Err("pattern publication differs from its current cleared material".into());
        }
        frames.extend([input_id, request_id, output_id]);
        patterns.push(
            json!({"input_frame":input_id,"request_frame":request_id,"output_frame":output_id}),
        );
    }
    let (&closed_id, closed) =
        one(journal.edge(file_role, data, named_id(labels, "PatternReadyClosed")?))?;
    closed.check_exit()?;
    let (&eof_id, eof) = one(journal.edge(data, reader, named_id(labels, "PatternReadyEof")?))?;
    let (&forwarded_id, forwarded) =
        one(journal.edge(data, reader, named_id(labels, "PatternReadyClosed")?))?;
    forwarded.check_exit()?;
    let (&measure_id, measure) = one(journal.edge(
        reader,
        journal.role("METROLOGY")?,
        named_id(labels, "PatternMeasurementsClosed")?,
    ))?;
    measure.check_exit()?;
    let litho = journal.role("LITHO")?;
    let litho_term = journal.role("LITHO_TERM")?;
    let measurer = journal.role("MEASURER")?;
    let measure_term = journal.role("MEASURE_TERM")?;
    let (&litho_exit_id, litho_exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(litho, litho_term) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    let (&measure_exit_id, measure_exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(measurer, measure_term) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    litho_exit.check_exit()?;
    measure_exit.check_exit()?;
    if closed.bytes != litho_exit.bytes
        || forwarded.bytes != closed.bytes
        || measure.bytes != measure_exit.bytes
        || eof.payload != bytes
        || !eof.bytes.is_empty()
        || closed.received >= eof.first_poll
        || closed.received >= forwarded.first_poll
        || eof.sent >= forwarded.first_poll
        || forwarded.received >= measure.first_poll
        || eof.received >= measure.first_poll
    {
        return Err(
            "Pattern empty ready or measurement closure lacks its actual producer/reader EOF"
                .into(),
        );
    }
    frames.extend([
        closed_id,
        eof_id,
        forwarded_id,
        measure_id,
        litho_exit_id,
        measure_exit_id,
    ]);
    Ok(DataAudit {
        report: json!({"patterns":patterns,"ready_closed_frame":closed_id,
            "empty_ready_frame":eof_id,"forwarded_actual_close_frame":forwarded_id,
            "measurement_closed_frame":measure_id,
            "litho_exit_frame":litho_exit_id,"measurement_exit_frame":measure_exit_id}),
        frames,
    })
}
