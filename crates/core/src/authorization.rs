//! Bounded source grants for pure authorization decisions; no network credential verification here.
use crate::visibility::{CallerGrants, PartyId, ScopeBinding, VisibilityPolicy};
use std::collections::BTreeSet;
use std::fmt;
use std::time::{Duration, Instant};

/// Initial core policy bound, not a measured guarantee of a deployed service.
pub const MAX_SOURCE_LEASE: Duration = Duration::from_secs(15);

/// Non-cloneable, non-deserializable evidence produced after a trusted source grant check.
/// A provider must invalidate it on known scope changes and issue a fresh generation as needed.
#[derive(Debug)]
pub struct SourceLease {
    scope: ScopeBinding,
    parties: BTreeSet<PartyId>,
    checked_at: Instant,
    valid_until: Instant,
    valid: bool,
}

impl SourceLease {
    /// Bound trusted provider evidence by check time, credential expiry and the maximum lease duration.
    pub fn from_verified(
        scope: ScopeBinding,
        parties: impl IntoIterator<Item = PartyId>,
        checked_at: Instant,
        valid_for: Duration,
        credential_valid_until: Instant,
    ) -> Result<Self, LeaseError> {
        let parties: BTreeSet<_> = parties.into_iter().collect();
        if parties.is_empty() {
            return Err(LeaseError::MissingGrants);
        }
        if valid_for.is_zero() || valid_for > MAX_SOURCE_LEASE {
            return Err(LeaseError::InvalidDuration);
        }
        if credential_valid_until <= checked_at {
            return Err(LeaseError::ExpiredCredential);
        }
        let valid_until = checked_at
            .checked_add(valid_for)
            .ok_or(LeaseError::InvalidDuration)?
            .min(credential_valid_until);
        Ok(Self {
            scope,
            parties,
            checked_at,
            valid_until,
            valid: true,
        })
    }

    /// Connector-only current source scope; this does not authenticate an API caller.
    pub fn source_parties(&self, scope: &ScopeBinding, now: Instant) -> Option<&BTreeSet<PartyId>> {
        (self.valid && now >= self.checked_at && now < self.valid_until && &self.scope == scope)
            .then_some(&self.parties)
    }

    /// Effective parties for a backend SQL read. This is not an identity or token verifier.
    /// Call again after the read so a result cannot outlive the source lease.
    pub fn read_parties(
        &self,
        scope: &ScopeBinding,
        caller: &CallerGrants,
        now: Instant,
    ) -> Option<Vec<PartyId>> {
        if !self.valid || now < self.checked_at || now >= self.valid_until || &self.scope != scope {
            return None;
        }
        caller.within(scope, &self.parties)
    }

    /// Drop known-revoked evidence immediately even if its original deadline has not passed.
    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    /// Caller authentication, grant retrieval and payload handling belong to separate layers.
    pub fn authorize(
        &self,
        policy: &VisibilityPolicy,
        caller: &CallerGrants,
        now: Instant,
    ) -> bool {
        self.valid
            && now >= self.checked_at
            && now < self.valid_until
            && policy.scope() == &self.scope
            && policy.allows_within(caller, &self.parties)
    }
}

/// Lease construction failures; callers must not fall back to earlier source permissions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaseError {
    MissingGrants,
    InvalidDuration,
    ExpiredCredential,
}

impl fmt::Display for LeaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingGrants => "source authorization requires current grants",
            Self::InvalidDuration => "source lease duration is outside the permitted bound",
            Self::ExpiredCredential => "source credential has expired",
        })
    }
}

impl std::error::Error for LeaseError {}

#[cfg(test)]
mod tests;
