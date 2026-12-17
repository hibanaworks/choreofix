//! Immutable transport and effect observations, shared by task auditors.
pub(crate) mod file;
mod score;
pub(crate) mod submission;
pub(crate) use score::ScoreMatches;

use crate::evidence::Result;
use hibana::runtime::wire::{Payload, WirePayload};
#[cfg(test)]
use hibana_wasip1_runtime::protocol;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

pub(crate) struct Frame<'a> {
    pub(crate) logical_label: u8,
    pub(crate) source: u64,
    pub(crate) target: u64,
    pub(crate) payload: crate::projection::ProjectedPayload,
    pub(crate) bytes: Vec<u8>,
    pub(crate) sent: usize,
    pub(crate) first_poll: usize,
    pub(crate) received: usize,
    pub(crate) receipt: &'a Value,
}
impl Frame<'_> {
    pub(crate) fn direction(&self, from: u64, to: u64) -> bool {
        self.source == from && self.target == to
    }
    /// Physical actors may differ from the logical views after a delegation.
    pub(crate) fn actors(&self, sender: u64, receiver: u64) -> bool {
        self.receipt["send_actor"] == sender && self.receipt["receive_commit"]["actor"] == receiver
    }
    pub(crate) fn validate<P: WirePayload>(&self) -> Result<()> {
        if self.payload != crate::projection::ProjectedPayload::Wire(P::SCHEMA_ID) {
            return Err("WASI payload schema differs from the compiled operation".into());
        }
        P::validate_payload(Payload::new(&self.bytes))
            .map_err(|error| format!("WASI payload: {error:?}").into())
    }
    pub(crate) fn check_exit(&self) -> Result<()> {
        if self.payload != crate::projection::ProjectedPayload::Wire(i32::SCHEMA_ID)
            || self.bytes != 0i32.to_be_bytes()
        {
            return Err(format!(
                "unsuccessful exit {} -> {} (label {})",
                self.source, self.target, self.logical_label
            )
            .into());
        }
        Ok(())
    }
    pub(crate) fn value(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.bytes)?)
    }
}
/// One fully observed invocation. Positions refer to the same journal.
pub(crate) struct Call<'a> {
    pub(crate) agent: &'a str,
    pub(crate) arguments: &'a Value,
    pub(crate) tool: &'a str,
    pub(crate) emitted: usize,
    pub(crate) started: (usize, f64),
    pub(crate) ended: (usize, f64),
    pub(crate) result: (usize, &'a Value),
}
impl Call<'_> {
    fn overlaps(&self, other: &Self) -> bool {
        self.started.1.max(other.started.1) < self.ended.1.min(other.ended.1)
    }

    /// Match the scoring event to the recorded call and reply. Some simulator
    /// tools publish normalized arguments; the caller supplies those exact values.
    pub(crate) fn matches_score(&self, event: &Value, scored_arguments: &Value) -> bool {
        let result = self.result.1;
        event["agent"] == self.agent
            && event["tool"] == self.tool
            && event.get("args") == Some(scored_arguments)
            && result["success"]
                .as_bool()
                .is_some_and(|success| event["success"] == success)
            && event
                .get("result")
                .is_some_and(|value| value == &result["data"])
            && event["violations"].as_array().is_some_and(Vec::is_empty)
    }
}
/// Pair count and maximum simultaneous effects, measured from the journal timestamps.
pub(crate) struct Overlap {
    pub(crate) pairs: usize,
    pub(crate) peak: usize,
}

/// Count positive measured overlap. The journal's start/end order also
/// detects conflicting resource use when the clock cannot distinguish two rows.
pub(crate) fn exclusive_use<R: Eq + std::fmt::Debug>(
    uses: &[(impl AsRef<[R]>, &Call)],
) -> Result<Overlap> {
    resource_use(uses, |_| Ok(1))
}

fn resource_use<R: Eq + std::fmt::Debug>(
    uses: &[(impl AsRef<[R]>, &Call)],
    capacity: impl Fn(&R) -> Result<usize>,
) -> Result<Overlap> {
    let mut overlap = Overlap { pairs: 0, peak: 0 };
    for (i, (resources, call)) in uses.iter().enumerate() {
        let (row, time) = call.started;
        let active = |other: &Call| other.started.1 <= time && time < other.ended.1;
        overlap.peak = overlap
            .peak
            .max(uses.iter().filter(|(_, other)| active(other)).count());
        overlap.pairs += uses[..i]
            .iter()
            .filter(|(_, other)| call.overlaps(other))
            .count();
        for resource in resources.as_ref() {
            let limit = capacity(resource)?;
            let mut by_time = 0;
            let mut by_row = 0;
            for (_, other) in uses
                .iter()
                .filter(|(assigned, _)| assigned.as_ref().contains(resource))
            {
                by_time += usize::from(active(other));
                by_row += usize::from(other.started.0 <= row && row < other.ended.0);
            }
            if by_time > limit || by_row > limit {
                return Err(
                    format!("physical resource {resource:?} exceeds capacity {limit}").into(),
                );
            }
        }
    }
    Ok(overlap)
}

/// Take the unique unused JSON frame sent on this edge inside the interval.
/// The task checker compares its receive commit with the actual effect time.
pub(crate) fn take_json_frame<'a>(
    (frames, used): (&'a BTreeMap<u64, Frame<'a>>, &mut BTreeSet<usize>),
    (from, to, labels): (u64, u64, &[u64]),
    (value, after, before): (&Value, usize, usize),
) -> Result<&'a Frame<'a>> {
    let frame = one(frames.values().filter(|frame| {
        frame.direction(from, to)
            && labels.contains(&u64::from(frame.logical_label))
            && after < frame.sent
            && frame.sent < before
            && !used.contains(&frame.sent)
            && frame.value().is_ok_and(|actual| actual == *value)
    }))?;
    used.insert(frame.sent);
    Ok(frame)
}

/// Choose by observed chronology before comparing bytes. A reused occurrence or a
/// different payload at the chosen position cannot be replaced by another match.
pub(crate) enum ReceiptTime {
    ReceivedBefore(usize),
    SentAfter(usize),
}

impl ReceiptTime {
    fn select<'a>(
        self,
        frames: impl Iterator<Item = (&'a u64, &'a Frame<'a>)>,
    ) -> Result<(u64, &'a Frame<'a>)> {
        let (&id, frame) = match self {
            Self::ReceivedBefore(at) => frames
                .filter(|(_, frame)| frame.received < at)
                .max_by_key(|(_, frame)| frame.received),
            Self::SentAfter(at) => frames
                .filter(|(_, frame)| frame.sent > at)
                .min_by_key(|(_, frame)| frame.sent),
        }
        .ok_or("missing effect receipt on the projected edge")?;
        Ok((id, frame))
    }

    pub(crate) fn check<'a>(
        self,
        frames: impl Iterator<Item = (&'a u64, &'a Frame<'a>)>,
        used: &mut BTreeSet<u64>,
        value: &Value,
    ) -> Result<&'a Frame<'a>> {
        Self::consume(self.select(frames)?, used, value)
    }

    /// A single-use edge must have exactly one occurrence in the entire run.
    pub(crate) fn check_only<'a>(
        self,
        frames: impl Iterator<Item = (&'a u64, &'a Frame<'a>)>,
        used: &mut BTreeSet<u64>,
        value: &Value,
    ) -> Result<&'a Frame<'a>> {
        self.check(std::iter::once(one(frames)?), used, value)
    }

    /// For repeated calls sharing an edge, pair the remaining occurrences in order.
    pub(crate) fn check_remaining<'a>(
        self,
        frames: impl Iterator<Item = (&'a u64, &'a Frame<'a>)>,
        used: &mut BTreeSet<u64>,
        value: &Value,
    ) -> Result<&'a Frame<'a>> {
        let selected = self.select(frames.filter(|(id, _)| !used.contains(*id)))?;
        Self::consume(selected, used, value)
    }

