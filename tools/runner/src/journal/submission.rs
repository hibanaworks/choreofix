//! Match a submitted file value and its two physical resource receipts in the
//! codebase, writing and report trials. EPF supplies the committed occurrences.
use super::{Call, Frame, Journal, take_unmatched};
use crate::evidence::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Edge = (u64, u64, u64);

/// Index actual observations, keeping their identities when payloads repeat.
pub(crate) struct EffectFrames<'a> {
    edges: BTreeMap<Edge, Vec<(&'a u64, &'a Frame<'a>)>>,
    consumed: BTreeSet<u64>,
}

impl<'a> EffectFrames<'a> {
    pub(crate) fn new(journal: &'a Journal<'a>) -> Self {
        let mut edges = BTreeMap::<_, Vec<_>>::new();
        for (id, frame) in &journal.frames {
            let edge = (frame.source, frame.target, u64::from(frame.logical_label));
            edges.entry(edge).or_default().push((id, frame));
        }
        Self {
            edges,
            consumed: BTreeSet::new(),
        }
    }

    pub(crate) fn take(
        &mut self,
        edge: Edge,
        matches: impl Fn(&Frame) -> bool,
    ) -> Result<&'a Frame<'a>> {
        let frames = self.edges.get(&edge).into_iter().flatten().copied();
        take_unmatched(frames, &mut self.consumed, matches)
    }

    pub(crate) fn value(
        &mut self,
        edge: Edge,
        expected: &Value,
        within: impl Fn(&Frame) -> bool,
    ) -> Result<usize> {
        Ok(self
            .take(edge, |f| {
                within(f) && f.value().is_ok_and(|v| v == *expected)
            })?
            .received)
    }

    pub(crate) fn request(
        &mut self,
        edge: Edge,
        after: Option<usize>,
        call: &Call,
    ) -> Result<usize> {
        self.value(edge, call.arguments, |f| {
            after.is_none_or(|at| at < f.sent) && f.received < call.emitted
        })
    }

    pub(crate) fn reply(&mut self, edge: Edge, call: &Call) -> Result<usize> {
        self.value(edge, call.result.1, |f| {
            f.sent > call.result.0 && f.received > call.result.0
        })
    }

    /// The submission travels through a shared inbox. When both assigned services
    /// receive grants, identify their respective roles from the compiled request edge.
    pub(crate) fn submitted_request(
        &mut self,
        (file, actor, label): Edge,
        (inbox, publisher): (u64, u64),
        services: Option<[u64; 2]>,
        call: &Call,
    ) -> Result<()> {
        let submission = self.value((file, inbox, actor), call.arguments, |_| true)?;
        let (sender, dispatched) = if let Some([primary, secondary]) = services {
            let grant = self.value((publisher, primary, actor), call.arguments, |f| {
                submission < f.sent
            })?;
            let next = self.value((primary, inbox, file), call.arguments, |f| grant < f.sent)?;
            self.request((publisher, secondary, file), Some(next), call)?;
            (primary, grant)
        } else {
            (publisher, submission)
        };
        self.request((sender, actor, label), Some(dispatched), call)?;
        Ok(())
    }

    pub(crate) fn resource_effect(
        &mut self,
        resources: [u64; 2],
        actor: u64,
        call: &Call,
    ) -> Result<()> {
        for resource in resources {
            self.request((resource, actor, resource), None, call)?;
            self.reply((actor, resource, resource), call)?;
        }
        Ok(())
    }

    pub(crate) fn finish(self, journal: &Journal) -> Result<()> {
        journal.check_application_data(|id, _| self.consumed.contains(&id))
    }
}

/// The two assigned names must resolve to two distinct physical bindings.
pub(crate) fn bindings<'a>(
    compiled: &'a Value,
    assigned: &Value,
    declared: &Value,
) -> Result<([&'a Value; 2], [u64; 2])> {
    let [left, right] = assigned
        .as_array()
        .ok_or("assigned resource names")?
        .as_slice()
    else {
        return Err("expected two assigned resources".into());
    };
    let binding = |name: &Value| -> Result<&Value> {
        Ok(&compiled["resources"][name.as_str().ok_or("resource name")?])
    };
    let bindings = [binding(left)?, binding(right)?];
    let [left, right] = bindings.map(|b| b["role"].as_u64().ok_or("compiled resource role"));
    let roles = [left?, right?];
    if roles[0] == roles[1] || *declared != serde_json::json!(roles) {
        return Err("physical resource bindings differ from the assignment".into());
    }
    Ok((bindings, roles))
}

pub(crate) fn services<'a>(
    journal: &Journal,
    bindings: [&'a Value; 2],
    (actor, label): (u64, u64),
) -> Result<[(u64, &'a Value); 2]> {
    let service = |binding: &Value| binding["service"].as_u64().ok_or("resource service");
    let [a, b] = bindings;
    let (a_id, b_id) = (service(a)?, service(b)?);
    let sends_request = |id| {
        journal.contracts.values().any(|edge| {
            u64::from(edge.source) == id
                && u64::from(edge.target) == actor
                && u64::from(edge.label) == label
                && edge.payload.endpoint_role().is_none()
        })
    };
    match (sends_request(a_id), sends_request(b_id)) {
        (true, false) => Ok([(a_id, a), (b_id, b)]),
        (false, true) => Ok([(b_id, b), (a_id, a)]),
        _ => Err("expected one primary and one secondary resource service".into()),
    }
}

/// The shell may name either resource first. The file accepts precisely one field.
pub(crate) fn resource_names<'a>(arguments: &'a Value, field: &str) -> Result<[&'a str; 2]> {
    if arguments.as_object().is_none_or(|object| object.len() != 1) {
        return Err("expected only the assigned resource field".into());
    }
    let mut names = arguments[field]
        .as_str()
        .ok_or("resource names")?
        .split(',')
        .map(str::trim);
    let (Some(a), Some(b), None) = (names.next(), names.next(), names.next()) else {
        return Err("expected two resource names".into());
    };
    if a.is_empty() || b.is_empty() || a == b {
        return Err("expected two distinct named resources".into());
    }
    let mut pair = [a, b];
    pair.sort_unstable();
    Ok(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn submitted_resources_allow_either_order_and_only_the_assigned_field() -> Result<()> {
        let pair = |value: &Value| resource_names(value, "modules").map(|p| p.map(str::to_owned));
        assert_eq!(
            pair(&json!({"modules":"a,b"}))?,
            pair(&json!({"modules":"b, a"}))?
        );
        for args in [
            json!({"modules":"a,b","target":"c"}),
            json!({"other":"a,b"}),
            json!({"modules":"a,a"}),
            json!({"modules":"a,b,c"}),
            json!({"modules":", b"}),
        ] {
            assert!(pair(&args).is_err(), "{args}");
        }
        Ok(())
    }
}
