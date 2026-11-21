//! Pair every observed simulator call with one event of the common scorer.
use super::{Call, Journal};
use crate::evidence::Result;
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) struct ScoreMatches<'a> {
    // The original score index is also the artifact identity in some simulators.
    events: BTreeMap<usize, &'a Value>,
    calls: BTreeMap<usize, &'a Call<'a>>,
}

impl<'a> ScoreMatches<'a> {
    pub(super) fn new(journal: &'a Journal<'a>) -> Self {
        Self {
            events: journal.scored_events.iter().enumerate().collect(),
            calls: journal
                .calls
                .values()
                .map(|call| (call.emitted, call))
                .collect(),
        }
    }

    fn observed(&self, emitted: usize) -> Result<&'a Call<'a>> {
        self.calls
            .get(&emitted)
            .copied()
            .ok_or_else(|| format!("no unmatched simulator call at journal row {emitted}").into())
    }

    fn matching(&self, emitted: usize, args: &Value) -> Result<impl Iterator<Item = usize>> {
        let call = self.observed(emitted)?;
        Ok(self
            .events
            .iter()
            .filter_map(move |(&index, event)| call.matches_score(event, args).then_some(index)))
    }

    fn consume(&mut self, emitted: usize, index: usize) -> usize {
        self.calls.remove(&emitted);
        self.events.remove(&index);
        index
    }

    /// Identical calls may consume separate equal score entries.
    pub(crate) fn take(&mut self, emitted: usize, args: &Value) -> Result<usize> {
        let index = self
            .matching(emitted, args)?
            .next()
            .ok_or("missing matching score event")?;
        Ok(self.consume(emitted, index))
    }

    /// The task's receipt identifies a unique matching event.
    pub(crate) fn take_unique(&mut self, emitted: usize, args: &Value) -> Result<usize> {
        let index = {
            let mut matches = self.matching(emitted, args)?;
            let index = matches.next().ok_or("missing matching score event")?;
            if matches.next().is_some() {
                return Err("ambiguous score event".into());
            }
            index
        };
        Ok(self.consume(emitted, index))
    }

    pub(crate) fn take_at(&mut self, index: usize, emitted: usize, args: &Value) -> Result<()> {
        let call = self.observed(emitted)?;
        if !self
            .events
            .get(&index)
            .is_some_and(|event| call.matches_score(event, args))
        {
            return Err(format!("missing or mismatched score event at {index}").into());
        }
        self.consume(emitted, index);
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