    fn consume<'a>(
        (id, frame): (u64, &'a Frame<'a>),
        used: &mut BTreeSet<u64>,
        value: &Value,
    ) -> Result<&'a Frame<'a>> {
        if frame.value()? != *value {
            return Err(format!("effect receipt {id} differs from the recorded value").into());
        }
        if !used.insert(id) {
            return Err(format!("effect receipt {id} already consumed").into());
        }
        Ok(frame)
    }
}

/// Exactly one of the remaining candidate receives must match the effect.
#[track_caller]
pub(crate) fn take_unmatched<'a>(
    frames: impl IntoIterator<Item = (&'a u64, &'a Frame<'a>)>,
    used: &mut BTreeSet<u64>,
    matches: impl Fn(&Frame) -> bool,
) -> Result<&'a Frame<'a>> {
    let location = std::panic::Location::caller();
    let (&id, frame) = one(frames
        .into_iter()
        .filter(|(id, f)| !used.contains(*id) && matches(f)))
    .map_err(|error| format!("{error} at {location}"))?;
    used.insert(id);
    Ok(frame)
}

#[track_caller]
pub(crate) fn one<T>(items: impl Iterator<Item = T>) -> Result<T> {
    let mut items = items;
    let frame = items.next().ok_or("missing matching frame")?;
    if items.next().is_some() {
        return Err(format!(
            "multiple matching frames at {}",
            std::panic::Location::caller()
        )
        .into());
    }
    Ok(frame)
}
/// Match the physical participant roster to the original benchmark description.
fn participants<'a>(fixture: &'a Value, metadata: &Value) -> Result<&'a [Value]> {
    let expected = metadata["agents"]
        .as_array()
        .ok_or("benchmark participants")?;
    let actual = fixture["fixtures"]
        .as_array()
        .ok_or("recorded participants")?;
    let mut names = BTreeSet::new();
    for name in expected {
        if !names.insert(name.as_str().ok_or("benchmark participant name")?) {
            return Err("duplicate benchmark participant".into());
        }
    }
    for actor in actual {
        if !names.remove(actor["agent"].as_str().ok_or("recorded participant name")?) {
            return Err("unexpected or duplicate recorded participant".into());
        }
    }
    if !names.is_empty() {
        return Err("missing benchmark participant".into());
    }
    Ok(actual)
}

pub(crate) fn records(path: &Path) -> Result<Vec<Value>> {
    BufReader::new(fs::File::open(path)?)
        .lines()
        .map(|v| Ok(serde_json::from_str(&v?)?))
        .collect()
}

fn parse_records(text: &str) -> Result<Vec<Value>> {
    text.lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

/// The exact files used for a saved run's evidence and their content hashes.
pub(crate) struct Evidence {
    pub(crate) rows: Vec<Value>,
    pub(crate) projection: Value,
    pub(crate) events_hash: String,
    projection_hash: String,
}

impl Evidence {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let (projection, projection_hash) = crate::projection::load(path)?;
        let text = fs::read_to_string(path)?;
        let events_hash = format!("{:x}", Sha256::digest(text.as_bytes()));
        Ok(Self {
            rows: parse_records(&text)?,
            projection,
            events_hash,
            projection_hash,
        })
    }

    pub(crate) fn audit(&self, task: &str) -> Result<Value> {
        self.audit_with(task, |_, report| Ok(report))
    }

    /// Keep the checked capture and its bound frames available to offline diagnostics.
    pub(crate) fn audit_with<T>(
        &self,
        task: &str,
        finish: impl FnOnce(&Journal, Value) -> Result<T>,
    ) -> Result<T> {
        if self.projection["compiled"]["task"] != task
            || self
                .rows
                .first()
                .and_then(|row| row["message"]["task"].as_str())
                != Some(task)
        {
            return Err("expected task differs from the compiled projection or run fixture".into());
        }
        let observed = crate::projection::audit(&self.projection, &self.rows)?;
        self.with_effects(&self.rows, observed, |journal, mut report| {
            report["source_events_sha256"] = json!(self.events_hash);
            report["compiled_projection_sha256"] = json!(self.projection_hash);
            report["runtime_binary_sha256"] = self.projection["runtime_binary_sha256"].clone();
            finish(journal, report)
        })
    }

    fn with_effects<T>(
        &self,
        rows: &[Value],
        (execution, frames): (Value, crate::projection::FrameContracts),
        finish: impl FnOnce(&Journal, Value) -> Result<T>,
    ) -> Result<T> {
        let journal = read(rows, &self.projection, (&execution, frames))?;
        let report = journal.check()?;
        finish(&journal, report)
    }

    /// Replay the changed rows, including their producer capture. A mutation
    /// isolating the effect boundary must reach it with a valid EPF witness.
    pub(crate) fn reject_mutation(
        &self,
        rows: &[Value],
        require_valid_execution: bool,
    ) -> Result<(String, String)> {
        let rejection = match crate::projection::audit(&self.projection, rows) {
            Err(error) if require_valid_execution => {
                return Err(format!("effect mutation changed source execution: {error}").into());
            }
            Err(error) => error,
            Ok(observed) => self
                .with_effects(rows, observed, |_, _| Ok(()))
                .err()
                .ok_or("audit accepted the changed record")?,
        };
        let mut hash = Sha256::new();
        for row in rows {
            serde_json::to_writer(&mut hash, row)?;
            hash.update(b"\n");
        }
        Ok((format!("{:x}", hash.finalize()), rejection.to_string()))
    }

    /// Choose mutation targets from the captured application traffic, independently
    /// of the task's report of which receipts it matched.
    pub(crate) fn check_receipt_mutations(
        &self,
        task: &str,
        output: &Path,
    ) -> Result<(Value, usize)> {
        self.audit_with(task, |journal, baseline| {
            let checked = journal.receipt_mutants()?;
            fs::create_dir(output)?;
            crate::evidence::save(
                &output.join("result.json"),
                &json!({
                    "status": "passed", "task": task, "source_events_sha256": self.events_hash,
                    "application_frames": journal.application_data().count(),
                    "payloads_checked": checked.iter().filter(|v| v["kind"] == "coherent_payload_change").count(),
                    "rejected": checked.len(), "verdicts": checked,
                }),
            )?;
            Ok((baseline, checked.len()))
        })
    }
}

/// Disturb the two independently recorded wire fields of one physical acceptance.
pub(crate) fn header_mutants(
    rows: &[Value],
    id: u64,
    verify: impl Fn(&[Value]) -> Result<Value>,
) -> Result<Vec<Value>> {
    let (position, row) = one(rows.iter().enumerate().filter(|(_, row)| {
        row["direction"] == "runtime"
            && row["message"]["type"] == "protocol_frame"
            && row["message"]["action"] == "send"
            && row["message"]["frame_id"] == id
    }))?;
    let mut verdicts = Vec::new();
    for (field, mask) in [
        ("frame_label", u64::from(u16::MAX)),
        ("lane", u64::from(u8::MAX)),
    ] {
        let original = row["message"][field]
            .as_u64()
            .filter(|n| *n <= mask)
            .ok_or("wire field")?;
        let mut changed = rows.to_vec();
        changed[position]["message"][field] = json!(original ^ mask);
        let error = verify(&changed)
            .err()
            .ok_or_else(|| format!("accepted incorrect {field} on frame {id}"))?;
        verdicts.push(
            json!({"frame_id":id,"kind":format!("coherent_wrong_{field}"),
            "rejected":true,"error":error.to_string()}),
        );
    }
    Ok(verdicts)
}

