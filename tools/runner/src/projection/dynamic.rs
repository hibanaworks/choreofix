//! Decode evidence and delegate source interpretation to hibana-epf.
use crate::evidence::Result;
use hibana::runtime::tap::{self, TapEvent};
use hibana_epf::{
    Acceptance, AuditError, AuditStorage, Capture, ExecutionStorage, Protocol, RecordId, Unfold,
    WeaveCut, WeaveCutEvidence, WeaveNode, WeaveSearchStorage,
    host::{ExecutionEvidence, try_filled},
};
use serde_json::{Value, json};
use sha2::Digest;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
};

pub(crate) fn record(value: &Value) -> Result<TapEvent> {
    let [ordinal, kind, key, arg0, arg1] = value
        .as_array()
        .map(Vec::as_slice)
        .ok_or("tap record layout")?
    else {
        return Err("tap record layout".into());
    };
    let word = |v: &Value| {
        v.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("tap record word")
    };
    let mut bytes = [0; 16];
    bytes[..4].copy_from_slice(&word(ordinal)?.to_be_bytes());
    bytes[4..6].copy_from_slice(&u16::try_from(word(kind)?)?.to_be_bytes());
    bytes[6..8].copy_from_slice(&u16::try_from(word(key)?)?.to_be_bytes());
    bytes[8..12].copy_from_slice(&word(arg0)?.to_be_bytes());
    bytes[12..].copy_from_slice(&word(arg1)?.to_be_bytes());
    Ok(bytes.into())
}

