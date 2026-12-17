//! Match Pattern producer EOFs to actual input termination and accepted material.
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
    let request_file = journal.role("PHOTO_FINISH_FILE")?;
    let data = journal.role("PHOTO_FINISH_DATA")?;
    let rie = journal.role("RIE")?;
    let power = journal.role("ETCH_POWER")?;
    let monitor = journal.role("MONITOR")?;
    let plasma = journal.role("PLASMA_INPUT")?;
    let files = journal.role("LITHO_FILES")?;
    let input_closed = named_id(labels, "PatternInputClosed")?;
    let result_closed = named_id(labels, "PatternResultClosed")?;
    let material_closed = named_id(labels, "PatternMaterialClosed")?;
    let cleared = named_id(labels, "ClearedPattern")?;
    let failed = named_id(labels, "PatternFailed")?;
    let result = named_id(labels, "PatternResult")?;
    let loan = named_id(labels, "Loan")?;
    let (&exit_id, exit) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.direction(guest, terminal) && frame.payload == Wire(i32::SCHEMA_ID)
    }))?;
    exit.check_exit()?;
    let (&input_id, input) = one(journal.edge(request_file, rie, input_closed))?;
    let (&producer_id, producer) = one(journal.edge(rie, plasma, input_closed))?;
    let (&result_eof_id, result_eof) = one(journal.edge(plasma, request_file, result_closed))?;
    input.check_exit()?;
    if input.bytes != exit.bytes {
        return Err("Pattern input closure differs from the actual guest Exit result".into());
    }
    for (status, predecessor) in [(producer, input), (result_eof, producer)] {
        status.check_exit()?;
        if status.bytes != predecessor.bytes || status.first_poll <= predecessor.received {
            return Err("Pattern result EOF differs from its actual received exit status".into());
        }
    }
    // RIE also forwards the accepted input status along the material service.
    // Its first forward depends on that input, not on the independent public
    // result reader consuming EOF. POWER and MONITOR forward their own receipts.
    let (&reader_close_id, reader_close) = one(journal.edge(
        request_file,
        plasma,
        named_id(labels, "PublishedReaderClosed")?,
    ))?;
    reader_close.check_exit()?;
    if reader_close.bytes != exit.bytes || result_eof.first_poll <= reader_close.received {
        return Err("Pattern result EOF precedes its real reader closure".into());
    }
    let mut frames = BTreeSet::from([
        exit_id,
        input_id,
        producer_id,
        result_eof_id,
        reader_close_id,
    ]);
    let mut material_statuses = Vec::new();
    let mut predecessor = input;
    for (from, to) in [(rie, power), (power, monitor), (monitor, data)] {
        let (&id, status) = one(journal.edge(from, to, material_closed))?;
        status.check_exit()?;
        if status.bytes != predecessor.bytes || status.first_poll <= predecessor.received {
            return Err("Pattern material EOF differs from its actual received exit status".into());
        }
        frames.insert(id);
        material_statuses.push(id);
        predecessor = status;
    }
    let material_eof = predecessor;
    let mut received_material = Vec::new();
    for (label, payload) in [(cleared, Wire(0xac06_1001)), (failed, Wire(0xac06_1000))] {
        for (&id, material) in journal.edge(monitor, data, label) {
            if material.payload != payload || material.received >= material_eof.received {
                return Err("Pattern material EOF preceded accepted material consumption".into());
            }
            // Actual physical-result correspondence is checked separately.
            received_material.push(id);
        }
    }
    let mut received_results = Vec::new();
    for (&id, readout) in journal.edge(plasma, request_file, result) {
        // The producer may enqueue EOF while an older result is still unread.
        // The real EOF receive must be after every accepted result receive.
        if readout.payload != Wire(<&[u8]>::SCHEMA_ID) || readout.received >= result_eof.received {
            return Err("Pattern result EOF preceded an accepted public result receive".into());
        }
        received_results.push(id);
    }
    let (&returned_id, returned) = one(journal.frames.iter().filter(|(_, frame)| {
        frame.target == files
            && frame.logical_label == loan
            && frame.payload.endpoint_role().map(u64::from) == Some(request_file)
    }))?;
    // EPF binds the real Loan sender and its transfer occurrence. The metadata
    // owner receives the final status on that same returned request Endpoint.
    if returned.receipt["receive_commit"]["actor"] != files
        || result_eof.receipt["receive_commit"]["actor"] != files
    {
        return Err("Pattern request return or final status has the wrong recipient".into());
    }
    frames.insert(returned_id);
    Ok(DataAudit {
        report: json!({
            "guest_exit_frame":exit_id,"input_closed_frame":input_id,
            "producer_closed_frame":producer_id,"result_eof_frame":result_eof_id,
            "reader_close_frame":reader_close_id,
            "material_status_frames":material_statuses,"return_frame":returned_id,
            "return_sender_view":returned.source,"final_status_receiver":files,
            "received_material_frames":received_material,
            "received_result_frames":received_results,
        }),
        frames,
    })
}