fn time(row: &Value) -> Result<f64> {
    row["elapsed_seconds"]
        .as_f64()
        .filter(|t| t.is_finite() && *t >= 0.0)
        .ok_or_else(|| "invalid observation time".into())
}
/// Correlated observations owned by the offline auditor, never runtime authority.
pub(crate) struct Journal<'a> {
    rows: &'a [Value],
    pub(crate) projection: &'a Value,
    pub(crate) execution: &'a Value,
    pub(crate) participants: &'a [Value],
    pub(crate) contracts: BTreeMap<u16, crate::projection::WireContract>,
    pub(crate) frames: BTreeMap<u64, Frame<'a>>,
    pub(crate) calls: BTreeMap<u64, Call<'a>>,
    pub(crate) scored_events: &'a [Value],
    pub(crate) simulator_complete: bool,
}

impl<'a> Journal<'a> {
    pub(crate) fn check(&self) -> Result<Value> {
        let task = self.fixture()["task"].as_str().ok_or("task identity")?;
        let (_, _, task_effects) = crate::audit::task_audit(task)?;
        let mut scores = ScoreMatches::new(self);
        let mut report = task_effects(self, &mut scores)?;
        scores.finish()?;
        report["task"] = json!(task);
        report["status"] = json!("passed");
        report["violations"] = json!(0);
        report["domain_calls"] = json!(self.calls.len());
        report["simulator_complete"] = json!(self.simulator_complete);
        // The full occurrence witness is available through --audit-protocol.
        report["dynamic_protocol"] = json!({
            "status": self.execution["status"],
            "kind": self.execution["kind"],
            "producer_count": self.execution["producer_count"],
            "captured_records": self.execution["captured_records"],
            "application_effects_certified": self.execution["application_effects_certified"],
        });
        Ok(report)
    }

    /// Rebind changed transport and effect observations to the baseline EPF witness.
    pub(crate) fn check_changed_rows(&self, rows: &[Value]) -> Result<Value> {
        let frames = crate::projection::bind(self.projection, rows, &self.contracts)?;
        read(rows, self.projection, (self.execution, frames))?.check()
    }

    fn shell_edges(&self) -> BTreeSet<(u64, u64)> {
        use crate::projection::ProjectedPayload::Wire;
        self.contracts
            .values()
            .filter_map(|contract| {
                (contract.label == file::PATH_OPEN.0 && contract.payload == Wire(file::PATH_OPEN.1))
                    .then_some((u64::from(contract.source), u64::from(contract.target)))
            })
            .collect()
    }

    /// Includes application messages in branches with no observed frame.
    pub(crate) fn application_labels(&self) -> BTreeSet<u8> {
        let edges = self.shell_edges();
        self.contracts
            .values()
            .filter(|c| {
                file::application_message(
                    (u64::from(c.source), u64::from(c.target)),
                    c.label,
                    c.payload,
                    &edges,
                )
            })
            .map(|c| c.label)
            .collect()
    }

    /// Select observations by their projected type and direction, including malformed bytes.
    pub(crate) fn application_frames(&self) -> impl Iterator<Item = (&u64, &Frame<'a>)> {
        let edges = self.shell_edges();
        self.frames.iter().filter(move |(_, f)| {
            file::application_message((f.source, f.target), f.logical_label, f.payload, &edges)
        })
    }

    pub(crate) fn application_data(&self) -> impl Iterator<Item = (&u64, &Frame<'a>)> {
        self.application_frames()
            .filter(|(_, f)| f.payload.endpoint_role().is_none())
    }

    /// All captured application frames must occur exactly once. Exercise value
    /// correspondence on the receipt domain, selected independently of the matcher.
    pub(crate) fn receipt_mutants(&self) -> Result<Vec<Value>> {
        let verify = |rows: &[Value]| self.check_changed_rows(rows);
        let pipeline_labels = (self.fixture()["task"] == "16M")
            .then(|| crate::cicd_pipeline_audit::receipt_labels(self))
            .transpose()?;
        let pipeline_edges = (self.fixture()["task"] == "16H")
            .then(|| crate::cicd_pipeline_audit::receipt_edges(self))
            .transpose()?;
        // Changing one invalid choice to another can preserve its refusal.
        // Use the actual eligible offer/receipt to change the decision instead.
        let mut outcome_choices = if self.fixture()["task"] == "10M" {
            crate::cascading_build_audit::repair_choice_mutations(self)?
        } else if self.fixture()["task"] == "15M" {
            crate::wafer_audit::cross_calibration::choice_mutations(self)?
        } else {
            BTreeMap::new()
        };
        let mut frames = self.application_data().peekable();
        let first = *frames.peek().ok_or("no application frames to mutate")?.0;
        let mut verdicts = Vec::new();
        let mut changed = self.rows.to_vec();
        for (&id, frame) in frames {
            let mut reject = |kind: &str, rows: &[Value]| -> Result<()> {
                let error = verify(rows)
                    .err()
                    .ok_or_else(|| format!("accepted {kind} for frame {id}"))?;
                verdicts.push(
                    json!({"frame_id":id,"kind":kind,"rejected":true,"error":error.to_string()}),
                );
                Ok(())
            };

            // The verified journal records the row of this frame's sole transport acceptance.
            let original = changed.remove(frame.sent);
            reject("missing_frame", &changed)?;
            changed.insert(frame.sent, original);
            changed.push(changed[frame.sent].clone());
            reject("duplicate_frame", &changed)?;
            changed.pop();

            if pipeline_labels
                .as_ref()
                .is_some_and(|labels| !labels.contains(&frame.logical_label))
                || pipeline_edges
                    .as_ref()
                    .is_some_and(|edges| !edges.contains(&crate::cicd_pipeline_audit::edge(frame)))
            {
                continue;
            }
            let altered = if let Some(bytes) = outcome_choices.remove(&id) {
                bytes
            } else {
                match frame.value() {
                    Ok(Value::Object(mut fields)) => {
                        if fields
                            .insert("unadmitted_value".into(), json!(true))
                            .is_some()
                        {
                            return Err("baseline already contains the mutation marker".into());
                        }
                        serde_json::to_vec(&fields)?
                    }
                    Ok(Value::Array(mut values)) => {
                        values.push(json!({"unadmitted_value":true}));
                        serde_json::to_vec(&values)?
                    }
                    _ => {
                        let mut bytes = frame.bytes.clone();
                        if let Some(byte) = bytes.first_mut() {
                            *byte ^= 1;
                        } else {
                            bytes.push(1);
                        }
                        bytes
                    }
                }
            };
            let slot = &mut changed[frame.sent]["message"]["payload"];
            let original = std::mem::replace(slot, json!(altered));
            reject("coherent_payload_change", &changed)?;
            changed[frame.sent]["message"]["payload"] = original;
        }
        verdicts.extend(header_mutants(self.rows, first, verify)?);
        Ok(verdicts)
    }

    pub(crate) fn check_application_data(
        &self,
        accounted: impl Fn(u64, &Frame) -> bool,
    ) -> Result<()> {
        for (&id, frame) in self.application_data() {
            if !accounted(id, frame) {
                return Err(format!(
                    "unmatched application data at frame {id} ({} -> {}, label {})",
                    frame.source, frame.target, frame.logical_label
                )
                .into());
            }
        }
        Ok(())
    }

    /// Some projected data only informs peers. Check every frame on the effect
    /// edges examined, including alternative reply labels with no matched call.
    pub(crate) fn check_receipt_edges(
        &self,
        edges: &BTreeSet<(u64, u64, u64)>,
        used: &BTreeSet<u64>,
    ) -> Result<()> {
        for (&id, frame) in &self.frames {
            let edge = (frame.source, frame.target, u64::from(frame.logical_label));
            if edges.contains(&edge) && !used.contains(&id) {
                return Err(format!("unmatched effect receipt {id} on {edge:?}").into());
            }
        }
        Ok(())
    }

