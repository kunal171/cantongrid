//! Source-neutral, in-memory lifecycle reference engine. No durable checkpoint claim.
use crate::{
    authorization::SourceLease,
    config::{Plan, SourceContext, TemplateId, identifier},
    value::Value,
    visibility::{CallerGrants, PartyId, VisibilityPolicy},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    time::Instant,
};

/// Normalized create/archive actions; missing source witnesses require an explicit prior-create policy.
#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    Create(Value),
    Archive,
    /// Source archive has no witnesses; access depends on the previously observed creation.
    ArchiveByPriorContract,
}

/// Original lifecycle evidence, retaining witness scope and source-local provenance for later authorization.
#[derive(Clone, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub contract: String,
    pub template: TemplateId,
    pub witnesses: BTreeSet<PartyId>,
    pub observed_at_micros: i64,
    pub ledger_at_micros: Option<i64>,
    pub origin: Option<Origin>,
    pub action: Action,
}

/// Verified source-local event origin, independent of the delivery page/checkpoint position.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub offset: i64,
    pub snapshot_observation: bool,
}

/// One ordered delivery staged atomically; its position is not a universal ledger height.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    pub context: SourceContext,
    /// Opaque source position. Only fixture delivery order establishes ordering here.
    pub position: String,
    pub events: Vec<Event>,
}

impl fmt::Debug for Batch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Batch([redacted])")
    }
}

/// Current immutable contract revision plus its retained creation visibility and active flag.
#[derive(Clone, PartialEq, Eq)]
pub struct Contract {
    pub id: String,
    pub template: TemplateId,
    pub payload: Value,
    pub created_by: String,
    pub position: String,
    policy: VisibilityPolicy,
    active: bool,
}

/// History entry with the visibility clauses required to read that event under current grants.
#[derive(Clone, PartialEq, Eq)]
pub struct Observation {
    pub event: Event,
    pub position: String,
    policy: VisibilityPolicy,
}

/// In-memory reference state; cloned staging gives atomic fixture application, not durable storage.
#[derive(Clone)]
pub struct Engine {
    plan: Plan,
    contracts: BTreeMap<String, Contract>,
    history: Vec<Observation>,
    batches: BTreeMap<String, Batch>,
    event_positions: BTreeMap<String, (String, Event)>,
    checkpoint: Option<String>,
}

impl Engine {
    /// Start empty reference state for one validated plan; no source permissions are inferred.
    pub fn new(plan: Plan) -> Self {
        Self {
            plan,
            contracts: BTreeMap::new(),
            history: vec![],
            batches: BTreeMap::new(),
            event_positions: BTreeMap::new(),
            checkpoint: None,
        }
    }

    /// Validate and stage a whole source batch before publishing any state/progress.
    /// Owned storage implements the same whole-delivery boundary with a durable SQL transaction.
    pub fn apply(&mut self, batch: Batch) -> Result<bool, IngestError> {
        if batch.context != self.plan.context {
            return Err(IngestError::Context);
        }
        if !identifier(&batch.position) {
            return Err(IngestError::InvalidEvent);
        }
        if let Some(previous) = self.batches.get(&batch.position) {
            return if *previous == batch {
                Ok(false)
            } else {
                Err(IngestError::Conflict)
            };
        }
        let mut staged = self.clone();
        for event in &batch.events {
            staged.apply_event(event, &batch.position)?;
        }
        staged.checkpoint = Some(batch.position.clone());
        staged.batches.insert(batch.position.clone(), batch);
        *self = staged;
        Ok(true)
    }

