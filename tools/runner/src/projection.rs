//! Offline frame-header checks against observations from the selected executable.
use crate::evidence::{Result, digest};
use hibana::runtime::tap::{self, TapEvent};
use hibana_epf::Protocol;
use serde_json::{Value, json};
use sha2::Digest;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File},
    io::Write,
    path::Path,
    process::Command,
};

mod dynamic;
pub(crate) use dynamic::record as tap_event;

/// Logical roles and message labels in the compiled projection are both one byte.
pub(crate) fn named_id(names: &Value, name: &str) -> Result<u8> {
    names[name]
        .as_u64()
        .and_then(|id| u8::try_from(id).ok())
        .ok_or_else(|| format!("missing or invalid projected ID for {name}").into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectedPayload {
    Wire(u32),
    Endpoint(u8),
}

impl ProjectedPayload {
    pub(crate) fn endpoint_role(self) -> Option<u8> {
        match self {
            Self::Wire(_) => None,
            Self::Endpoint(role) => Some(role),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WireContract {
    lane: u8,
    pub(crate) source: u8,
    pub(crate) target: u8,
    pub(crate) label: u8,
    pub(crate) payload: ProjectedPayload,
}

/// All exported views must describe the same source. EPF checks each actor's
/// initial binding and its complete sequence of local rows against that source.
struct Projection {
    snapshot: Vec<TapEvent>,
    headers: BTreeMap<u16, WireContract>,
}

fn source_body(snapshot: &[TapEvent]) -> impl Iterator<Item = [u32; 5]> {
    let end = snapshot.len() - snapshot[1].ts() as usize;
    snapshot[..end].iter().map(|r| {
        let key = match r.id() {
            tap::PROJECTED_PROGRAM
            | tap::PROJECTED_ROLE
            | tap::PROJECTED_BINDING
            | tap::PROJECTED_INITIAL_ACTOR => 0,
            _ => r.causal_key(),
        };
        let ordinal = if r.id() == tap::PROJECTED_ROLE {
            0
        } else {
            r.ts()
        };
        [
            ordinal,
            u32::from(r.id()),
            u32::from(key),
            r.arg0(),
            r.arg1(),
        ]
    })
}

impl Projection {
    fn new(compiled: &Value) -> Result<Self> {
        if compiled["type"] != "compiled_projection"
            || compiled["format_version"] != 1
            || !choreofix_inputs::task_ids()
                .iter()
                .any(|task| compiled["task"] == *task)
        {
            return Err("unknown compiled projection format or task".into());
        }
        let mut snapshot: Option<Vec<TapEvent>> = None;
        let mut roles = BTreeSet::new();
        let mut owners = BTreeSet::new();
        let mut represented = BTreeSet::new();
        let mut directions = BTreeMap::<u16, u8>::new();
        let mut workspace = Vec::new();
        for program in compiled["programs"].as_array().ok_or("compiled programs")? {
            let rows = program["rows"]
                .as_array()
                .ok_or("compiled rows")?
                .iter()
                .map(tap_event)
                .collect::<Result<Vec<_>>>()?;
            workspace.resize(
                Protocol::workspace_len(&rows).map_err(|e| format!("EPF header: {e:?}"))?,
                0,
            );
            Protocol::new(&rows, &mut workspace)
                .map_err(|e| format!("EPF compiled protocol: {e:?}"))?;
            let [actor, role] = rows[0].causal_key().to_be_bytes();
            if program["role"] != role || !roles.insert(role) {
                return Err("incorrect or duplicate compiled role".into());
            }
            if rows[1].ts() != 0 {
                represented.insert(role);
                owners.insert(actor);
            }
            for local in &rows[rows.len() - rows[1].ts() as usize..] {
                let mask = match local.id() {
                    tap::PROJECTED_SEND => 1,
                    tap::PROJECTED_RECV => 2,
                    tap::PROJECTED_LOCAL => 4,
                    _ => return Err("unexpected operation in compiled local rows".into()),
                };
                *directions.entry((local.arg0() >> 16) as u16).or_default() |= mask;
            }
            if let Some(first) = &snapshot {
                if !source_body(first).eq(source_body(&rows)) {
                    return Err("compiled programs disagree about their global source".into());
                }
            } else {
                snapshot = Some(rows);
            }
        }
        let snapshot = snapshot.ok_or("missing compiled protocol")?;
        let mut headers = BTreeMap::new();
        let mut required = BTreeSet::new();
        let mut resources = BTreeSet::new();
        for row in snapshot.iter().filter(|r| r.id() == tap::PROJECTED_SOURCE) {
            let [source, target, lane, label] = row.arg0().to_be_bytes();
            required.extend([source, target]);
            let payload = match row.causal_key() >> 8 {
                0 => ProjectedPayload::Wire(row.arg1()),
                1 => ProjectedPayload::Endpoint(u8::try_from(row.arg1())?),
                _ => return Err("unknown projected payload kind".into()),
            };
            if let ProjectedPayload::Endpoint(resource) = payload {
                required.insert(resource);
                resources.insert(resource);
            }
            let event = row.ts() as u16;
            let required_directions = if source == target { 4 } else { 3 };
            if directions.get(&event) != Some(&required_directions) {
                return Err("source operation missing from the complete role inventory".into());
            }
            if source != target {
                headers.insert(
                    event,
                    WireContract {
                        lane,
                        source,
                        target,
                        label,
                        payload,
                    },
                );
            }
        }
        if required.is_empty()
            || roles != required
            || !owners.is_subset(&represented)
            || !owners.is_disjoint(&resources)
            || !resources.is_subset(&represented)
        {
            return Err("incomplete compiled program inventory".into());
        }
        if let Some(names) = compiled["roles"].as_object() {
            let named = names
                .keys()
                .map(|name| named_id(&compiled["roles"], name))
                .collect::<Result<BTreeSet<_>>>()?;
            if named != roles {
                return Err("compiled role names disagree with the source".into());
            }
        }
        Ok(Self { snapshot, headers })
    }
}

pub(crate) fn contracts(compiled: &Value) -> Result<BTreeMap<u16, WireContract>> {
    Ok(Projection::new(compiled)?.headers)
}

/// Freeze static metadata before starting the selected runtime's guest.
pub fn archive(runtime: &Path, output: &Path, task: &str) -> Result<Value> {
    let before = digest(runtime)?;
    let result = Command::new(runtime)
        .args(["--projection", task])
        .output()?;
    if !result.status.success() || !result.stderr.is_empty() || before != digest(runtime)? {
        return Err("compiled projection export failed or executable changed".into());
    }
    let compiled: Value = serde_json::from_slice(&result.stdout)?;
    contracts(&compiled)?;
    if compiled["task"] != task {
        return Err("compiled projection belongs to a different task".into());
    }
    let artifact = json!({"format_version":1,"runtime_binary_sha256":before,"compiled":compiled});
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(output.join("projection.json"))?;
    let mut output = std::io::BufWriter::new(file);
    serde_json::to_writer(&mut output, &artifact)?;
    writeln!(output)?;
    output.flush()?;
    Ok(artifact)
}

pub fn load(events: &Path) -> Result<(Value, String)> {
    let directory = events.parent().ok_or("event directory")?;
    let path = directory.join("projection.json");
    let bytes = fs::read(&path)?;
    let projection_hash = format!("{:x}", sha2::Sha256::digest(&bytes));
    let artifact: Value = serde_json::from_slice(&bytes)?;
    if artifact["format_version"] != 1
        || artifact["runtime_binary_sha256"]
            .as_str()
            .is_none_or(|hash| {
                hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    {
        return Err("invalid compiled projection receipt".into());
    }
    // Mechanism cases and model runs have different existing receipts. Both
    // bind the frozen projection to the executable selected before execution.
    let case = directory.join("case.json");
    let versions = directory.join("versions.json");
    let (receipt, binary) = match (case.exists(), versions.exists()) {
        (true, false) => {
            let receipt: Value = serde_json::from_slice(&fs::read(case)?)?;
            let binary = receipt["runtime_binary_sha256"].clone();
            (receipt, binary)
        }
        (has_case, true) => {
            let receipt: Value = serde_json::from_slice(&fs::read(versions)?)?;
            if has_case {
                let case: Value = serde_json::from_slice(&fs::read(case)?)?;
                if case["versions"] != receipt {
                    return Err("mechanism case disagrees with its frozen run receipt".into());
                }
            }
            let binary = receipt["binaries"]["runtime"].clone();
            (receipt, binary)
        }
        _ => return Err("missing mechanism-case or model-run receipt".into()),
    };
    if binary != artifact["runtime_binary_sha256"]
        || receipt["compiled_projection_sha256"] != projection_hash
    {
        return Err("compiled projection differs from the selected executable receipt".into());
    }
    Ok((artifact, projection_hash))
}

/// Associate each transport acceptance with its compiled wire contract.
/// This checks static membership, not dynamic branch or iteration eligibility.
#[cfg(test)]
pub(crate) fn frames(artifact: &Value, rows: &[Value]) -> Result<BTreeMap<u64, WireContract>> {
    Ok(frame_contracts(artifact, rows)?.by_frame)
}

/// The immutable wire contracts of the source and the physical frames matched to them.
#[cfg_attr(test, derive(Clone, Default))]
pub(crate) struct FrameContracts {
    pub(crate) by_event: BTreeMap<u16, WireContract>,
    pub(crate) by_frame: BTreeMap<u64, WireContract>,
}

#[cfg(test)]
pub(crate) fn frame_contracts(artifact: &Value, rows: &[Value]) -> Result<FrameContracts> {
    let projection = Projection::new(&artifact["compiled"])?;
    bind(artifact, rows, &projection.headers)
}

/// Reuse the frozen source while checking many altered journals.
pub(crate) fn bind(
    artifact: &Value,
    rows: &[Value],
    headers: &BTreeMap<u16, WireContract>,
) -> Result<FrameContracts> {
    Ok(FrameContracts {
        by_event: headers.clone(),
        by_frame: transport(artifact, rows, headers)?.headers,
    })
}

struct Transport {
    headers: BTreeMap<u64, WireContract>,
    deliveries: BTreeMap<(u32, u16), VecDeque<u64>>,
}

fn transport(
    artifact: &Value,
    rows: &[Value],
    headers: &BTreeMap<u16, WireContract>,
) -> Result<Transport> {
    let mut deliveries = BTreeMap::<_, VecDeque<_>>::new();
    let mut observed_frames = BTreeMap::new();
    let mut observed = false;
    for row in rows {
        if row["direction"] != "runtime" {
            continue;
        }
        let message = &row["message"];
        match message["type"].as_str() {
            Some("compiled_projection") => {
                if observed || !observed_frames.is_empty() || message != &artifact["compiled"] {
                    return Err("runtime projection differs from the frozen artifact".into());
                }
                observed = true;
            }
            Some("execute") if !observed => {
                return Err("effect before compiled projection observation".into());
            }
            Some("protocol_frame") => {
                if message["action"] != "send" {
                    return Err("transport journal requires an actual acceptance".into());
                }
                if !observed {
                    return Err("frame before compiled projection observation".into());
                }
                let wire = message["frame_label"]
                    .as_u64()
                    .and_then(|value| u16::try_from(value).ok())
                    .ok_or("wire frame label")?;
                let header = headers
                    .get(&wire)
                    .ok_or("frame label absent from compiled projection")?;
                for (field, expected) in [
                    ("lane", header.lane),
                    ("source", header.source),
                    ("target", header.target),
                ] {
                    if message[field] != expected {
                        return Err(
                            format!("frame {field} differs from compiled projection").into()
                        );
                    }
                }
                match header.payload {
                    ProjectedPayload::Wire(
                        <() as hibana::runtime::wire::WirePayload>::SCHEMA_ID,
                    ) if !message["payload"].as_array().is_some_and(Vec::is_empty) => {
                        return Err(format!("wire {wire} unit payload must be empty").into());
                    }
                    ProjectedPayload::Endpoint(role) => {
                        let [high, low] = wire.to_be_bytes();
                        if message["payload"] != json!([role, high, low]) {
                            return Err(
                                "delegation payload differs from compiled resource and occurrence"
                                    .into(),
                            );
                        }
                    }
                    _ => {}
                }
                let id = message["frame_id"].as_u64().ok_or("frame ID")?;
                let session = message["session"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or("frame session")?;
                deliveries.entry((session, wire)).or_default().push_back(id);
                if observed_frames.insert(id, *header).is_some() {
                    return Err("duplicate transport acceptance for one frame ID".into());
                }
            }
            _ => {}
        }
    }
    if !observed {
        return Err("missing runtime projection observation".into());
    }
    Ok(Transport {
        headers: observed_frames,
        deliveries,
    })
}

/// Check the physical frames and the EPF witness from the same decoded snapshot.
pub(crate) fn audit(artifact: &Value, rows: &[Value]) -> Result<(Value, FrameContracts)> {
    let projection = Projection::new(&artifact["compiled"])?;
    let observed = transport(artifact, rows, &projection.headers)?;
    let execution = dynamic::interpret(&projection.snapshot, rows, observed.deliveries)?;
    Ok((
        execution,
        FrameContracts {
            by_event: projection.headers,
            by_frame: observed.headers,
        },
    ))
}

#[cfg(test)]
pub(crate) fn check_dynamic(artifact: &Value, rows: &[Value]) -> Result<Value> {
    Ok(audit(artifact, rows)?.0)
}

#[cfg(test)]
mod tests;