    pub(crate) fn role(&self, name: &str) -> Result<u64> {
        crate::projection::named_id(&self.projection["compiled"]["roles"], name).map(u64::from)
    }

    /// A mounted operation file or named service must deliver its required exit exactly once.
    pub(crate) fn exit(&self, from: u64, to: u64, label: u8) -> Result<u64> {
        let (&id, frame) = one(self.edge(from, to, label))?;
        frame.check_exit()?;
        Ok(id)
    }

    pub(crate) fn edge(
        &self,
        from: u64,
        to: u64,
        label: u8,
    ) -> impl Iterator<Item = (&u64, &Frame<'a>)> {
        self.frames
            .iter()
            .filter(move |(_, f)| f.direction(from, to) && f.logical_label == label)
    }

    /// Require exactly one unconsumed receive on the compiled edge in this
    /// interval. The caller supplies the physical actor and data for its effect.
    pub(crate) fn unique_receive(
        &self,
        (from, to, label): (&str, &str, &str),
        interval: std::ops::Range<usize>,
        used: &mut BTreeSet<u64>,
        matches: impl Fn(&Frame) -> bool,
    ) -> Result<(u64, &Frame<'a>)> {
        let compiled = &self.projection["compiled"];
        let edge = self.edge(
            self.role(from)?,
            self.role(to)?,
            crate::projection::named_id(&compiled["labels"], label)?,
        );
        let (&id, frame) = one(edge
            .filter(|(id, f)| !used.contains(*id) && interval.contains(&f.received) && matches(f)))
        .map_err(|error| format!("{label} {from}->{to} in {interval:?}: {error}"))?;
        used.insert(id);
        Ok((id, frame))
    }

    /// Take the first qualifying EPF receive commit in this journal interval.
    pub(crate) fn take_receive(
        &self,
        (from, to, labels): (u64, u64, &[u64]),
        resource: Option<u64>,
        interval: std::ops::Range<usize>,
        used: &mut BTreeSet<u64>,
    ) -> Result<(u64, &Frame<'a>)> {
        let (&id, frame) = self.frames.iter().filter(|(id, f)| {
            f.direction(from, to) && labels.contains(&u64::from(f.logical_label))
                && interval.contains(&f.received) && !used.contains(*id)
                && resource.is_none_or(|r| f.payload.endpoint_role().map(u64::from) == Some(r))
        }).min_by_key(|(_, f)| f.received)
          .ok_or_else(|| format!("missing unused receive {from}->{to} labels {labels:?} resource {resource:?} in {interval:?}"))?;
        used.insert(id);
        Ok((id, frame))
    }

    pub(crate) fn benchmark_metadata(&self) -> Result<Value> {
        let task = self.fixture()["task"].as_str().ok_or("task identity")?;
        let (description, _, _) = crate::audit::task_audit(task)?;
        Ok(serde_json::from_str(description)?)
    }

    /// For tasks whose benchmark describes the complete physical requirements,
    /// select each call's resources from its accepted arguments.
    pub(crate) fn benchmark_resource_use(&self, metadata: &Value) -> Result<Overlap> {
        let mut uses = Vec::new();
        for call in self.calls.values() {
            let resources = crate::oracle::resources_for_call(
                metadata,
                call.agent,
                (call.tool, call.arguments),
            )?;
            if !resources.is_empty() {
                uses.push((resources, call));
            }
        }
        resource_use(&uses, |resource| {
            match metadata["resource_capacity"].get(*resource) {
                None => Ok(1),
                Some(capacity) => capacity
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("invalid capacity for {resource}").into()),
            }
        })
    }

    /// The simulator measures physical work on its own clock, inside the host call.
    pub(crate) fn scored_overlap_pairs(
        &self,
        select: impl Fn(&Value, &Value) -> bool,
    ) -> Result<usize> {
        let mut prior = Vec::new();
        let mut pairs = 0;
        for event in self.scored_events {
            let start = event["timestamp"].as_f64().ok_or("scored effect start")?;
            let end = event["completed_at"].as_f64().ok_or("scored effect end")?;
            if start > end {
                return Err("scored effect ends before its start".into());
            }
            for &(other, other_start, other_end) in &prior {
                if start.max(other_start) < end.min(other_end) && select(other, event) {
                    pairs += 1;
                }
            }
            prior.push((event, start, end));
        }
        Ok(pairs)
    }

    pub(crate) fn issued_calls(&self) -> Vec<&Call<'a>> {
        let mut ordered = self.calls.values().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|call| call.emitted);
        ordered
    }

    /// Each pair is emitted once, including simultaneous starts. A timestamp
    /// shared only by the end of one effect and the start of another has no duration.
    pub(crate) fn overlapping_calls(&self) -> impl Iterator<Item = (&Call<'a>, &Call<'a>)> {
        use std::ops::Bound::{Excluded, Unbounded};
        self.calls.iter().flat_map(|(&id, a)| {
            self.calls
                .range((Excluded(id), Unbounded))
                .filter_map(move |(_, b)| a.overlaps(b).then_some((a, b)))
        })
    }

    pub(crate) fn overlapping_effect_pairs(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for (first, second) in self.overlapping_calls() {
            let mut tools = [first.tool, second.tool];
            tools.sort_unstable();
            *counts.entry(tools.join("+")).or_default() += 1;
        }
        counts
    }

    pub(crate) fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Journal positions of runtime decisions, for matching an actual result to its resolver.
    pub(crate) fn resolver_decisions(
        &self,
    ) -> Result<Vec<(usize, hibana::runtime::tap::TapEvent)>> {
        use hibana::runtime::tap::RESOLVER_AUDIT;
        let mut decisions = Vec::new();
        for (at, row) in self.rows.iter().enumerate() {
            let message = &row["message"];
            if row["direction"] == "runtime" && message["type"] == "protocol_capture" {
                for record in message["records"].as_array().ok_or("capture records")? {
                    if record[1] == RESOLVER_AUDIT {
                        decisions.push((at, crate::projection::tap_event(record)?));
                    }
                }
            }
        }
        Ok(decisions)
    }

    /// Match a resolver observation to its producer-specific checked occurrence.
    pub(crate) fn resolver_source(
        &self,
        at: usize,
        record: hibana::runtime::tap::TapEvent,
    ) -> Result<&Value> {
        let row = self.rows.get(at).ok_or("resolver observation position")?;
        let message = &row["message"];
        if row["direction"] != "runtime"
            || message["type"] != "protocol_capture"
            || record.id() != hibana::runtime::tap::RESOLVER_AUDIT
        {
            return Err("resolver observation is not a runtime capture".into());
        }
        let saved = one(message["records"]
            .as_array()
            .ok_or("resolver capture records")?
            .iter()
            .filter(|saved| saved[0] == record.ts()))?;
        if crate::projection::tap_event(saved)? != record {
            return Err("resolver observation differs from its capture".into());
        }
        let producer = message["producer"].as_u64().ok_or("resolver producer")?;
        let session = one(self.execution["sessions"]
            .as_array()
            .ok_or("resolver EPF sessions")?
            .iter()
            .filter(|session| session["session"] == record.arg0()))?;
        one(session["order"]
            .as_array()
            .ok_or("resolver EPF order")?
            .iter()
            .filter(|entry| entry["producer"] == producer && entry["ordinal"] == record.ts()))
    }

    pub(crate) fn fixture(&self) -> &'a Value {
        &self.rows[0]["message"]
    }
}

