//! Bind the Film material stream and its EOFs to actual received data/status.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Journal, file, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::json;
use std::collections::BTreeSet;

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let labels = &journal.projection["compiled"]["labels"];
    let bytes = Wire(<&[u8]>::SCHEMA_ID);
    let cvd = journal.role("CVD_STAGE")?;
    let grown = journal.role("GROWN_DATA")?;
    let material = journal.role("FILM_GROWTH_DATA")?;
    let result_data = journal.role("FILM_RESULT_DATA")?;
    let result_producer = journal.role("FILM_RESULT_PRODUCER")?;
    let metrology = journal.role("METROLOGY")?;
    let file_role = journal.role("FILM_MEASURE_FILE")?;
    let guest = journal.role("MEASURER")?;
    let terminal = journal.role("MEASURE_TERM")?;
    let (&exit_id, exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(guest, terminal) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    let (&done_id, done) = one(journal.edge(file_role, metrology, named_id(labels, "FilmDone")?))?;
    exit.check_exit()?;
    done.check_exit()?;
    // Both first publications use guest.run()'s actual status. The terminal
    // receive is not itself an input of the business-file close operation.
    if done.bytes != exit.bytes {
        return Err("Film input EOF differs from its actual guest exit".into());
    }

    let (&growth_eof_id, growth_eof) =
        one(journal.edge(file_role, material, named_id(labels, "FilmGrowthClosed")?))?;
    let (&consumer_eof_id, consumer_eof) =
        one(journal.edge(material, grown, named_id(labels, "FilmGrowthClosed")?))?;
    let (&producer_eof_id, producer_eof) = one(journal.edge(
        result_producer,
        result_data,
        named_id(labels, "FilmResultClosed")?,
    ))?;
    growth_eof.check_exit()?;
    consumer_eof.check_exit()?;
    producer_eof.check_exit()?;
    //73 owns the original guest status and sends111 then251 itself. The actual
    //81→83 result EOF derives from the same owner's actual111 receive on7,
    // after every accepted physical Reply has been drained. There is no
    // additional7→81 message in source18.
    if growth_eof.bytes != done.bytes || growth_eof.first_poll <= done.sent {
        return Err("Film consumer EOF differs from its actual guest status publication".into());
    }
    if consumer_eof.bytes != growth_eof.bytes || consumer_eof.first_poll <= growth_eof.received {
        return Err("Film consumer EOF forward differs from its actual received status".into());
    }
    if producer_eof.bytes != done.bytes || producer_eof.first_poll <= done.received {
        return Err("Film result producer EOF differs from its actual received input EOF".into());
    }
    let (&result_eof_id, result_eof) = one(journal.edge(
        result_data,
        metrology,
        named_id(labels, "FilmResultClosed")?,
    ))?;
    result_eof.check_exit()?;
    if result_eof.bytes != producer_eof.bytes || result_eof.first_poll <= producer_eof.received {
        return Err("Film report EOF differs from DATA83's actual received producer EOF".into());
    }
    let mut frames = BTreeSet::from([
        exit_id,
        done_id,
        growth_eof_id,
        consumer_eof_id,
        producer_eof_id,
        result_eof_id,
    ]);

    // DATA78 independently serves the public Grown FIFO and this material
    // FIFO. A 250 delivery consumes the next actual194 value exactly once.
    // An unopened/closed Film input may leave an unsent suffix; it cannot
    // replace that prefix with only the latest value or a prior genuine value.
    let mut inputs = journal
        .edge(cvd, grown, named_id(labels, "GrowthCompletion")?)
        .collect::<Vec<_>>();
    inputs.sort_by_key(|(_, frame)| frame.received);
    let total = inputs.len();
    let mut inputs = inputs.into_iter();
    let (&origin_eof_id, origin_eof) =
        one(journal.edge(cvd, grown, named_id(labels, "GrownClosed")?))?;
    origin_eof.check_exit()?;
    let read_label = named_id(labels, "MaterialRead")?;
    let material_label = named_id(labels, "GrowthMaterial")?;
    let material_eof_label = named_id(labels, "GrowthMaterialClosed")?;
    let mut delivered = Vec::new();
    let mut material_eof_reads = Vec::new();
    for ((request_id, request), (output_id, output)) in file::exchanges(
        &journal.frames,
        |frame| frame.direction(material, grown) && frame.logical_label == read_label,
        |frame| {
            frame.direction(grown, material)
                && [material_label, material_eof_label].contains(&frame.logical_label)
        },
    )? {
        if request.payload != Wire(<()>::SCHEMA_ID)
            || !request.bytes.is_empty()
            || output.first_poll <= request.received
            || output.received >= consumer_eof.received
        {
            return Err("Film material reply lacks its actual open254 request".into());
        }
        frames.extend([request_id, output_id]);
        if output.logical_label == material_eof_label {
            output.check_exit()?;
            if inputs.len() != 0
                || output.bytes != origin_eof.bytes
                || output.first_poll <= origin_eof.received
            {
                return Err("Film material EOF precedes true producer EOF or unread Growth".into());
            }
            frames.insert(origin_eof_id);
            material_eof_reads.push(json!({"request_frame":request_id,"eof_frame":output_id,
                "producer_eof_frame":origin_eof_id}));
            continue;
        }
        let (&input_id, input) = inputs
            .next()
            .ok_or("Film Growth material has no unread actual Growth result")?;
        if input.payload != bytes
            || output.payload != bytes
            || input.bytes != output.bytes
            || input.received >= output.first_poll
            || output.received >= consumer_eof.received
        {
            return Err("Film Growth material differs from its received FIFO result".into());
        }
        frames.extend([input_id, output_id]);
        delivered.push(
            json!({"input_frame":input_id,"request_frame":request_id,"material_frame":output_id}),
        );
    }

    // The partial-G Exit arm carries a genuine second copy of its outstanding
    // result. Bind it to both the current physical Growth and primary194. A
    // previously genuine G is not an acceptable replacement for this copy.
    let mut withdrawn_growth = Vec::new();
    for (&id, copy) in journal.edge(cvd, material, named_id(labels, "Grown")?) {
        let (&primary_id, primary) = journal
            .edge(cvd, grown, named_id(labels, "GrowthCompletion")?)
            .filter(|(_, frame)| frame.first_poll < copy.first_poll)
            .max_by_key(|(_, frame)| frame.first_poll)
            .ok_or("withdrawn Growth copy lacks its actual primary194 publication")?;
        let actual = journal
            .calls
            .values()
            .filter(|call| {
                call.agent == "DEPOSITOR"
                    && call.tool == "run_deposition"
                    && call.arguments["process"] == "cvd_growth"
                    && call.result.0 < copy.first_poll
            })
            .max_by_key(|call| call.result.0)
            .ok_or("withdrawn Growth copy lacks its current physical result")?;
        if copy.payload != bytes
            || primary.payload != bytes
            || copy.bytes != primary.bytes
            || copy.value()? != *actual.result.1
        {
            return Err(
                "withdrawn Growth material differs from its actual result/primary194".into(),
            );
        }
        frames.extend([id, primary_id]);
        withdrawn_growth.push(json!({"copy_frame":id,"primary_frame":primary_id,
            "physical_result_row":actual.result.0}));
    }

    let mut measurements = Vec::new();
    for (&id, result) in journal.edge(
        result_producer,
        result_data,
        named_id(labels, "MeasurementCompletion")?,
    ) {
        // An accepted M may still be running when the guest sends FilmDone.
        // Its actual result must reach DATA83 before that producer's EOF.
        // EPF checks the source ordering; this binds the real stream contents.
        if result.payload != bytes || result.received >= producer_eof.received {
            return Err("Film result EOF preceded an accepted result receive".into());
        }
        frames.insert(id);
        measurements.push(id);
    }
    Ok(DataAudit {
        report: json!({
            "guest_exit_frame":exit_id,"input_eof_frame":done_id,
            "growth_eof_frame":growth_eof_id,"producer_eof_frame":producer_eof_id,
            "consumer_eof_forward_frame":consumer_eof_id,
            "result_eof_forward_frame":result_eof_id,
            "received_growth_results":total,"growth_material":delivered,
            "unsent_growth_suffix_at_sink_close":total - delivered.len(),
            "material_eof_reads":material_eof_reads,"withdrawn_growth":withdrawn_growth,
            "received_measurement_results":measurements,
        }),
        frames,
    })
}
