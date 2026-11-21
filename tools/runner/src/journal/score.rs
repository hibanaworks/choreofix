//! Pair every observed simulator call with one event of the common scorer.
use super::{Call, Journal};
use crate::evidence::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct ScoreMatches<'a> {
    // The original score index is also the artifact identity in some simulators.
    events: BTreeMap<usize, &'a Value>,
    calls: BTreeSet<usize>,
}

impl<'a> ScoreMatches<'a> {
    pub(super) fn new(journal: &Journal<'a>) -> Self {
        Self {
            events: journal.scored_events.iter().enumerate().collect(),
            calls: journal.calls.values().map(|call| call.emitted).collect(),
        }
    }

    fn matching(&self, call: &Call, args: &Value) -> impl Iterator<Item = usize> {
        self.events
            .iter()
            .filter_map(move |(&index, event)| call.matches_score(event, args).then_some(index))
    }

    fn consume(&mut self, call: &Call, index: usize) -> Result<usize> {
        if !self.calls.remove(&call.emitted) {
            return Err(format!("score already matched for effect {}", call.request["id"]).into());
        }
        self.events.remove(&index);
        Ok(index)
    }

    /// Identical calls may consume separate equal score entries.
    pub(crate) fn take(&mut self, call: &Call, args: &Value) -> Result<usize> {
        let index = self
            .matching(call, args)
            .next()
            .ok_or("missing matching score event")?;
        self.consume(call, index)
    }

    /// The task's receipt identifies a unique matching event.
    pub(crate) fn take_unique(&mut self, call: &Call, args: &Value) -> Result<usize> {
        let index = {
            let mut matches = self.matching(call, args);
            let index = matches.next().ok_or("missing matching score event")?;
            if matches.next().is_some() {
                return Err("ambiguous score event".into());
            }
            index
        };
        self.consume(call, index)
    }

    pub(crate) fn take_at(&mut self, index: usize, call: &Call, args: &Value) -> Result<()> {
        if !self
            .events
            .get(&index)
            .is_some_and(|event| call.matches_score(event, args))
        {
            return Err(format!("missing or mismatched score event at {index}").into());
        }
        self.consume(call, index)?;
        Ok(())
    }

    pub(super) fn finish(self) -> Result<()> {
        if !self.calls.is_empty() || !self.events.is_empty() {
            return Err(format!(
                "unmatched simulator observations: {} calls, {} score events",
                self.calls.len(),
                self.events.len()
            )
            .into());
        }
        Ok(())
    }
}