    /// Validate and stage one event, preserving create/archive dependencies and rejecting identity reuse.
    fn apply_event(&mut self, event: &Event, position: &str) -> Result<(), IngestError> {
        if !identifier(&event.id)
            || !identifier(&event.contract)
            || event.template.validate().is_err()
            || event.observed_at_micros < 0
            || event.ledger_at_micros.is_some_and(|time| time < 0)
            || event.origin.as_ref().is_some_and(|o| o.offset < 0)
        {
            return Err(IngestError::InvalidEvent);
        }
        let inherited = matches!(event.action, Action::ArchiveByPriorContract);
        if (inherited && (!self.plan.is_live() || !event.witnesses.is_empty()))
            || (!inherited
                && (event.witnesses.is_empty() || event.witnesses.is_disjoint(&self.plan.parties)))
        {
            return Err(IngestError::Visibility);
        }
        if let Action::Create(value) = &event.action {
            value.validate().map_err(|_| IngestError::Value)?;
        }
        if let Some((previous_position, previous_event)) = self.event_positions.get(&event.id) {
            return if previous_position == position && previous_event == event {
                Ok(())
            } else {
                Err(IngestError::Conflict)
            };
        }
        self.event_positions
            .insert(event.id.clone(), (position.into(), event.clone()));
        if !self.plan.templates.contains(&event.template) {
            return Ok(());
        }
        let policy = if inherited {
            self.contracts
                .get(&event.contract)
                .ok_or(IngestError::Lifecycle)?
                .policy
                .clone()
        } else {
            VisibilityPolicy::from_witnesses(
                self.plan.context.binding(),
                event.witnesses.iter().cloned(),
            )
            .map_err(|_| IngestError::Visibility)?
        };
        let policy = match &event.action {
            Action::Create(payload) => {
                if self.contracts.contains_key(&event.contract) {
                    return Err(IngestError::Lifecycle);
                }
                self.contracts.insert(
                    event.contract.clone(),
                    Contract {
                        id: event.contract.clone(),
                        template: event.template.clone(),
                        payload: payload.clone(),
                        created_by: event.id.clone(),
                        position: position.into(),
                        policy: policy.clone(),
                        active: true,
                    },
                );
                policy
            }
            Action::Archive | Action::ArchiveByPriorContract => {
                let contract = self
                    .contracts
                    .get_mut(&event.contract)
                    .ok_or(IngestError::Lifecycle)?;
                if !contract.active || contract.template != event.template {
                    return Err(IngestError::Lifecycle);
                }
                // Archival evidence cannot widen access beyond the original contract evidence.
                let combined = VisibilityPolicy::join(&[contract.policy.clone(), policy])
                    .map_err(|_| IngestError::Visibility)?;
                contract.active = false;
                combined
            }
        };
        self.history.push(Observation {
            event: event.clone(),
            position: position.into(),
            policy,
        });
        Ok(())
    }

    /// Return only active contracts authorized by both the caller and the current source lease.
    pub fn active<'a>(
        &'a self,
        caller: &CallerGrants,
        lease: &SourceLease,
        now: Instant,
    ) -> Vec<&'a Contract> {
        self.contracts
            .values()
            .filter(|c| c.active && lease.authorize(&c.policy, caller, now))
            .collect()
    }

    /// Reauthorize retained event evidence on read; archival does not erase visibility dependencies.
    pub fn history<'a>(
        &'a self,
        caller: &CallerGrants,
        lease: &SourceLease,
        now: Instant,
    ) -> Vec<&'a Observation> {
        self.history
            .iter()
            .filter(|o| lease.authorize(&o.policy, caller, now))
            .collect()
    }

    /// Operator progress, never an API cursor or a universal ledger height.
    pub fn checkpoint(&self) -> Option<&str> {
        self.checkpoint.as_deref()
    }
}

/// Redacted lifecycle rejection classes; a rejected event must not acknowledge its delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IngestError {
    Context,
    InvalidEvent,
    Visibility,
    Value,
    Conflict,
    Lifecycle,
}
impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Context => "batch source/network/generation differs from the validated plan",
            Self::InvalidEvent => "invalid event identity, position, template or timestamp",
            Self::Visibility => "missing witnesses or event outside the declared source parties",
            Self::Value => "invalid or unsupported typed payload",
            Self::Conflict => "conflicting delivery at an existing event identity or position",
            Self::Lifecycle => "invalid lifecycle transition: expected a unique create followed by at most one matching archive",
        })
    }
}
impl std::error::Error for IngestError {}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod live_policy_tests;
