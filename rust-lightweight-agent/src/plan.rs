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
    validate_named(items).map_err(|(fault, _)| fault)
}

/// Same rules as [validate], plus a message that names the item and the rule broken.
pub fn validate_named(items: &[Item]) -> Result<(), (Fault, String)> {
    let invalid = |message: String| (Fault::Invalid, message);
    if items.len() > MAX_ITEMS {
        return Err((
            Fault::Limit,
            format!("more than {MAX_ITEMS} items ({})", items.len()),
        ));
    }
    let mut by_id = HashMap::with_capacity(items.len());
    let mut active = Vec::new();
    for (ordinal, item) in items.iter().enumerate() {
        if item.id.trim().is_empty() {
            return Err(invalid(format!(
                "item #{}: id must not be blank",
                ordinal + 1
            )));
        }
        if item.title.trim().is_empty() {
            return Err(invalid(format!(
                "item {:?}: title must not be blank",
                item.id
            )));
        }
        if by_id.insert(item.id.as_str(), ordinal).is_some() {
            return Err(invalid(format!("item {:?}: duplicate id", item.id)));
        }
        if item.state == State::Done && !item.result_id.as_deref().is_some_and(nonblank) {
            return Err(invalid(format!(
                "item {:?}: done item has no checked result id",
                item.id
            )));
        }
        if item.state == State::Active {
            active.push(item.id.as_str());
        }
    }
    if active.len() > 1 {
        return Err(invalid(format!(
            "more than one active item: {}",
            quoted_list(&active)
        )));
    }

    let mut remaining = vec![0; items.len()];
    let mut dependents = vec![Vec::new(); items.len()];
    for (ordinal, item) in items.iter().enumerate() {
        let mut seen = HashSet::new();
        for dep in &item.dependencies {
            let &parent = by_id.get(dep.as_str()).ok_or_else(|| {
                invalid(format!("item {:?}: depends on unknown id {dep:?}", item.id))
            })?;
            if parent == ordinal {
                return Err(invalid(format!("item {:?}: depends on itself", item.id)));
            }
            if !seen.insert(parent) {
                return Err(invalid(format!(
                    "item {:?}: lists dependency {dep:?} more than once",
                    item.id
                )));
            }
            if matches!(item.state, State::Active | State::Done) && !satisfied(items[parent].state)
            {
                let verb = if item.state == State::Active {
                    "active"
                } else {
                    "done"
                };
                return Err(invalid(format!(
                    "item {:?}: {verb} but dependency {dep:?} is not done",
                    item.id
                )));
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
        // Items that only wait on a cycle are not part of it: drop unresolved items that no
        // unresolved item depends on, until none changes. At most 20 items, so a plain loop.
        let mut stuck: Vec<bool> = remaining.iter().map(|&r| r > 0).collect();
        while let Some(leaf) =
            (0..items.len()).find(|&i| stuck[i] && !dependents[i].iter().any(|&d| stuck[d]))
        {
            stuck[leaf] = false;
        }
        let unresolved: Vec<&str> = (0..items.len())
            .filter(|&index| stuck[index])
            .map(|index| items[index].id.as_str())
            .collect();
        return Err(invalid(format!(
            "dependency cycle among: {}",
            quoted_list(&unresolved)
        )));
    }
    Ok(())
}

/// A dependency is satisfied once it is done or skipped.
fn satisfied(state: State) -> bool {
    matches!(state, State::Done | State::Skipped)
}

fn quoted_list(ids: &[&str]) -> String {
    ids.iter()
        .map(|id| format!("{id:?}"))
        .collect::<Vec<_>>()
        .join(", ")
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
