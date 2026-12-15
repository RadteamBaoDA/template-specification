//! Validation of the agent's local plan for a single worker-owned unit.
use crate::wire::Fault;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

const MAX_ITEMS: usize = 20;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Pending,
    Active,
    Done,
    Blocked,
    Skipped,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub dependencies: Vec<String>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_id: Option<String>,
}

/// Validate plan shape. Use [Plan::accept] to bind done items to checked results.
pub fn validate(items: &[Item]) -> Result<(), Fault> {
    if items.len() > MAX_ITEMS {
        return Err(Fault::Limit);
    }
    let mut by_id = HashMap::with_capacity(items.len());
    let mut active = 0;
    for (ordinal, item) in items.iter().enumerate() {
        if item.id.trim().is_empty()
            || item.title.trim().is_empty()
            || by_id.insert(item.id.as_str(), ordinal).is_some()
        {
            return Err(Fault::Invalid);
        }
        if item.state == State::Done && !item.result_id.as_deref().is_some_and(nonblank) {
            return Err(Fault::Invalid);
        }
        active += usize::from(item.state == State::Active);
    }
    if active > 1 {
        return Err(Fault::Invalid);
    }

    let mut remaining = vec![0; items.len()];
    let mut dependents = vec![Vec::new(); items.len()];
    for (ordinal, item) in items.iter().enumerate() {
        let mut seen = HashSet::new();
        for dep in &item.dependencies {
            let &parent = by_id.get(dep.as_str()).ok_or(Fault::Invalid)?;
            if parent == ordinal || !seen.insert(parent) {
                return Err(Fault::Invalid);
            }
            if matches!(item.state, State::Active | State::Done)
                && items[parent].state != State::Done
            {
                return Err(Fault::Invalid);
            }
            remaining[ordinal] += 1;
            dependents[parent].push(ordinal);
        }
    }

    let mut ready = BTreeSet::new();
    ready.extend((0..items.len()).filter(|&index| remaining[index] == 0));
    let mut visited = 0;
    while let Some(index) = ready.pop_first() {
        visited += 1;
        for &dependent in &dependents[index] {
            remaining[dependent] -= 1;
            if remaining[dependent] == 0 {
                ready.insert(dependent);
            }
        }
    }
    if visited != items.len() {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn nonblank(value: &str) -> bool {
    !value.trim().is_empty()
}

#[derive(Debug)]
pub struct Plan {
    unit_id: String,
    revision: u64,
    items: Vec<Item>,
}

impl Plan {
    pub fn new(unit_id: String) -> Result<Self, Fault> {
        if !nonblank(&unit_id) {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            unit_id,
            revision: 0,
            items: Vec::new(),
        })
    }

    /// Compare and swap within this unit using checked result IDs supplied by the host.
    pub fn accept(
        &mut self,
        unit_id: &str,
        previous_revision: u64,
        revision: u64,
        items: Vec<Item>,
        checked_result_ids: &[String],
    ) -> Result<(), Fault> {
        if self.unit_id != unit_id
            || self.revision != previous_revision
            || revision <= self.revision
        {
            return Err(Fault::Stale);
        }
        validate(&items)?;

        let mut completed: HashMap<_, _> = self
            .items
            .iter()
            .filter(|item| item.state == State::Done)
            .map(|item| (&item.id, item))
            .collect();
        for item in items.iter().filter(|item| item.state == State::Done) {
            if let Some(previous) = completed.remove(&item.id) {
                if item != previous {
                    return Err(Fault::Denied);
                }
            } else if !item
                .result_id
                .as_ref()
                .is_some_and(|result| checked_result_ids.contains(result))
            {
                return Err(Fault::Denied);
            }
        }
        if !completed.is_empty() {
            return Err(Fault::Denied);
        }

        self.items = items;
        self.revision = revision;
        Ok(())
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}