/// Bind the physical frames and the witness returned by one projection audit to this journal.
pub(crate) fn read<'a>(
    rows: &'a [Value],
    artifact: &'a Value,
    (dynamic, labels): (&'a Value, crate::projection::FrameContracts),
) -> Result<Journal<'a>> {
    let task = artifact["compiled"]["task"]
        .as_str()
        .ok_or("compiled task")?;
    let (description, tools, _) = crate::audit::task_audit(task)?;
    let row = rows.first().ok_or("empty evidence journal")?;
    let fixture = &row["message"];
    if row["direction"] != "simulator"
        || fixture["type"] != "fixtures"
        || fixture["task"] != artifact["compiled"]["task"]
    {
        return Err("expected the original simulator fixture for the compiled task".into());
    }
    check_session(&artifact["compiled"], dynamic)?;
    let metadata = serde_json::from_str(description)?;
    let actors = participants(fixture, &metadata)?;
    crate::audit::check_assignments(task, fixture, &metadata, &serde_json::from_str(tools)?)?;
    from_receipts(rows, (artifact, labels), actors, dynamic)
}

/// All task runs use one session. Three exports identify it by their fixed
/// application binding; the other exports carry the ID in the frozen artifact.
fn check_session(compiled: &Value, execution: &Value) -> Result<()> {
    let fixed = match compiled["task"].as_str() {
        Some("6E") => Some(6),
        Some("8E") => Some(28),
        Some("9E" | "9M" | "9H") => Some(crate::philosopher_identity::SESSION),
        _ => None,
    };
    let expected = match compiled.get("session") {
        Some(value) => {
            let id = u32::try_from(value.as_u64().ok_or("expected session ID")?)?;
            if fixed.is_some_and(|fixed| fixed != id) {
                return Err("exported session differs from the task binding".into());
            }
            id
        }
        None => fixed.ok_or("missing session in compiled task")?,
    };
    let sessions = execution["sessions"].as_array().ok_or("EPF sessions")?;
    if !matches!(sessions.as_slice(), [one] if one["session"] == expected) {
        return Err("captured sessions differ from the expected task session".into());
    }
    Ok(())
}

