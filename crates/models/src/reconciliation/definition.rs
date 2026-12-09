//! Compile a bounded immutable policy separately from untrusted fixture inputs.
use super::grouped::GroupedDefinition;
use crate::{Expression, FieldType, ModelError, definition::identifier};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

/// Closed exact-order relations; null tests, approximations and executable predicates are unsupported.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

/// Check operands refer only to declared expression names, never arbitrary SQL or payload paths.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    pub name: String,
    pub left: String,
    pub operator: Operator,
    pub right: String,
}
/// Private wire definition: callers cannot deserialize an allegedly compiled/authorized policy.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub name: String,
    pub revision: u32,
    pub fields: BTreeMap<String, Expression>,
    pub checks: Vec<Check>,
}

pub(super) enum PolicyDefinition {
    V1(Definition),
    V2(GroupedDefinition),
}

/// Version the entire policy grammar independently from the application's revision identifier.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<T> {
    version: u32,
    policy: T,
}

/// A compiled pure policy; this identity grants no source or caller rights.
pub struct Policy {
    pub(super) definition: PolicyDefinition,
    fingerprint: String,
}
impl fmt::Debug for Policy {
    /// Configuration can contain private literals and field paths; keep Debug output redacted too.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Policy([redacted])")
    }
}
impl Policy {
    /// Reject ambiguous input and validate shared expression budgets before canonical fingerprinting.
    pub fn parse(text: &str) -> Result<Self, ModelError> {
        if text.len() > 65536 {
            return Err(ModelError::Limit);
        }
        let raw: Document<serde_json::Value> =
            cantongrid_core::document::parse(text).map_err(|_| ModelError::Document)?;
        match raw.version {
            1 => {
                let mut policy: Definition =
                    serde_json::from_value(raw.policy).map_err(|_| ModelError::Document)?;
                policy.validate()?;
                policy.checks.sort_by(|a, b| a.name.cmp(&b.name));
                let canonical = serde_json::to_vec(&Document {
                    version: 1,
                    policy: &policy,
                })
                .map_err(|_| ModelError::Document)?;
                Ok(Self {
                    definition: PolicyDefinition::V1(policy),
                    fingerprint: digest(b"cantongrid:reconciliation:policy:v1\0", &canonical),
                })
            }
            2 => {
                let mut policy: GroupedDefinition =
                    serde_json::from_value(raw.policy).map_err(|_| ModelError::Document)?;
                policy.validate()?;
                policy.checks.sort_by(|a, b| a.name.cmp(&b.name));
                let canonical = serde_json::to_vec(&Document {
                    version: 2,
                    policy: &policy,
                })
                .map_err(|_| ModelError::Document)?;
                Ok(Self {
                    definition: PolicyDefinition::V2(policy),
                    fingerprint: digest(b"cantongrid:reconciliation:policy:v2\0", &canonical),
                })
            }
            _ => Err(ModelError::Definition),
        }
    }
    /// Compiled policy document version (`1` per-contract or `2` grouped cross-contract).
    pub fn version(&self) -> u32 {
        match &self.definition {
            PolicyDefinition::V1(_) => 1,
            PolicyDefinition::V2(_) => 2,
        }
    }
    /// Names/revisions are configured metadata, not identifiers copied from a ledger payload.
    pub fn name(&self) -> &str {
        match &self.definition {
            PolicyDefinition::V1(d) => &d.name,
            PolicyDefinition::V2(d) => &d.name,
        }
    }
    /// Policy revisions are positive explicit developer versions, independent of source offsets.
    pub fn revision(&self) -> u32 {
        match &self.definition {
            PolicyDefinition::V1(d) => d.revision,
            PolicyDefinition::V2(d) => d.revision,
        }
    }
    /// Canonical definitions include the revision; input formatting and check order are immaterial.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    /// Expose the finite configured check count without retaining or inspecting any source data.
    pub fn check_count(&self) -> usize {
        match &self.definition {
            PolicyDefinition::V1(d) => d.checks.len(),
            PolicyDefinition::V2(d) => d.checks.len(),
        }
    }
    /// Configured, canonical check names support sanitized summaries without exposing expressions.
    pub fn check_names(&self) -> impl ExactSizeIterator<Item = &str> {
        let names: Vec<&str> = match &self.definition {
            PolicyDefinition::V1(d) => d.checks.iter().map(|check| check.name.as_str()).collect(),
            PolicyDefinition::V2(d) => d.checks.iter().map(|check| check.name.as_str()).collect(),
        };
        names.into_iter()
    }
}

/// Domain separation prevents a policy receipt from being confused with a model fingerprint.
fn digest(domain: &[u8], canonical: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(domain);
    digest.update(canonical);
    digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl Definition {
    /// Numeric operands must agree exactly in type/scale; optional/missing values never mean zero.
    fn validate(&self) -> Result<(), ModelError> {
        if !identifier(&self.name)
            || self.revision == 0
            || self.fields.is_empty()
            || self.checks.is_empty()
        {
            return Err(ModelError::Definition);
        }
        if self.fields.len() > 32 || self.checks.len() > 16 {
            return Err(ModelError::Limit);
        }
        let mut nodes = 0;
        let mut types = BTreeMap::new();
        for (name, expression) in &self.fields {
            if !identifier(name) {
                return Err(ModelError::Definition);
            }
            let kind = expression.output_type_at(0, &mut nodes)?;
            if !matches!(kind, FieldType::Int64 | FieldType::Numeric { .. }) {
                return Err(ModelError::Type);
            }
            types.insert(name, kind);
        }
        let mut names = BTreeSet::new();
        for check in &self.checks {
            if !identifier(&check.name) || !names.insert(&check.name) {
                return Err(ModelError::Definition);
            }
            let left = types.get(&check.left).ok_or(ModelError::Definition)?;
            let right = types.get(&check.right).ok_or(ModelError::Definition)?;
            if left != right {
                return Err(ModelError::Type);
            }
        }
        Ok(())
    }
}
