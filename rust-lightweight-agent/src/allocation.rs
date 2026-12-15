//! The bridge owns the unit future. It must drop it before acknowledging reset.
use crate::wire::{Binding, Fault};
use std::collections::HashMap;
use tokio::time::{Duration, Instant};
#[derive(Default)]
pub struct Allocation {
    scope: Option<(String, String, u64, String)>,
    binding: Option<Binding>,
    completed: HashMap<String, u64>,
    expires: Option<Instant>,
    reset_receipt: Option<(String, String, u64)>,
}
impl Allocation {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn binding(&self) -> Option<&Binding> {
        self.binding.as_ref()
    }
    pub fn expires(&self) -> Option<Instant> {
        self.expires
    }
    fn check(&self) -> Result<(), Fault> {
        if self.expires.is_some_and(|d| Instant::now() >= d) {
            Err(Fault::Stale)
        } else {
            Ok(())
        }
    }
    pub fn bind(&mut self, b: Binding, key: &str) -> Result<(), Fault> {
        self.check()?;
        b.validate()?;
        let scope = (
            b.run_id.clone(),
            b.allocation_id.clone(),
            b.generation,
            key.to_owned(),
        );
        if self.binding.is_some()
            || key.trim().is_empty()
            || self.scope.as_ref().is_some_and(|s| s != &scope)
            || self.completed.get(&b.job_id).is_some_and(|e| *e >= b.epoch)
        {
            return Err(Fault::Stale);
        }
        self.scope = Some(scope);
        self.binding = Some(b);
        self.expires = None;
        Ok(())
    }
    pub fn settle(&mut self, b: &Binding) -> Result<(), Fault> {
        if self.binding() != Some(b) || self.expires.is_some() {
            return Err(Fault::Stale);
        }
        self.expires = Some(Instant::now() + Duration::from_secs(5));
        Ok(())
    }
    pub fn reset(&mut self, b: &Binding) -> Result<(), Fault> {
        self.check()?;
        if self.binding() != Some(b) || self.expires.is_none() {
            return Err(Fault::Stale);
        }
        self.completed.insert(b.job_id.clone(), b.epoch);
        self.binding = None;
        self.expires = Some(Instant::now() + Duration::from_secs(30));
        Ok(())
    }
    pub fn dispatch_reset(&mut self, id: &str, job: &str, epoch: u64) -> Result<(), Fault> {
        self.check()?;
        if id.is_empty() {
            return Err(Fault::Invalid);
        }
        let receipt = (id.into(), job.into(), epoch);
        if let Some(last) = &self.reset_receipt {
            if last == &receipt {
                return Ok(());
            }
            if last.0 == id {
                return Err(Fault::Stale);
            }
        }
        let b = self.binding.clone().ok_or(Fault::Stale)?;
        if b.job_id != job || b.epoch != epoch {
            return Err(Fault::Stale);
        }
        self.reset(&b)?;
        self.reset_receipt = Some(receipt);
        Ok(())
    }
}