/// Interpret the captured events against the same source used to bind physical frames.
pub(super) fn interpret(
    snapshot: &[TapEvent],
    rows: &[Value],
    mut frames: BTreeMap<(u32, u16), VecDeque<u64>>,
) -> Result<Value> {
    let mut source_storage =
        vec![0; Protocol::workspace_len(snapshot).map_err(|e| format!("EPF workspace: {e:?}"))?];
    let protocol =
        Protocol::new(snapshot, &mut source_storage).map_err(|e| format!("EPF protocol: {e:?}"))?;
    let mut streams = BTreeMap::<u64, Vec<TapEvent>>::new();
    let mut journal_positions = BTreeMap::<u64, Vec<usize>>::new();
    let mut checkpoints = BTreeMap::<u64, u32>::new();
    let mut observations = Vec::new();
    let mut sessions = BTreeSet::new();
    for (journal_row, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["direction"] == "runtime")
    {
        let message = &row["message"];
        match message["type"].as_str() {
            Some("protocol_capture") => {
                let producer = message["producer"].as_u64().ok_or("capture producer")?;
                if checkpoints.contains_key(&producer) {
                    return Err("records after producer checkpoint".into());
                }
                let records = message["records"].as_array().ok_or("capture records")?;
                let stream = streams.entry(producer).or_default();
                for value in records {
                    stream.push(record(value)?);
                    journal_positions
                        .entry(producer)
                        .or_default()
                        .push(journal_row);
                    observations.push(producer);
                }
            }
            Some("protocol_checkpoint") => {
                let producer = message["producer"].as_u64().ok_or("checkpoint producer")?;
                let checkpoint = message["checkpoint"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or("missing/exhausted producer checkpoint")?;
                let session = message["session"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or("checkpoint session")?;
                if checkpoints.insert(producer, checkpoint).is_some() {
                    return Err("duplicate producer checkpoint".into());
                }
                streams.entry(producer).or_default();
                sessions.insert(session);
            }
            _ => {}
        }
    }
    if streams.is_empty() || checkpoints.len() != streams.len() {
        return Err("incomplete protocol capture inventory".into());
    }
    let producer_ids: Vec<_> = streams.keys().copied().collect();
    let observed_producers: Vec<_> = observations
        .into_iter()
        .map(|producer| {
            producer_ids
                .binary_search(&producer)
                .expect("captured producer")
        })
        .collect();
    let captures: Vec<_> = streams
        .iter()
        .map(|(producer, records)| {
            Capture::new(records, checkpoints.get(producer).copied())
                .map_err(|e| format!("EPF producer {producer}: {e:?}").into())
        })
        .collect::<Result<_>>()?;
    for record in captures.iter().flat_map(|capture| capture.records()) {
        if matches!(
            record.id(),
            tap::SEND_POLL
                | tap::ENDPOINT_SEND
                | tap::ENDPOINT_RECV
                | tap::ENDPOINT_SESSION
                | tap::SCOPE_REENTRY
                | tap::ROUTE_ARM_SELECTION
                | tap::RESOLVER_AUDIT
        ) && !sessions.contains(&record.arg0())
        {
            return Err("capture contains an undeclared session".into());
        }
    }
    if frames
        .keys()
        .any(|(session, _)| !sessions.contains(session))
    {
        return Err("frame has no captured session".into());
    }
    // A successful nonlocal commit needs its actual transport frame. Reject
    // missing journal evidence before allocating a source-search workspace.
    // Accepted sends without a sender commit or receive remain valid prefixes.
    let mut commits = BTreeMap::<(u32, u16), [usize; 2]>::new();
    for event in captures.iter().flat_map(|capture| capture.records()) {
        let direction = match event.id() {
            tap::ENDPOINT_SEND => 0,
            tap::ENDPOINT_RECV => 1,
            _ => continue,
        };
        let origin = event.arg1() as u16;
        let source = snapshot
            .get(2 + usize::from(origin))
            .filter(|row| row.id() == tap::PROJECTED_SOURCE)
            .ok_or("committed source occurrence")?;
        if source.arg0() >> 24 == (source.arg0() >> 16) & 255 {
            continue;
        }
        let key = (event.arg0(), origin);
        let count = &mut commits.entry(key).or_default()[direction];
        *count += 1;
        if *count > frames.get(&key).map_or(0, VecDeque::len) {
            return Err("committed operation lacks its transport frame".into());
        }
    }
    let count: usize = captures.iter().map(|c| c.records().len()).sum();
    // This is a finite search budget, not a completeness bound for source
    // contexts with no selected messages. Exhaustion remains an explicit error.
    let proof_limit = count
        .checked_mul(2)
        .and_then(|n| n.checked_add(1))
        .ok_or("source proof capacity overflow")?;
    let mut reports = Vec::new();
    // EPF's count-guided candidate indexes one entry per static source event.
    // Reserve that index before searching smaller arbitrary unfoldings.
    let source_events = snapshot
        .iter()
        .filter(|row| row.id() == tap::PROJECTED_SOURCE)
        .count();
    let resolver_scopes: BTreeSet<_> = snapshot
        .iter()
        .filter(|row| row.id() == tap::PROJECTED_CHOICE && row.arg1() != 0)
        .map(|row| row.causal_key())
        .collect();
    for session in sessions {
        // Visits and branch selections inform the initial unfolding size.
        // The full trace still reaches EPF, including polls and diagnostics.
        let structural_observations = captures
            .iter()
            .flat_map(|capture| capture.records())
            .filter(|record| {
                record.arg0() == session
                    && matches!(record.id(), tap::SCOPE_REENTRY | tap::ROUTE_ARM_SELECTION)
            })
            .count();
        let mut capacity = structural_observations
            .saturating_mul(2)
            .saturating_add(1)
            .max(source_events)
            .min(proof_limit);
        let mut expanded_slots = source_events;
        let mut order = vec![
            RecordId {
                producer: 0,
                ordinal: 0
            };
            count
        ];
        let mut occurrences = vec![None; count];
        let mut acceptances = vec![
            Acceptance {
                first_poll: RecordId {
                    producer: 0,
                    ordinal: 0
                },
                before: 0
            };
            count
        ];
        loop {
            let mut derivation = vec![Unfold::Source; capacity];
            let mut prospective_unfolding =
                vec![
                    Unfold::Source;
                    protocol
                        .prospective_unfolding_capacity(capacity)
                        .map_err(|e| format!("EPF prospective source capacity: {e:?}"))?
                ];
            let mut workspace = try_filled(
                protocol
                    .weave_audit_workspace_len(&captures, capacity, expanded_slots)
                    .map_err(|e| format!("EPF workspace: {e:?}"))?,
                0,
            )?;
            let finite = protocol
                .weave_storage_capacity(expanded_slots)
                .map_err(|e| format!("EPF finite-order capacity: {e:?}"))?;
            let mut nodes = try_filled(finite.nodes, WeaveNode::Original(0))?;
            let mut cuts = try_filled(
                finite.cuts,
                WeaveCut {
                    scope: 0,
                    anchor: 0,
                },
            )?;
            let mut cut_evidence = try_filled(finite.cuts, WeaveCutEvidence::new())?;
            let mut geometry = try_filled(finite.geometry, 0)?;
            let audit = match protocol.audit_with_weaves(
                &captures,
                AuditStorage {
                    unfolding: &mut derivation,
                    execution: ExecutionStorage {
                        prospective_unfolding: &mut prospective_unfolding,
                        session,
                        observed_producers: &observed_producers,
                        order: &mut order,
                        occurrences: &mut occurrences,
                        acceptances: &mut acceptances,
                    },
                },
                WeaveSearchStorage {
                    event_capacity: expanded_slots,
                    nodes: &mut nodes,
                    cuts: &mut cuts,
                    evidence: &mut cut_evidence,
                    geometry: &mut geometry,
                },
                &mut workspace,
            ) {
                Ok(audit) => audit,
                Err(AuditError::ExpandedCapacity { required, actual }) if required > actual => {
                    // Grow only to this checked candidate's actual layout.
                    // The separate derivation budget and all scorer/frame
                    // semantics remain unchanged.
                    expanded_slots = required;
                    continue;
                }
                Err(AuditError::Exhausted { .. }) if capacity < proof_limit => {
                    capacity = capacity.saturating_mul(2).min(proof_limit);
                    continue;
                }
                Err(error) => return Err(format!("EPF dynamic eligibility: {error:?}").into()),
            };
            // Preserve the complete source derivation, static selections,
            // exact nullable cuts, slot map proposal and captured occurrences.
            // The host codec grants no authority; its decoded bytes must pass
            // the SAME full checker as the CLI before they enter this report.
            let witness_bytes = ExecutionEvidence::from_audit(&audit)
                .encode()
                .map_err(|e| format!("EPF witness encoding: {e}"))?;
            ExecutionEvidence::decode(&witness_bytes)
                .map_err(|e| format!("EPF witness decoding: {e}"))?
                .check(protocol, &captures)
                .map_err(|e| format!("EPF saved witness replay: {e}"))?;
            let mut witness_hex = String::with_capacity(
                witness_bytes
                    .len()
                    .checked_mul(2)
                    .ok_or("EPF witness hex capacity overflow")?,
            );
            for byte in &witness_bytes {
                write!(witness_hex, "{byte:02x}")?;
            }
            let witness = json!({"format":"HEPC","version":witness_bytes[7],
                "encoding":"hex","bytes":witness_hex,
                "sha256":format!("{:x}",sha2::Sha256::digest(&witness_bytes))});
            let path = audit.path();
            let source = path.unfolding();
            let correspondence: Vec<_> = audit
                .execution()
                .order
                .iter()
                .zip(audit.execution().occurrences)
                .map(|(id, occurrence)| {
                    // These are the same expanded spans queried by EPF when it
                    // checks resolver observations. An attribution may be any
                    // event in the arm, rather than that arm's first message.
                    let route_visits: Vec<_> = occurrence
                        .iter()
                        .flat_map(|&event| {
                            resolver_scopes.iter().filter_map(move |&scope| {
                                path.route_visit(event, scope).map(|visit| {
                                    json!({"scope":scope,"span":visit.span,"right":visit.right})
                                })
                            })
                        })
                        .collect();
                    json!({"producer":streams.keys().nth(id.producer),
                        "ordinal":id.ordinal,"occurrence":occurrence,
                        "source_event":occurrence.and_then(|event| source.origin(event)),
                        "route_visits":route_visits})
                })
                .collect();
            // These are provenance links from the checked EPF witness, not another
            // execution model. A finite prefix may have an acceptance without a
            // send/receive commit. An effect auditor must require its own
            // relevant commits and the producer's ordered effect/capture contract.
            let mut poll_occurrences = BTreeMap::new();
            let mut send_commits = BTreeMap::new();
            let mut receive_commits = BTreeMap::new();
            for (id, occurrence) in audit
                .execution()
                .order
                .iter()
                .zip(audit.execution().occurrences)
            {
                let Some(occurrence) = occurrence else {
                    continue;
                };
                poll_occurrences.insert((id.producer, id.ordinal), *occurrence);
                let event = captures[id.producer].records()[id.ordinal];
                if matches!(event.id(), tap::ENDPOINT_SEND | tap::ENDPOINT_RECV) {
                    let producer = producer_ids[id.producer];
                    let journal_row = journal_positions
                        .get(&producer)
                        .and_then(|positions| positions.get(id.ordinal))
                        .ok_or("endpoint commit has no original journal observation")?;
                    let receipt = json!({"producer":producer,"ordinal":id.ordinal,
                    "journal_row":journal_row,"occurrence":occurrence,
                    "source_event":source.origin(*occurrence),"actor":event.causal_key()>>8,
                    "view":event.arg1()>>24});
                    let commits = if event.id() == tap::ENDPOINT_SEND {
                        &mut send_commits
                    } else {
                        &mut receive_commits
                    };
                    if commits.insert(*occurrence, receipt).is_some() {
                        return Err("one source occurrence has duplicate endpoint commits".into());
                    }
                }
            }
            let mut intervals = Vec::new();
            for acceptance in audit.execution().acceptances {
                let call = captures[acceptance.first_poll.producer].records()
                    [acceptance.first_poll.ordinal];
                let origin = call.arg1() as u16;
                let frame = frames
                    .get_mut(&(session, origin))
                    .and_then(VecDeque::pop_front)
                    .ok_or("accepted call has no unique corresponding journal frame")?;
                let occurrence = poll_occurrences
                    .get(&(
                        acceptance.first_poll.producer,
                        acceptance.first_poll.ordinal,
                    ))
                    .ok_or("acceptance lacks a checked source occurrence")?;
                let producer = producer_ids[acceptance.first_poll.producer];
                let first_poll_row = journal_positions[&producer][acceptance.first_poll.ordinal];
                intervals.push(json!({"producer":producer,"first_poll_row":first_poll_row,
                "first_poll":acceptance.first_poll.ordinal,"before":acceptance.before,"frame_id":frame,
                "occurrence":occurrence,"send_actor":call.causal_key()>>8,
                "send_view":call.causal_key() as u8,
                "send_commit":send_commits.get(occurrence),
                "receive_commit":receive_commits.get(occurrence)}));
            }
            reports.push(json!({"session":session,"expanded_events":source.event_count(),"order":correspondence,"acceptances":intervals,"execution_witness":witness}));
            break;
        }
    }
    if frames.values().any(|remaining| !remaining.is_empty()) {
        return Err("journal frame has no checked acceptance occurrence".into());
    }
    Ok(
        json!({"status":"passed","kind":"epf_source_interpretation","producer_count":captures.len(),
        "captured_records":count,"sessions":reports,"application_effects_certified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::check_dynamic as check;

    use crate::projection::tests::program;
    fn artifact(programs: Vec<Value>) -> Value {
        json!({"compiled":{"type":"compiled_projection","format_version":1,"task":"1E","programs":programs}})
    }

    fn fixture() -> (Value, Vec<Value>) {
        use hibana::{
            g,
            runtime::{program::project, tap},
        };
        let global = g::send::<7, 7, g::Msg<1, ()>>();
        let snapshot: Vec<_> = tap::projected(&project::<7>(&global))
            .map(|r| {
                [
                    r.ts(),
                    u32::from(r.id()),
                    u32::from(r.causal_key()),
                    r.arg0(),
                    r.arg1(),
                ]
            })
            .collect();
        let lane = (snapshot[2][3] >> 8) as u8;
        let artifact = artifact(vec![program(project::<7>(&global))]);
        let rows = vec![
            json!({"direction":"runtime","message":artifact["compiled"]}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[0,tap::ENDPOINT_SEND,7u16 << 8 | 1,1,7u32 << 24 | u32::from(lane) << 16]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_checkpoint","producer":42,"session":1,"checkpoint":1}}),
        ];
        (artifact, rows)
    }

    #[test]
    fn complete_prefix_uses_the_compiled_source_without_an_audit_choreography() -> Result<()> {
        let (artifact, rows) = fixture();
        let report = check(&artifact, &rows)?;
        assert_eq!(report["status"], "passed");
        assert_eq!(report["sessions"][0]["order"][0]["producer"], 42);
        assert_eq!(report["sessions"][0]["order"][0]["source_event"], 0);
        assert_eq!(report["application_effects_certified"], false);
        Ok(())
    }

    /// This reuses the existing static consumer fixture. Actual Endpoint TAP
    /// roundtrips are checked separately by EPF's thirteen-prefix integration
    /// test; this test does not manufacture an external runtime journal.
    #[test]
    fn serialized_host_witness_rechecks_the_same_static_consumer_fixture() -> Result<()> {
        let (artifact, rows) = fixture();
        let report = check(&artifact, &rows)?;
        let saved: Value = serde_json::from_slice(&serde_json::to_vec(&report)?)?;
        let evidence = &saved["sessions"][0]["execution_witness"];
        assert_eq!(evidence["format"], "HEPC");
        assert_eq!(evidence["encoding"], "hex");
        assert_eq!(evidence["version"], 2);
        let hex = evidence["bytes"].as_str().ok_or("saved HEPC hex")?;
        assert!(hex.len().is_multiple_of(2));
        let bytes = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair)?, 16).map_err(Into::into))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(
            evidence["sha256"],
            format!("{:x}", sha2::Sha256::digest(&bytes))
        );
        let projection = crate::projection::Projection::new(&artifact["compiled"])?;
        let mut storage = vec![
            0;
            Protocol::workspace_len(&projection.snapshot)
                .map_err(|e| format!("fixture protocol workspace: {e:?}"))?
        ];
        let protocol = Protocol::new(&projection.snapshot, &mut storage)
            .map_err(|e| format!("fixture protocol: {e:?}"))?;
        let records = rows[1]["message"]["records"]
            .as_array()
            .ok_or("fixture records")?
            .iter()
            .map(record)
            .collect::<Result<Vec<_>>>()?;
        let checkpoint = u32::try_from(
            rows[2]["message"]["checkpoint"]
                .as_u64()
                .ok_or("fixture checkpoint")?,
        )?;
        let captures = [Capture::new(&records, Some(checkpoint))
            .map_err(|e| format!("fixture capture: {e:?}"))?];
        let mut witness = ExecutionEvidence::decode(&bytes)?;
        witness.check(protocol, &captures)?;
        witness.session += 1;
        assert!(witness.check(protocol, &captures).is_err());
        Ok(())
    }

    #[test]
    fn acceptance_links_to_its_checked_receive_and_original_observation() -> Result<()> {
        use hibana::{g, runtime::program::project};
        let source = g::send::<7, 8, g::Msg<1, ()>>();
        let snapshot = tap::projected(&project::<7>(&source))
            .map(|r| {
                [
                    r.ts(),
                    u32::from(r.id()),
                    u32::from(r.causal_key()),
                    r.arg0(),
                    r.arg1(),
                ]
            })
            .collect::<Vec<_>>();
        let lane = (snapshot[2][3] >> 8) as u8;
        let artifact = artifact(vec![
            program(project::<7>(&source)),
            program(project::<8>(&source)),
        ]);
        let mut rows = vec![
            json!({"direction":"runtime","message":artifact["compiled"]}),
            json!({"direction":"runtime","message":{"type":"protocol_frame","action":"send",
                "session":1,"frame_id":19,"frame_label":0,"lane":lane,"source":7,"target":8,"payload":[]}}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[0,tap::SEND_POLL,7u16<<8|7,1,0xffff0000u32]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[1,tap::ENDPOINT_SEND,7u16<<8|1,1,7u32<<24|u32::from(lane)<<16]]}}),
            json!({"direction":"external","message":{"type":"unrelated_observation"}}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[2,tap::ENDPOINT_RECV,8u16<<8|2,1,8u32<<24|u32::from(lane)<<16]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_checkpoint","producer":42,"session":1,"checkpoint":3}}),
        ];
        let report = check(&artifact, &rows)?;
        let delivery = &report["sessions"][0]["acceptances"][0];
        assert_eq!(delivery["frame_id"], 19);
        assert_eq!(delivery["first_poll_row"], 2);
        assert_eq!(delivery["occurrence"], 0);
        assert_eq!(delivery["send_actor"], 7);
        assert_eq!(delivery["send_view"], 7);
        assert_eq!(
            delivery["receive_commit"],
            json!({"producer":42,"ordinal":2,"journal_row":5,
            "occurrence":0,"source_event":0,"actor":8,"view":8})
        );
        rows.remove(5);
        rows[5]["message"]["checkpoint"] = json!(2);
        let prefix = check(&artifact, &rows)?;
        assert!(
            prefix["sessions"][0]["acceptances"][0]["receive_commit"].is_null(),
            "a finite accepted prefix does not invent the receiver's commit"
        );
        Ok(())
    }

    #[test]
    fn observation_arrival_order_survives_producer_grouping() -> Result<()> {
        use hibana::{g, runtime::program::project};
        let global = g::par(
            g::send::<7, 7, g::Msg<1, ()>>(),
            g::send::<8, 8, g::Msg<2, ()>>(),
        );
        let snapshot: Vec<_> = tap::projected(&project::<7>(&global))
            .map(|r| {
                [
                    r.ts(),
                    u32::from(r.id()),
                    u32::from(r.causal_key()),
                    r.arg0(),
                    r.arg1(),
                ]
            })
            .collect();
        let lanes = [(snapshot[2][3] >> 8) as u8, (snapshot[3][3] >> 8) as u8];
        let artifact = artifact(vec![
            program(project::<7>(&global)),
            program(project::<8>(&global)),
        ]);
        let mut rows = vec![
            json!({"direction":"runtime","message":artifact["compiled"]}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":90,
                "records":[[0,tap::ENDPOINT_SEND,7u16 << 8 | 1,1,7u32 << 24 | u32::from(lanes[0]) << 16]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":10,
                "records":[[0,tap::ENDPOINT_SEND,8u16 << 8 | 1,1,8u32 << 24 | u32::from(lanes[1]) << 16 | 1]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_checkpoint","producer":90,"session":1,"checkpoint":1}}),
            json!({"direction":"runtime","message":{"type":"protocol_checkpoint","producer":10,"session":1,"checkpoint":1}}),
        ];
        assert_eq!(
            check(&artifact, &rows)?["sessions"][0]["order"][0]["producer"],
            90
        );
        rows.swap(1, 2);
        assert_eq!(
            check(&artifact, &rows)?["sessions"][0]["order"][0]["producer"],
            10
        );
        Ok(())
    }

    #[test]
    fn missing_or_reused_producer_evidence_never_yields_a_dynamic_certificate() {
        let (artifact, rows) = fixture();
        assert!(check(&artifact, &rows[..1]).is_err());
        assert!(check(&artifact, &[rows[0].clone(), rows[2].clone()]).is_err());
        let mut duplicate = rows.clone();
        duplicate.push(rows[2].clone());
        assert!(check(&artifact, &duplicate).is_err());
        let mut missing = rows.clone();
        missing[1]["message"]["records"] = json!([]);
        assert!(check(&artifact, &missing).is_err());
        let mut exhausted = rows.clone();
        exhausted[2]["message"]["checkpoint"] = Value::Null;
        assert!(check(&artifact, &exhausted).is_err());
    }
}
