//! Tie closed E readouts and returned views to actual input and producer receipts.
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
    let labels = &journal.projection["compiled"]["labels"];
    let guest = journal.role("LITHO")?;
    let terminal = journal.role("LITHO_TERM")?;
    let stepper = journal.role("STEPPER")?;
    let dose = journal.role("DOSE_MONITOR")?;
    let input_file = journal.role("LITHO_INBOX")?;
    let files = journal.role("LITHO_FILES")?;
    let loan = named_id(labels, "Loan")?;
    let (&exit_id, exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(guest, terminal) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    let (&input_id, input) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(input_file, stepper) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    let (&service_id, service) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(stepper, dose)
            && frame.logical_label == input.logical_label
            && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    exit.check_exit()?;
    input.check_exit()?;
    service.check_exit()?;
    // Both terminal and file status carry the same actual guest.run result;
    // independent sends need not await the terminal's remote receive.
    if input.bytes != exit.bytes
        || service.bytes != input.bytes
        || service.first_poll <= input.received
    {
        return Err("E producer closure differs from the actual received E exit status".into());
    }
    // Shared Stage termination may also wait for A input. These checks bind the
    // E status bytes to E's actual receipt; EPF owns that shared source join.
    let mut frames = BTreeSet::from([exit_id, input_id, service_id]);
    let mut streams = Vec::new();
    let definitions: &[(&str, &str, &str, &str, &[(&str, &str)])] = &[
        (
            "DOSE_RESULT_FILE",
            "DoseResultClosed",
            "Dose",
            "DOSE_RESULT_DATA",
            &[
                ("DOSE_MONITOR", "MONITOR_INPUT"),
                ("MONITOR_INPUT", "DOSE_RESULT_DATA"),
                ("DOSE_RESULT_DATA", "DOSE_RESULT_FILE"),
            ],
        ),
        (
            "PROFILE_RESULT_FILE",
            "ProfileResultClosed",
            "ProfileReading",
            "PROFILE_RESULT_DATA",
            &[
                ("DOSE_MONITOR", "RIE"),
                ("RIE", "PROFILE_RESULT_DATA"),
                ("PROFILE_RESULT_DATA", "PROFILE_RESULT_FILE"),
            ],
        ),
        (
            "LITHO_INBOX",
            "ExposureResultClosed",
            "Exposed",
            "EXPOSURE_RESULT_DATA",
            &[
                ("STEPPER", "EXPOSURE_RESULT_DATA"),
                ("EXPOSURE_RESULT_DATA", "LITHO_INBOX"),
            ],
        ),
    ];
    for &(file, closed, result, publisher, status_edges) in definitions {
        let reader = journal.role(file)?;
        let closed = named_id(labels, closed)?;
        let mut predecessor = if file == "LITHO_INBOX" {
            input
        } else {
            service
        };
        let mut statuses = Vec::new();
        for &(from, to) in status_edges {
            let (&id, status) = one(journal.edge(journal.role(from)?, journal.role(to)?, closed))?;
            status.check_exit()?;
            if status.bytes != predecessor.bytes || status.first_poll <= predecessor.received {
                return Err(
                    format!("{file} EOF differs from its actual received producer status").into(),
                );
            }
            frames.insert(id);
            statuses.push(id);
            predecessor = status;
        }
        let eof = predecessor;
        let publisher = journal.role(publisher)?;
        let (&reader_close_id, reader_close) = one(journal.edge(
            reader,
            publisher,
            named_id(labels, "PublishedReaderClosed")?,
        ))?;
        reader_close.check_exit()?;
        if reader_close.bytes != exit.bytes || eof.first_poll <= reader_close.received {
            return Err(format!("{file} public EOF precedes its real reader closure").into());
        }
        frames.insert(reader_close_id);
        let result = named_id(labels, result)?;
        let mut readouts = Vec::new();
        for (&id, readout) in journal.edge(publisher, reader, result) {
            // Enqueued EOF may precede the read of an accepted old result.
            // The actual final-status receive completes the stream.
            if readout.received >= eof.received {
                return Err(format!("{file} EOF preceded an accepted readout receive").into());
            }
            readouts.push(id);
        }
        // Source and actual receipts supply the sender after real handoffs;
        // this audit does not replay an ownership table.
        let (&returned_id, returned) = one(journal.frames.iter().filter(|(_, frame)| {
            frame.target == files
                && frame.logical_label == loan
                && frame.payload.endpoint_role().map(u64::from) == Some(reader)
        }))?;
        // Dose receives its final status before its later return. Profile and
        // Exposure return the same Endpoint first; the metadata owner receives
        // their remaining status. EPF checks those source and custody orders.
        let eof_receiver = if file == "DOSE_RESULT_FILE" {
            journal.role("CVD_OPERATOR")?
        } else {
            files
        };
        if returned.receipt["receive_commit"]["actor"] != files
            || eof.receipt["receive_commit"]["actor"] != eof_receiver
        {
            return Err(format!("{file} return or final status has the wrong recipient").into());
        }
        frames.insert(returned_id);
        streams.push(json!({
            "file":file,"status_frames":statuses,
            "reader_close_frame":reader_close_id,
            "return_frame":returned_id,"return_sender_view":returned.source,
            "final_status_receiver":eof_receiver,
            "received_readouts":readouts,
        }));
    }
    Ok(DataAudit {
        report: json!({"guest_exit_frame":exit_id,"input_exit_frame":input_id,
            "service_exit_frame":service_id,"streams":streams}),
        frames,
    })
}
