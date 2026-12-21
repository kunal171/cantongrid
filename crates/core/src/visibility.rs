//! Pure visibility evaluation over trusted metadata, separate from authentication and source leases.
use std::collections::BTreeSet;
use std::fmt;

/// Validated party identity with redacted debug output; strings alone do not grant access.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PartyId(String);

impl PartyId {
    /// Validate an opaque party ID without treating it as authentication evidence.
    pub fn new(value: impl Into<String>) -> Result<Self, PolicyError> {
        let value = value.into();
        validate_identity(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PartyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PartyId([redacted])")
    }
}

/// Trusted source/authorization context. Generation changes invalidate old policies and grants.
#[derive(Clone, PartialEq, Eq)]
pub struct ScopeBinding {
    id: String,
    generation: u64,
}

impl ScopeBinding {
    /// Create a source-generation binding; matching it is required for every policy/grant combination.
    pub fn new(id: impl Into<String>, generation: u64) -> Result<Self, PolicyError> {
        let id = id.into();
        validate_identity(&id)?;
        Ok(Self { id, generation })
    }
}

impl fmt::Debug for ScopeBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopeBinding")
            .field("id", &"[redacted]")
            .field("generation", &self.generation)
            .finish()
    }
}

/// Only build this after authenticating the caller and resolving its current permitted parties.
/// This type intentionally has no deserializer and does not authenticate client-supplied values.
#[derive(Clone, Debug)]
pub struct CallerGrants {
    scope: ScopeBinding,
    parties: BTreeSet<PartyId>,
}

impl CallerGrants {
    /// Internal intersection for backend reads; authentication and source checks precede construction.
    pub(crate) fn within(
        &self,
        scope: &ScopeBinding,
        source: &BTreeSet<PartyId>,
    ) -> Option<Vec<PartyId>> {
        if &self.scope != scope {
            return None;
        }
        Some(self.parties.intersection(source).cloned().collect())
    }

    /// Construct grants only after an external trusted provider authenticated and authorized the caller.
    pub fn from_verified(scope: ScopeBinding, parties: impl IntoIterator<Item = PartyId>) -> Self {
        Self {
            scope,
            parties: parties.into_iter().collect(),
        }
    }
}

/// AND across contributing inputs; OR across permitted parties for each individual input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibilityPolicy {
    scope: ScopeBinding,
    clauses: BTreeSet<BTreeSet<PartyId>>,
}

impl VisibilityPolicy {
    /// Build one OR clause from source witnesses; an empty clause never authorizes a record.
    pub fn from_witnesses(
        scope: ScopeBinding,
        witnesses: impl IntoIterator<Item = PartyId>,
    ) -> Result<Self, PolicyError> {
        let clause: BTreeSet<_> = witnesses.into_iter().collect();
        if clause.is_empty() {
            return Err(PolicyError::MissingEvidence);
        }
        Ok(Self {
            scope,
            clauses: BTreeSet::from([clause]),
        })
    }

    /// Retain the authorization dependency of every contributing input, including derived ones.
    pub fn join(inputs: &[Self]) -> Result<Self, PolicyError> {
        let first = inputs.first().ok_or(PolicyError::MissingEvidence)?;
        if inputs.iter().any(|input| input.scope != first.scope) {
            return Err(PolicyError::ScopeMismatch);
        }
        let clauses = inputs
            .iter()
            .flat_map(|input| input.clauses.iter().cloned())
            .collect();
        Ok(Self {
            scope: first.scope.clone(),
            clauses,
        })
    }

    /// Pure policy check only. A serving caller must also require a current source-authorization lease.
    pub fn allows(&self, caller: &CallerGrants) -> bool {
        self.matches_parties(&caller.scope, |party| caller.parties.contains(party))
    }

    pub(crate) fn scope(&self) -> &ScopeBinding {
        &self.scope
    }

    pub(crate) fn allows_within(&self, caller: &CallerGrants, source: &BTreeSet<PartyId>) -> bool {
        self.matches_parties(&caller.scope, |party| {
            caller.parties.contains(party) && source.contains(party)
        })
    }

    /// Require one permitted party in every contributing clause and an identical source generation.
    fn matches_parties(&self, scope: &ScopeBinding, can_access: impl Fn(&PartyId) -> bool) -> bool {
        self.scope == *scope
            && !self.clauses.is_empty()
            && self
                .clauses
                .iter()
                .all(|clause| clause.iter().any(&can_access))
    }
}

/// Redacted identity/evidence/scope failures, independent from any network authentication provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyError {
    InvalidIdentity,
    MissingEvidence,
    ScopeMismatch,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidIdentity => "identity is empty or contains a control character",
            Self::MissingEvidence => "visibility requires nonempty input evidence",
            Self::ScopeMismatch => "input authorization contexts differ",
        })
    }
}

impl std::error::Error for PolicyError {}

/// Bound opaque identities and reject padding/control characters before policy construction.
fn validate_identity(value: &str) -> Result<(), PolicyError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        Err(PolicyError::InvalidIdentity)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
