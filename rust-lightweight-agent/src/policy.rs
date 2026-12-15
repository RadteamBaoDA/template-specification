use std::collections::HashSet;

use time::OffsetDateTime;

use crate::wire::{Action, ActionKind, Binding, Fault, Task};

#[derive(Debug)]
pub struct Grant {
    binding: Binding,
    task: Task,
    deadline: OffsetDateTime,
    allowed: HashSet<ActionKind>,
    evidence: HashSet<String>,
}

impl Grant {
    pub fn new(
        binding: Binding,
        task: Task,
        deadline: OffsetDateTime,
        allowed: impl IntoIterator<Item = ActionKind>,
    ) -> Result<Self, Fault> {
        binding.validate()?;
        Ok(Self {
            binding,
            task,
            deadline,
            allowed: allowed.into_iter().collect(),
            evidence: HashSet::new(),
        })
    }

    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn task(&self) -> Task {
        self.task
    }

    /// Records an evidence handle received in a checked result for this grant.
    pub fn issue_evidence(&mut self, id: String) -> Result<(), Fault> {
        if id.is_empty() {
            return Err(Fault::Invalid);
        }
        self.evidence.insert(id);
        Ok(())
    }

    /// The caller holds the active grant and passes the dispatch binding.
    pub fn authorize(
        &self,
        binding: &Binding,
        action: &Action,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        if binding != &self.binding || now >= self.deadline {
            return Err(Fault::Stale);
        }
        permit(self.task, action)?;
        if !self.allowed.contains(&action.kind()) {
            return Err(Fault::Denied);
        }
        if let Action::ReadRange(id) | Action::GraphNeighbors(id) = action
            && !self.evidence.contains(id)
        {
            return Err(Fault::Denied);
        }
        Ok(())
    }
}

/// Checks the task's static allowlist and the basic shape of its arguments.
/// Dispatch also requires the active grant's authorization.
pub fn permit(task: Task, action: &Action) -> Result<(), Fault> {
    match action {
        Action::SearchKb(_) if task != Task::Document => return Err(Fault::Denied),
        Action::ProposeEdit(_) if task != Task::Patch => return Err(Fault::Denied),
        _ => {}
    }

    let valid = match action {
        Action::SearchCode(query) | Action::SearchKb(query) => !query.trim().is_empty(),
        Action::ReadRange(id) | Action::GraphNeighbors(id) => !id.is_empty(),
        Action::UpdatePlan(args) | Action::ProposeEdit(args) => args.is_object(),
        Action::Submit => true,
    };
    if !valid {
        return Err(Fault::Invalid);
    }
    Ok(())
}
