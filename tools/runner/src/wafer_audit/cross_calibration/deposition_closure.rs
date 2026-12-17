//! Match G/A producer and reader status bytes to their actual closing inputs.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Frame, Journal, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use serde_json::json;
use std::collections::BTreeSet;

fn forwarded(status: &Frame<'_>, predecessor: &Frame<'_>) -> Result<()> {
    status.check_exit()?;
    if status.bytes != predecessor.bytes || status.first_poll <= predecessor.received {
        return Err("deposition closure differs from its actual received status".into());
    }
    Ok(())
}

fn guest_status(status: &Frame<'_>, exit: &Frame<'_>) -> Result<()> {
    status.check_exit()?;
    if status.bytes != exit.bytes {
        return Err("deposition status differs from its actual guest exit".into());
    }
    Ok(())
}

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    let labels = &journal.projection["compiled"]["labels"];
    let cvd = journal.role("CVD_STAGE")?;
    let file_role = journal.role("DEP_INBOX")?;
    let guest = journal.role("DEP")?;
    let terminal = journal.role("DEP_TERM")?;
    let stepper = journal.role("STEPPER")?;
    let dose = journal.role("DOSE_MONITOR")?;
    let probe = journal.role("PROBE")?;
    let monitor = journal.role("MONITOR_INPUT")?;
    let (&exit_id, exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(guest, terminal) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    let (&input_id, input) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(file_role, cvd) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    exit.check_exit()?;
    // The host obtains status from guest.run(). Its business-file close may
    // precede the separate terminal's receive of the same Exit status. Do not
    // invent a transport dependency between those independent publications.
    guest_status(input, exit)?;
    let mut frames = BTreeSet::from([exit_id, input_id]);

    let mut services = Vec::new();
    let mut alignment_closed = None;
    for (name, edges) in [
        ("AlignmentInputClosed", [(cvd, stepper), (stepper, dose)]),
        ("ProbeInputClosed", [(cvd, probe), (probe, monitor)]),
    ] {
        let label = named_id(labels, name)?;
        let mut predecessor = input;
        let mut status_frames = Vec::new();
        for (from, to) in edges {
            let (&id, status) = one(journal.edge(from, to, label))?;
            forwarded(status, predecessor)?;
            predecessor = status;
            frames.insert(id);
            status_frames.push(id);
        }
        if name == "AlignmentInputClosed" {
            alignment_closed = Some(predecessor);
        }
        services.push(json!({"kind":name,"status_frames":status_frames}));
    }
    let alignment_closed = alignment_closed.ok_or("missing actual alignment closure")?;

    let mut streams = Vec::new();
    for (data_name, origin, result_name, reader_close_name, producer_close_name, eof_name) in [
        (
            "GROWN_DATA",
            cvd,
            "GrowthCompletion",
            "GrownReaderClosed",
            "GrownClosed",
            "GrownClosed",
        ),
        (
            "ALIGNMENT_DATA",
            dose,
            "AlignmentReading",
            "AlignmentReaderClosed",
            "AlignmentProducerClosed",
            "AlignmentResultClosed",
        ),
    ] {
        let data = journal.role(data_name)?;
        let (&reader_id, reader_close) =
            one(journal.edge(file_role, data, named_id(labels, reader_close_name)?))?;
        // The guest closes these actual readers after exiting. It need not
        // request every private result before closing either reader.
        guest_status(reader_close, exit)?;
        let (&producer_id, producer_close) =
            one(journal.edge(origin, data, named_id(labels, producer_close_name)?))?;
        forwarded(
            producer_close,
            if origin == cvd {
                input
            } else {
                alignment_closed
            },
        )?;
        let (&input_eof_id, input_eof) = one(journal.edge(cvd, data, named_id(labels, eof_name)?))?;
        forwarded(input_eof, input)?;
        let (&output_eof_id, output_eof) =
            one(journal.edge(data, file_role, named_id(labels, eof_name)?))?;
        forwarded(output_eof, input_eof)?;
        let mut received_results = Vec::new();
        for (&id, result) in journal.edge(origin, data, named_id(labels, result_name)?) {
            if result.payload != Wire(<&[u8]>::SCHEMA_ID)
                || result.received >= producer_close.received
            {
                return Err("deposition producer EOF preceded an accepted result receive".into());
            }
            // Exact physical-result matching and requested FIFO public reads
            // are checked separately. This is the real producer's end marker.
            frames.insert(id);
            received_results.push(id);
        }
        frames.extend([reader_id, producer_id, input_eof_id, output_eof_id]);
        streams.push(json!({
            "data_role":data_name,"reader_close_frame":reader_id,
            "producer_close_frame":producer_id,"input_eof_frame":input_eof_id,
            "output_eof_frame":output_eof_id,"received_results":received_results,
        }));
    }
    Ok(DataAudit {
        report: json!({
            "guest_exit_frame":exit_id,"input_exit_frame":input_id,
            "services":services,"streams":streams,
        }),
        frames,
    })
}