/// Correlate the execution checked by EPF with physical frames and simulator calls.
pub(crate) fn from_receipts<'a>(
    rows: &'a [Value],
    (projection, labels): (&'a Value, crate::projection::FrameContracts),
    actors: &'a [Value],
    dynamic: &'a Value,
) -> Result<Journal<'a>> {
    let mut acceptances = BTreeMap::new();
    for session in dynamic["sessions"].as_array().ok_or("EPF sessions")? {
        let sid = session["session"].as_u64().ok_or("EPF session ID")?;
        for receipt in session["acceptances"].as_array().ok_or("EPF acceptances")? {
            let id = receipt["frame_id"].as_u64().ok_or("accepted frame")?;
            if acceptances.insert(id, (sid, receipt)).is_some() {
                return Err("reused frame in checked execution".into());
            }
        }
    }
    let mut frames = BTreeMap::new();
    let mut effect_rows = BTreeMap::<u64, Vec<usize>>::new();
    let mut exits = BTreeSet::new();
    let mut verdict = None;
    let mut score = None;
    for (index, row) in rows.iter().enumerate() {
        let m = &row["message"];
        match (row["direction"].as_str(), m["type"].as_str()) {
            (Some("runtime"), Some("protocol_frame")) => {
                let id = m["frame_id"].as_u64().ok_or("frame ID")?;
                if m["action"] != "send" {
                    return Err("unknown frame action".into());
                }
                let (sid, receipt) = acceptances
                    .remove(&id)
                    .ok_or("missing or reused EPF acceptance")?;
                if m["session"] != sid || receipt["send_view"] != m["source"] {
                    return Err(format!("frame {id} differs from its checked send").into());
                }
                let commit = &receipt["receive_commit"];
                if commit.is_null() {
                    return Err(format!(
                        "frame {id} in session {sid} was accepted without a receive commit"
                    )
                    .into());
                }
                if commit["source_event"] != m["frame_label"] || commit["view"] != m["target"] {
                    return Err(format!("frame {id} differs from its checked receive").into());
                }
                let first_poll = usize::try_from(
                    receipt["first_poll_row"]
                        .as_u64()
                        .ok_or("missing send poll position")?,
                )?;
                let received = usize::try_from(
                    commit["journal_row"]
                        .as_u64()
                        .ok_or("missing receive commit position")?,
                )?;
                let bytes = m["payload"]
                    .as_array()
                    .ok_or("frame payload")?
                    .iter()
                    .map(|v| {
                        v.as_u64()
                            .and_then(|v| u8::try_from(v).ok())
                            .ok_or("frame byte")
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let contract = labels.by_frame.get(&id).ok_or("unmapped frame")?;
                frames.insert(
                    id,
                    Frame {
                        logical_label: contract.label,
                        source: u64::from(contract.source),
                        target: u64::from(contract.target),
                        payload: contract.payload,
                        bytes,
                        sent: index,
                        first_poll,
                        received,
                        receipt,
                    },
                );
            }
            (Some("runtime" | "domain_start"), Some("execute"))
            | (Some("domain_end"), _)
            | (Some("simulator"), Some("simulator_result")) => {
                let id = m["id"].as_u64().ok_or("effect ID")?;
                let positions = effect_rows.entry(id).or_default();
                if positions.len() == 4 {
                    return Err(format!("extra observation for effect {id}").into());
                }
                positions.push(index);
            }
            (Some("runtime"), Some("exit")) => {
                let agent = m["agent"].as_str().ok_or("exit agent")?;
                if !actors.iter().any(|a| a["agent"] == agent)
                    || m["status"] != 0
                    || !exits.insert(agent.to_owned())
                {
                    return Err("invalid guest exit".into());
                }
            }
            (Some("runtime"), Some("run_result")) => {
                if m["status"] != "complete" || verdict.replace(index).is_some() {
                    return Err("incomplete runtime verdict".into());
                }
            }
            (Some("simulator"), Some("score")) if score.replace((index, m)).is_some() => {
                return Err("duplicate original score".into());
            }
            _ => {}
        }
    }
    if !acceptances.is_empty() {
        return Err("checked acceptance without a physical frame".into());
    }
    if exits.len() != actors.len() || verdict.is_none() {
        return Err("incomplete observed execution".into());
    }
    let verdict = verdict.ok_or("missing runtime verdict")?;
    let mut calls = BTreeMap::new();
    for (id, positions) in effect_rows {
        let [emitted, start, end, result_at] = *positions.as_slice() else {
            return Err(format!("incomplete or duplicate observations for effect {id}").into());
        };
        let request = &rows[emitted]["message"];
        let completed = &rows[end]["message"];
        let result = rows[result_at]["message"]
            .get("result")
            .ok_or("missing simulator result")?;
        let agent = request["agent"].as_str().ok_or("effect participant")?;
        let arguments = request.get("arguments").ok_or("missing effect arguments")?;
        let tool = request["tool"].as_str().ok_or("tool name")?;
        let started = time(&rows[start])?;
        let ended = time(&rows[end])?;
        if rows[emitted]["direction"] != "runtime"
            || rows[start]["direction"] != "domain_start"
            || rows[end]["direction"] != "domain_end"
            || rows[result_at]["direction"] != "simulator"
            || result_at >= verdict
            || started > ended
            || !actors.iter().any(|a| a["agent"] == agent)
            || rows[start]["message"] != *request
            || completed["agent"] != request["agent"]
            || completed["tool"] != tool
            || completed.get("result") != Some(result)
            || result["tool_name"] != tool
        {
            return Err(format!(
                "effect {id} observations differ in identity, result or chronology"
            )
            .into());
        }
        calls.insert(
            id,
            Call {
                agent,
                arguments,
                tool,
                emitted,
                started: (start, started),
                ended: (end, ended),
                result: (result_at, result),
            },
        );
    }
    let (score_at, score) = score.ok_or("missing original score")?;
    if score_at <= verdict {
        return Err("original score precedes runtime completion".into());
    }
    let scored_events = score["events"].as_array().ok_or("missing scored events")?;
    let simulator_complete = score["complete"]
        .as_bool()
        .ok_or("missing simulator outcome")?;
    if !score["violations"].as_array().is_some_and(Vec::is_empty) {
        return Err(
            "original simulator score is missing its violation list or reports a violation".into(),
        );
    }
    if scored_events.len() != calls.len() {
        return Err("original simulator event count differs from actual effect count".into());
    }
    let journal = Journal {
        rows,
        projection,
        execution: dynamic,
        participants: actors,
        contracts: labels.by_event,
        frames,
        calls,
        scored_events,
        simulator_complete,
    };
    file::check_results(&journal.frames, &journal.shell_edges())?;
    Ok(journal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_equal_payload_cannot_replace_the_nearest_resource_request_or_reply() -> Result<()> {
        use crate::medical_audit::EffectReceipt::{Reply, Request};
        let compiled = json!({"compiled":{"roles":{"R":0,"S":1,"T":2},"labels":{"Read":7}}});
        let mut journal = Journal {
            rows: &[],
            projection: &compiled,
            execution: &Value::Null,
            participants: &[],
            contracts: BTreeMap::new(),
            calls: BTreeMap::new(),
            scored_events: &[],
            simulator_complete: false,
            frames: BTreeMap::new(),
        };
        for (at, source, data) in [(1, 0, 1), (3, 0, 2), (8, 2, 2), (10, 0, 1)] {
            journal.frames.insert(
                at as u64,
                Frame {
                    logical_label: 7,
                    source,
                    target: 1,
                    payload: crate::projection::ProjectedPayload::Wire(0),
                    bytes: data.to_string().into_bytes(),
                    sent: at,
                    first_poll: at,
                    received: at + 1,
                    receipt: &Value::Null,
                },
            );
        }
        let expected = json!(2);
        let other = json!(1);
        let mut call = Call {
            agent: "doctor",
            tool: "read",
            arguments: &expected,
            emitted: 5,
            started: (6, 0.0),
            ended: (7, 1.0),
            result: (12, &expected),
        };
        for (side, id) in [
            (Request("R", "S", "Read"), 3),
            (Reply(&["R", "T"], "S", "Read"), 8),
        ] {
            let mut used = BTreeSet::new();
            call.result.1 = &other;
            assert!(side.check(&journal, (&call, &other), &mut used).is_err());
            assert!(used.is_empty());
            call.result.1 = &expected;
            side.check(&journal, (&call, &expected), &mut used)?;
            assert!(used.contains(&id));
            assert!(side.check(&journal, (&call, &expected), &mut used).is_err());
        }
        Ok(())
    }

    #[test]
    fn only_positive_duration_counts_towards_exclusive_resource_use() -> Result<()> {
        let interval = |started, ended| Call {
            agent: "test",
            arguments: &Value::Null,
            tool: "test",
            emitted: 0,
            started,
            ended,
            result: (100, &Value::Null),
        };
        let first = interval((1, 1.0), (8, 4.0));
        let second = interval((2, 1.0), (7, 3.0));
        let following = interval((9, 4.0), (10, 5.0));
        let instant = interval((3, 2.0), (4, 2.0));
        let uses = [
            ([1, 2], &first),
            ([3, 4], &second),
            ([2, 5], &following),
            ([6, 7], &instant),
        ];
        let measured = exclusive_use(&uses)?;
        assert_eq!((measured.pairs, measured.peak), (1, 2));
        let mut conflict = uses;
        conflict[3].0 = [2, 6];
        assert!(exclusive_use(&conflict).is_err());
        let two_slots = |_: &u8| Ok(2);
        let shared = [([1], &first), ([1], &second), ([1], &following)];
        assert!(resource_use(&shared, two_slots).is_ok());
        // Three active journal intervals still exceed capacity when one clock
        // interval has zero duration. Two independent clocks are never pooled.
        assert!(
            resource_use(&[([1], &first), ([1], &second), ([1], &instant)], two_slots).is_err()
        );
        let later_rows = interval((11, 2.0), (12, 3.0));
        assert!(
            resource_use(
                &[([1], &first), ([1], &second), ([1], &later_rows)],
                two_slots
            )
            .is_err()
        );
        let second_by_row = interval((2, 5.0), (4, 6.0));
        assert!(
            resource_use(
                &[([1], &first), ([1], &second_by_row), ([1], &later_rows)],
                two_slots
            )
            .is_ok()
        );
        // A changed clock reading alone must not manufacture safe disjoint intervals.
        let altered = interval((11, 3.0), (12, 4.0));
        assert!(exclusive_use(&[([1], &first), ([1], &altered)]).is_err());
        Ok(())
    }

    #[test]
    fn complete_effect_evidence_requires_the_epf_receive_commit_not_a_transport_preview()
    -> Result<()> {
        use hibana::{
            g,
            runtime::{program::project, tap},
        };
        let global = g::send::<7, 8, g::Msg<1, ()>>();
        let programs = [
            tap::projected(&project::<7>(&global)).collect::<Vec<_>>(),
            tap::projected(&project::<8>(&global)).collect::<Vec<_>>(),
        ];
        let compiled: Vec<_> = programs
            .iter()
            .zip([7, 8])
            .map(|(program, role)| {
                let rows: Vec<_> = program
                    .iter()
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
                json!({"role":role,"rows":rows})
            })
            .collect();
        let lane = compiled[0]["rows"][2][3].as_u64().ok_or("source lane")? >> 8 & 255;
        let artifact = json!({"compiled":{"type":"compiled_projection","format_version":1,
            "task":"1E","programs":compiled}});
        let frame = json!({"type":"protocol_frame","action":"send","session":1,
            "frame_id":19,"frame_label":0,"lane":lane,"source":7,"target":8,"payload":[]});
        let mut rows = vec![
            json!({"direction":"runtime","message":artifact["compiled"]}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[0,tap::SEND_POLL,7u16<<8|7,1,0xffff0000u32]]}}),
            json!({"direction":"runtime","message":frame}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[1,tap::ENDPOINT_SEND,7u16<<8|1,1,7u64<<24|lane<<16]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_capture","producer":42,
                "records":[[2,tap::ENDPOINT_RECV,8u16<<8|2,1,8u64<<24|lane<<16]]}}),
            json!({"direction":"runtime","message":{"type":"protocol_checkpoint","producer":42,"session":1,"checkpoint":3}}),
            json!({"direction":"runtime","message":{"type":"exit","agent":"A","status":0}}),
            json!({"direction":"runtime","message":{"type":"exit","agent":"B","status":0}}),
            json!({"direction":"runtime","message":{"type":"run_result","status":"complete"}}),
            json!({"direction":"simulator","message":{"type":"score","complete":true,"events":[],"violations":[]}}),
        ];
        let labels = crate::projection::frame_contracts(&artifact, &rows)?;
        let actors = [json!({"agent":"A"}), json!({"agent":"B"})];
        let checked = crate::projection::check_dynamic(&artifact, &rows)?;
        let journal = from_receipts(&rows, (&artifact, labels.clone()), &actors, &checked)?;
        assert_eq!(journal.frames[&19].received, 4);
        assert_eq!(journal.frames[&19].first_poll, 1);
        // Another journal writer can use the same message shape; only the runtime
        // produces the decisions checked by EPF.
        let mut foreign = rows.clone();
        foreign.push(
            json!({"direction":"simulator","message":{"type":"protocol_capture",
            "producer":42,"records":[[3,tap::RESOLVER_AUDIT,7u16<<8,1,300]]}}),
        );
        let witness = crate::projection::check_dynamic(&artifact, &foreign)?;
        let foreign = from_receipts(&foreign, (&artifact, labels.clone()), &actors, &witness)?;
        assert!(foreign.resolver_decisions()?.is_empty());
        assert_eq!(foreign.row_count(), rows.len() + 1);
        check_session(&json!({"task":"1E","session":1}), journal.execution)?;
        assert!(check_session(&json!({"task":"1E","session":2}), journal.execution).is_err());
        let mut extra_session = checked.clone();
        extra_session["sessions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"session":2,"acceptances":[]}));
        let extra = from_receipts(&rows, (&artifact, labels.clone()), &actors, &extra_session)?;
        assert!(check_session(&json!({"task":"1E","session":1}), extra.execution).is_err());
        let mut duplicate = checked.clone();
        duplicate["sessions"][0]["acceptances"]
            .as_array_mut()
            .unwrap()
            .push(journal.frames[&19].receipt.clone());
        assert!(from_receipts(&rows, (&artifact, labels.clone()), &actors, &duplicate).is_err());
        for (field, value) in [("source_event", 1), ("view", 7)] {
            let mut altered = checked.clone();
            altered["sessions"][0]["acceptances"][0]["receive_commit"][field] = json!(value);
            assert!(
                from_receipts(&rows, (&artifact, labels.clone()), &actors, &altered).is_err(),
                "accepted {field}"
            );
        }
        for (field, value) in [("send_view", json!(8)), ("first_poll_row", Value::Null)] {
            let mut altered = checked.clone();
            altered["sessions"][0]["acceptances"][0][field] = value;
            assert!(
                from_receipts(&rows, (&artifact, labels.clone()), &actors, &altered).is_err(),
                "accepted {field}"
            );
        }
        let mut wrong_session = checked.clone();
        wrong_session["sessions"][0]["session"] = json!(123456);
        assert!(
            from_receipts(&rows, (&artifact, labels.clone()), &actors, &wrong_session).is_err()
        );
        let mut missing = checked.clone();
        missing["sessions"][0]["acceptances"] = json!([]);
        assert!(from_receipts(&rows, (&artifact, labels.clone()), &actors, &missing).is_err());
        let mut orphan = checked.clone();
        let mut extra = journal.frames[&19].receipt.clone();
        extra["frame_id"] = json!(20);
        orphan["sessions"][0]["acceptances"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        assert!(from_receipts(&rows, (&artifact, labels.clone()), &actors, &orphan).is_err());
        // The transport owner can flush its observations after the capture
        // owner has already recorded a successful receive commit.
        let mut late = rows.clone();
        let transport: Vec<_> = late
            .iter()
            .filter(|row| row["message"]["type"] == "protocol_frame")
            .cloned()
            .collect();
        late.retain(|row| row["message"]["type"] != "protocol_frame");
        late.splice(4..4, transport);
        let checked_late = crate::projection::check_dynamic(&artifact, &late)?;
        let journal_late =
            from_receipts(&late, (&artifact, labels.clone()), &actors, &checked_late)?;
        assert!(journal_late.frames[&19].sent > 3);
        assert_eq!(journal_late.frames[&19].received, 3);
        // EPF correctly permits a finite source prefix with an accepted send.
        // Complete application effect evidence must additionally have its receive.
        rows.remove(4);
        rows[4]["message"]["checkpoint"] = json!(2);
        let prefix = crate::projection::check_dynamic(&artifact, &rows)?;
        assert_eq!(prefix["status"], "passed");
        assert!(from_receipts(&rows, (&artifact, labels.clone()), &actors, &prefix).is_err());
        Ok(())
    }

    #[test]
    fn session_is_bound_even_when_the_capture_has_no_frames() {
        let run = json!({"sessions":[{"session":6,"acceptances":[]}]});
        assert!(check_session(&json!({"task":"6E"}), &run).is_ok());
        for invalid in [
            json!({"task":"8E"}),
            json!({"task":"11M"}),
            json!({"task":"6E","session":7}),
            json!({"task":"11M","session":null}),
        ] {
            assert!(check_session(&invalid, &run).is_err());
        }
    }

    #[test]
    fn participant_roster_accepts_any_order_and_rejects_incomplete_or_substituted_names() {
        let description = json!({"agents":["A","B"]});
        let fixture = json!({"fixtures":[{"agent":"B"},{"agent":"A"}]});
        assert_eq!(
            participants(&fixture, &description).unwrap()[0]["agent"],
            "B"
        );
        for invalid in [
            json!([{"agent":"A"}]),
            json!([{"agent":"A"},{"agent":"A"}]),
            json!([{"agent":"A"},{"agent":"C"}]),
            json!([{"agent":"A"},{}]),
            json!([{"agent":"A"},{"agent":"B"},{"agent":"C"}]),
        ] {
            assert!(participants(&json!({"fixtures":invalid}), &description).is_err());
        }
        assert!(participants(&fixture, &json!({"agents":["A","A"]})).is_err());
    }

    #[test]
    fn actual_effect_lifecycle_requires_its_request_and_matching_ordered_result() {
        let request = json!({"type":"execute","id":1,"agent":"A","tool":"write_section","arguments":{"section_name":"section_a"}});
        let result =
            json!({"tool_name":"write_section","success":true,"data":{"section":"section_a"}});
        let args = json!({"section":"section_a"});
        let scored = json!({"agent":"A","tool":"write_section","args":args,
            "success":true,"result":result["data"],"violations":[]});
        let rows = vec![
            json!({"direction":"runtime","message":request}),
            json!({"direction":"domain_start","elapsed_seconds":0.1,"message":request}),
            json!({"direction":"domain_end","elapsed_seconds":0.2,"message":{"id":1,"agent":"A","tool":"write_section","result":result}}),
            json!({"direction":"simulator","message":{"type":"simulator_result","id":1,"result":result}}),
            json!({"direction":"runtime","message":{"type":"exit","agent":"A","status":0}}),
            json!({"direction":"runtime","message":{"type":"run_result","status":"complete"}}),
            json!({"direction":"simulator","message":{"type":"score","complete":true,"events":[scored],"violations":[]}}),
        ];
        let actors = [json!({"agent":"A"})];
        let dynamic = json!({"sessions":[]});
        let journal =
            from_receipts(&rows, (&Value::Null, Default::default()), &actors, &dynamic).unwrap();
        let call = &journal.calls[&1];
        assert!(call.matches_score(&scored, &args));
        assert!(ScoreMatches::new(&journal).finish().is_err());
        let mut unpaired = ScoreMatches::new(&journal);
        assert!(unpaired.take(call.emitted, &request["arguments"]).is_err());
        assert!(unpaired.finish().is_err());
        assert!(!call.matches_score(&scored, &request["arguments"]));
        for field in ["agent", "tool", "args", "success", "result", "violations"] {
            let mut changed = scored.clone();
            changed[field] = Value::Null;
            assert!(
                !call.matches_score(&changed, &args),
                "ignored altered {field}"
            );
            changed.as_object_mut().unwrap().remove(field);
            assert!(
                !call.matches_score(&changed, &args),
                "ignored missing {field}"
            );
        }
        // Two identical operations can start together and finish in reverse order.
        let mut second = rows[..4].to_vec();
        for row in &mut second {
            row["message"]["id"] = json!(2);
        }
        let mut combined = [&rows[..2], &second[..], &rows[2..]].concat();
        assert!(
            from_receipts(
                &combined,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        combined.last_mut().unwrap()["message"]["events"] = json!([scored, scored]);
        let paired = from_receipts(
            &combined,
            (&Value::Null, Default::default()),
            &actors,
            &dynamic,
        )
        .unwrap();
        assert_eq!(
            paired.overlapping_effect_pairs()["write_section+write_section"],
            1
        );
        let mut matches = ScoreMatches::new(&paired);
        assert!(matches.take(usize::MAX, &args).is_err());
        assert!(
            matches
                .take_unique(paired.calls[&1].emitted, &args)
                .is_err()
        );
        assert_eq!(matches.take(paired.calls[&1].emitted, &args).unwrap(), 0);
        assert!(matches.take(paired.calls[&1].emitted, &args).is_err());
        assert!(matches.take_at(0, paired.calls[&2].emitted, &args).is_err());
        matches.take_at(1, paired.calls[&2].emitted, &args).unwrap();
        matches.finish().unwrap();
        assert!(paired.calls[&1].started.0 < paired.calls[&2].started.0);
        assert!(paired.calls[&2].result.0 < paired.calls[&1].ended.0);
        for (field, value) in [
            ("complete", Value::Null),
            ("events", json!([])),
            ("events", json!([scored, scored])),
            ("violations", Value::Null),
            ("violations", json!(["resource conflict"])),
        ] {
            let mut changed = rows.clone();
            changed.last_mut().unwrap()["message"][field] = value;
            assert!(
                from_receipts(
                    &changed,
                    (&Value::Null, Default::default()),
                    &actors,
                    &dynamic
                )
                .is_err()
            );
        }
        let mut unfinished = rows.clone();
        unfinished.last_mut().unwrap()["message"]["complete"] = json!(false);
        assert!(
            !from_receipts(
                &unfinished,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .unwrap()
            .simulator_complete
        );
        for index in 0..4 {
            let mut duplicate = rows.clone();
            duplicate.insert(index, rows[index].clone());
            assert!(
                from_receipts(
                    &duplicate,
                    (&Value::Null, Default::default()),
                    &actors,
                    &dynamic
                )
                .is_err()
            );
            let mut orphan = rows.clone();
            orphan[index]["message"]["id"] = json!(2);
            assert!(
                from_receipts(
                    &orphan,
                    (&Value::Null, Default::default()),
                    &actors,
                    &dynamic
                )
                .is_err()
            );
        }
        for removed in [0, 1, 2, 3, 4, 5, 6] {
            let mut changed = rows.clone();
            changed.remove(removed);
            assert!(
                from_receipts(
                    &changed,
                    (&Value::Null, Default::default()),
                    &actors,
                    &dynamic
                )
                .is_err()
            );
        }
        let mut changed = rows.clone();
        changed.swap(2, 3);
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        let mut changed = rows.clone();
        changed.swap(5, 6);
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        let mut changed = rows.clone();
        changed[1]["message"]["arguments"]["section_name"] = json!("section_b");
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        let mut changed = rows.clone();
        changed[3]["message"]["result"]["success"] = json!(false);
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        let mut changed = rows.clone();
        changed[2]["elapsed_seconds"] = json!(0.05);
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
        let mut changed = rows.clone();
        changed.insert(1, rows[0].clone());
        assert!(
            from_receipts(
                &changed,
                (&Value::Null, Default::default()),
                &actors,
                &dynamic
            )
            .is_err()
        );
    }

    #[test]
    fn header_mutations_change_the_runtime_acceptance_even_at_the_wire_limit() -> Result<()> {
        let frame = json!({"type":"protocol_frame","action":"send","frame_id":7,"lane":255,"frame_label":65535});
        let rows = [
            json!({"direction":"external","message":frame}),
            json!({"direction":"runtime","message":frame}),
        ];
        let rejected = header_mutants(&rows, 7, |changed| {
            assert_eq!(changed[0], rows[0]);
            let message = &changed[1]["message"];
            assert!(
                (message["lane"] == 0 && message["frame_label"] == 65535)
                    || (message["lane"] == 255 && message["frame_label"] == 0)
            );
            Err("changed wire field".into())
        })?;
        assert_eq!(rejected.len(), 2);
        assert!(header_mutants(&rows, 7, |_| Ok(Value::Null)).is_err());
        assert!(header_mutants(&rows, 8, |_| unreachable!()).is_err());
        assert!(
            header_mutants(&[rows[1].clone(), rows[1].clone()], 7, |_| unreachable!()).is_err()
        );
        Ok(())
    }

    #[test]
    fn close_records_cannot_reuse_a_request_or_substitute_another_syscall() {
        let request = Frame {
            logical_label: protocol::LABEL_WASI_FD_CLOSE,
            source: 0,
            target: 8,
            payload: crate::projection::ProjectedPayload::Wire(protocol::FdCloseReq::SCHEMA_ID),
            bytes: vec![6],
            sent: 0,
            received: 1,
            first_poll: 0,
            receipt: &Value::Null,
        };
        let reply = Frame {
            logical_label: protocol::LABEL_WASI_FD_CLOSE_RET,
            source: 8,
            target: 0,
            payload: crate::projection::ProjectedPayload::Wire(protocol::FdClosedRet::SCHEMA_ID),
            bytes: vec![6, 0, 0],
            sent: 2,
            received: 3,
            first_poll: 0,
            receipt: &Value::Null,
        };
        let mut frames = BTreeMap::from([(1, request), (2, reply)]);
        assert!(file::check_results(&frames, &BTreeSet::new()).is_ok());
        // A business payload may use the identical numeric label on either edge.
        // It must neither enter the close pairs nor stand in for a missing reply.
        let mut business = Frame {
            logical_label: protocol::LABEL_WASI_FD_CLOSE_RET,
            source: 8,
            target: 0,
            payload: crate::projection::ProjectedPayload::Wire(<u32 as WirePayload>::SCHEMA_ID),
            bytes: vec![1, 2, 3, 4],
            sent: 4,
            first_poll: 4,
            received: 5,
            receipt: &Value::Null,
        };
        std::mem::swap(&mut business, frames.get_mut(&2).unwrap());
        assert!(file::check_results(&frames, &BTreeSet::new()).is_err());
        frames.insert(4, business);
        assert!(file::check_results(&frames, &BTreeSet::new()).is_ok());
        let reply = frames.remove(&4).unwrap();
        frames.insert(2, reply);
        frames.get_mut(&2).unwrap().bytes = vec![6, 0, 2];
        assert!(file::check_results(&frames, &BTreeSet::new()).is_ok());
        for bytes in [vec![], vec![6], vec![6, 0], vec![6, 0, 0, 0]] {
            frames.get_mut(&2).unwrap().bytes = bytes;
            assert!(file::check_results(&frames, &BTreeSet::new()).is_err());
        }
        frames.get_mut(&2).unwrap().bytes = vec![6, 0, 0];
        frames.get_mut(&1).unwrap().logical_label = protocol::LABEL_WASI_FD_CLOSE_RET;
        assert!(file::check_results(&frames, &BTreeSet::new()).is_err());
        frames.get_mut(&1).unwrap().logical_label = protocol::LABEL_WASI_FD_CLOSE;
        frames.get_mut(&2).unwrap().bytes[0] = 4;
        assert!(file::check_results(&frames, &BTreeSet::new()).is_err());
        frames.get_mut(&2).unwrap().bytes[0] = 6;

        frames.insert(
            3,
            Frame {
                logical_label: protocol::LABEL_WASI_FD_CLOSE_RET,
                source: 8,
                target: 0,
                payload: crate::projection::ProjectedPayload::Wire(
                    protocol::FdClosedRet::SCHEMA_ID,
                ),
                bytes: vec![6, 0, 0],
                sent: 4,
                received: 5,
                first_poll: 0,
                receipt: &Value::Null,
            },
        );
        assert!(file::check_results(&frames, &BTreeSet::new()).is_err());
    }
}
