//! Match actual nonzero reads to received FIFO material and genuine producer EOF.
use super::DataAudit;
use crate::{
    evidence::Result,
    journal::{Journal, file, one},
    projection::{ProjectedPayload::Wire, named_id},
};
use hibana::runtime::wire::WirePayload;
use hibana_wasip1_runtime::protocol::FdReadReq;
use serde_json::json;
use std::collections::BTreeSet;

struct Stream {
    origin: &'static str,
    data: &'static str,
    inputs: &'static [(&'static str, u32)],
    reader: &'static str,
    server: &'static str,
    request: &'static str,
    output: &'static str,
    reader_close: &'static str,
    fd: u8,
    eof_origin: &'static str,
    eof: &'static str,
}

pub(super) fn check(journal: &Journal) -> Result<DataAudit> {
    const BYTES: u32 = <&[u8]>::SCHEMA_ID;
    let labels = &journal.projection["compiled"]["labels"];
    let mut frames = BTreeSet::new();
    let mut publications = Vec::new();
    // Descriptor identities are the task's actual FdSpec values. The original
    // WASI buffer owns subsequent chunks and EOF of each individual JSON value.
    for stream in [
        Stream {
            origin: "STEPPER",
            data: "EXPOSURE_RESULT_DATA",
            inputs: &[("ExposurePublication", BYTES)],
            reader: "LITHO_INBOX",
            server: "EXPOSURE_RESULT_DATA",
            request: "ReadExposed",
            output: "Exposed",
            reader_close: "PublishedReaderClosed",
            fd: 4,
            eof_origin: "STEPPER",
            eof: "ExposureResultClosed",
        },
        Stream {
            origin: "MONITOR_INPUT",
            data: "DOSE_RESULT_DATA",
            inputs: &[("Dose", BYTES)],
            reader: "DOSE_RESULT_FILE",
            server: "DOSE_RESULT_DATA",
            request: "ReadDose",
            output: "Dose",
            reader_close: "PublishedReaderClosed",
            fd: 5,
            eof_origin: "MONITOR_INPUT",
            eof: "DoseResultClosed",
        },
        Stream {
            origin: "RIE",
            data: "PROFILE_RESULT_DATA",
            inputs: &[("ProfileReading", BYTES)],
            reader: "PROFILE_RESULT_FILE",
            server: "PROFILE_RESULT_DATA",
            request: "ReadProfile",
            output: "ProfileReading",
            reader_close: "PublishedReaderClosed",
            fd: 6,
            eof_origin: "RIE",
            eof: "ProfileResultClosed",
        },
        Stream {
            origin: "RIE",
            data: "PLASMA_INPUT",
            inputs: &[
                ("PatternLoaded", 0xac06_1001),
                ("PatternFailed", 0xac06_1000),
            ],
            reader: "PHOTO_FINISH_FILE",
            server: "PLASMA_INPUT",
            request: "ReadPattern",
            output: "PatternResult",
            reader_close: "PublishedReaderClosed",
            fd: 7,
            eof_origin: "RIE",
            eof: "PatternInputClosed",
        },
        Stream {
            origin: "CVD_STAGE",
            data: "GROWN_DATA",
            inputs: &[("GrowthCompletion", BYTES)],
            reader: "DEP_INBOX",
            server: "GROWN_DATA",
            request: "ReadGrown",
            output: "Grown",
            reader_close: "GrownReaderClosed",
            fd: 4,
            eof_origin: "CVD_STAGE",
            eof: "GrownClosed",
        },
        Stream {
            origin: "DOSE_MONITOR",
            data: "ALIGNMENT_DATA",
            inputs: &[("AlignmentReading", BYTES)],
            reader: "DEP_INBOX",
            server: "ALIGNMENT_DATA",
            request: "ReadAlignmentResult",
            output: "AlignmentReading",
            reader_close: "AlignmentReaderClosed",
            fd: 6,
            eof_origin: "DOSE_MONITOR",
            eof: "AlignmentProducerClosed",
        },
        Stream {
            origin: "FILM_RESULT_PRODUCER",
            data: "FILM_RESULT_DATA",
            inputs: &[("MeasurementCompletion", BYTES)],
            reader: "FILM_MEASURE_FILE",
            server: "METROLOGY",
            request: "ReadFilmReading",
            output: "Thickness",
            reader_close: "FilmReaderClosed",
            fd: 8,
            eof_origin: "FILM_RESULT_PRODUCER",
            eof: "FilmResultClosed",
        },
    ] {
        let origin = journal.role(stream.origin)?;
        let data_role = journal.role(stream.data)?;
        let reader = journal.role(stream.reader)?;
        let server = journal.role(stream.server)?;
        let input_labels = stream
            .inputs
            .iter()
            .map(|&(name, schema)| Ok((named_id(labels, name)?, schema)))
            .collect::<Result<Vec<_>>>()?;
        let request_label = named_id(labels, stream.request)?;
        let output_label = named_id(labels, stream.output)?;
        let (&close_id, close) =
            one(journal.edge(reader, server, named_id(labels, stream.reader_close)?))?;
        close.check_exit()?;
        let (&producer_id, producer) = one(journal.edge(
            journal.role(stream.eof_origin)?,
            data_role,
            named_id(labels, stream.eof)?,
        ))?;
        producer.check_exit()?;
        frames.extend([close_id, producer_id]);
        // M's public endpoint7 forwards the actual read to its single data
        // owner83. Bind both real exchanges, including true empty EOF, rather
        // than jumping from physical252 straight to the public Reading.
        let mut forwarded = file::exchanges(
            &journal.frames,
            |frame| {
                data_role != server
                    && frame.direction(server, data_role)
                    && frame.logical_label == request_label
            },
            |frame| {
                data_role != server
                    && frame.direction(data_role, server)
                    && frame.logical_label == output_label
            },
        )?
        .into_iter();
        if data_role != server {
            let (&forward_close_id, forward_close) =
                one(journal.edge(server, data_role, named_id(labels, stream.reader_close)?))?;
            forward_close.check_exit()?;
            if forward_close.bytes != close.bytes || forward_close.first_poll <= close.received {
                return Err(
                    "result data reader EOF differs from its actual received public EOF".into(),
                );
            }
            frames.insert(forward_close_id);
        }
        let mut inputs = journal
            .frames
            .iter()
            .filter(|(_, frame)| {
                frame.direction(origin, data_role)
                    && input_labels
                        .iter()
                        .any(|&(label, _)| label == frame.logical_label)
            })
            .collect::<Vec<_>>();
        inputs.sort_by_key(|(_, frame)| frame.received);
        let total = inputs.len();
        let mut unread = inputs.into_iter();
        let mut served = Vec::new();
        let mut eof_reads = Vec::new();
        for ((request_id, request), (output_id, output)) in file::exchanges(
            &journal.frames,
            |frame| frame.direction(reader, server) && frame.logical_label == request_label,
            |frame| frame.direction(server, reader) && frame.logical_label == output_label,
        )? {
            request.validate::<FdReadReq>()?;
            if request.bytes.first().copied() != Some(stream.fd)
                || request.bytes.get(1).copied().unwrap_or(0) == 0
            {
                return Err("requested result is not this file's actual nonzero read".into());
            }
            if output.payload != Wire(BYTES)
                || request.received >= output.first_poll
                || output.received >= close.received
            {
                return Err("requested publication is outside its real read lifetime".into());
            }
            frames.extend([request_id, output_id]);
            let material_delivery_poll = if data_role != server {
                let ((forward_request_id, forward_request), (forward_output_id, forward_output)) =
                    forwarded
                        .next()
                        .ok_or("public Reading has no actual forwarded data read")?;
                forward_request.validate::<FdReadReq>()?;
                if forward_request.bytes != request.bytes
                    || forward_request.first_poll <= request.received
                    || forward_output.payload != Wire(BYTES)
                    || forward_output.bytes != output.bytes
                    || forward_output.first_poll <= forward_request.received
                    || output.first_poll <= forward_output.received
                {
                    return Err("public Reading differs from its actual83 read exchange".into());
                }
                frames.extend([forward_request_id, forward_output_id]);
                forward_output.first_poll
            } else {
                output.first_poll
            };
            if output.bytes.is_empty() {
                // Empty is a true producer EOF after exhausting all material.
                // It is never counted as a physical simulator result.
                if unread.len() != 0 || producer.received >= material_delivery_poll {
                    return Err("empty result precedes real producer EOF or unread data".into());
                }
                eof_reads.push(json!({"request_frame":request_id,"output_frame":output_id,
                    "producer_eof_frame":producer_id}));
                continue;
            }
            let (&input_id, input) = unread
                .next()
                .ok_or("public result has no unread actual private result")?;
            if !input_labels.iter().any(|&(label, schema)| {
                input.logical_label == label && input.payload == Wire(schema)
            }) || input.received >= material_delivery_poll
                || input.bytes != output.bytes
            {
                return Err("requested publication differs from its received FIFO material".into());
            }
            frames.insert(input_id);
            served.push(json!({"input_frame":input_id,"request_frame":request_id,
                "output_frame":output_id}));
        }
        if forwarded.next().is_some() {
            return Err("unmatched actual83 read remains after public Reading exchanges".into());
        }
        // The physical effect checker binds every private result to its call.
        // A closed reader may discard the unrequested suffix of its actual FIFO.
        publications.push(json!({
            "data_role":stream.data,"reader_close_frame":close_id,
            "producer_eof_frame":producer_id,"received_private_results":total,
            "unrequested_results_after_reader_close":total - served.len(),
            "served":served,"eof_reads":eof_reads,
        }));
    }
    Ok(DataAudit {
        report: json!(publications),
        frames,
    })
}
