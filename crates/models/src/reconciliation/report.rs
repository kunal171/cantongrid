//! Finite fixture diagnostics never upgrade supplied data into trusted source evidence.
use super::Policy;
use crate::ModelError;
use serde::Serialize;
use std::collections::BTreeMap;

/// A mathematical comparison of supplied fixture inputs, not a finding about an authenticated ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureResult {
    Satisfied,
    Violated,
    Unavailable,
}

/// Only configured identities and finite error codes leave the evaluator; values/paths stay private.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckFinding {
    pub name: String,
    pub fixture_comparison: FixtureResult,
    pub error_code: Option<&'static str>,
}
/// An immutable policy identity can be recorded without serializing its literals or expression paths.
#[derive(Debug, Serialize)]
pub struct PolicyIdentity {
    pub name: String,
    pub revision: String,
    pub fingerprint: String,
}
/// Serialization only: untrusted JSON cannot deserialize an allegedly verified reconciliation receipt.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    format_version: u32,
    policy: PolicyIdentity,
    status: &'static str,
    coverage: &'static str,
    source_scope: Option<String>,
    source_offset: Option<String>,
    complete_within_configured_scope: bool,
    checks: Vec<CheckFinding>,
}
impl Report {
    /// Every offline outcome remains unverified, even when every mathematical comparison is satisfied.
    pub(super) fn fixture(policy: &Policy, checks: Vec<CheckFinding>) -> Self {
        Self {
            format_version: 1,
            policy: PolicyIdentity {
                name: policy.name().into(),
                revision: policy.revision().to_string(),
                fingerprint: policy.fingerprint().into(),
            },
            status: "unverified",
            coverage: "supplied_fixture_only",
            source_scope: None,
            source_offset: None,
            complete_within_configured_scope: false,
            checks,
        }
    }
    /// Fail closed when the per-contract v1 evaluator is given a grouped v2 policy.
    pub(super) fn unavailable_definition(policy: &Policy) -> Self {
        let checks = policy
            .check_names()
            .map(|name| CheckFinding {
                name: name.into(),
                fixture_comparison: FixtureResult::Unavailable,
                error_code: Some(code(ModelError::Definition)),
            })
            .collect();
        Self::fixture(policy, checks)
    }
    /// Consumers can inspect fixture outcomes but cannot use them as authenticated source capabilities.
    pub fn checks(&self) -> &[CheckFinding] {
        &self.checks
    }
}

/// Group-level summary for one check in a version-2 policy without exposing group keys or amounts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedCheckFinding {
    pub name: String,
    pub satisfied: String,
    pub within_tolerance: String,
    pub violated: String,
    pub cardinality_violated: String,
    pub unavailable: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codes: Vec<&'static str>,
}

/// Sanitized version-2 grouped reconciliation summary; supplied fixtures remain unverified.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedReport {
    format_version: u32,
    policy: PolicyIdentity,
    status: &'static str,
    comparison: FixtureResult,
    coverage: &'static str,
    evidence_class: &'static str,
    units_declared_only: bool,
    source_scope: Option<String>,
    source_offset: Option<String>,
    complete_within_configured_scope: bool,
    groups: String,
    contracts: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
    checks: Vec<GroupedCheckFinding>,
}

impl GroupedReport {
    pub(super) fn fixture_error(policy: &Policy, error_code: &'static str) -> Self {
        let checks = policy
            .check_names()
            .map(|name| GroupedCheckFinding {
                name: name.into(),
                satisfied: "0".into(),
                within_tolerance: "0".into(),
                violated: "0".into(),
                cardinality_violated: "0".into(),
                unavailable: "0".into(),
                codes: vec![error_code],
            })
            .collect();
        Self {
            format_version: 2,
            policy: PolicyIdentity {
                name: policy.name().into(),
                revision: policy.revision().to_string(),
                fingerprint: policy.fingerprint().into(),
            },
            status: "unverified",
            comparison: FixtureResult::Unavailable,
            coverage: "supplied_fixture_only",
            evidence_class: "fixture",
            units_declared_only: true,
            source_scope: None,
            source_offset: None,
            complete_within_configured_scope: false,
            groups: "0".into(),
            contracts: BTreeMap::new(),
            error_code: Some(error_code),
            checks,
        }
    }

    pub(super) fn fixture_evaluated(
        policy: &Policy,
        groups: usize,
        contracts: BTreeMap<String, usize>,
        checks: Vec<GroupedCheckFinding>,
    ) -> Self {
        let comparison = if checks.iter().any(|c| c.unavailable != "0") {
            FixtureResult::Unavailable
        } else if checks.iter().any(|c| c.violated != "0") {
            FixtureResult::Violated
        } else {
            FixtureResult::Satisfied
        };
        Self {
            format_version: 2,
            policy: PolicyIdentity {
                name: policy.name().into(),
                revision: policy.revision().to_string(),
                fingerprint: policy.fingerprint().into(),
            },
            status: "unverified",
            comparison,
            coverage: "supplied_fixture_only",
            evidence_class: "fixture",
            units_declared_only: true,
            source_scope: None,
            source_offset: None,
            complete_within_configured_scope: false,
            groups: groups.to_string(),
            contracts: contracts
                .into_iter()
                .map(|(alias, count)| (alias, count.to_string()))
                .collect(),
            error_code: None,
            checks,
        }
    }

    /// Inspect redacted per-check group counts.
    pub fn checks(&self) -> &[GroupedCheckFinding] {
        &self.checks
    }
    /// Overall comparison across all checks (`unavailable` dominates `violated` dominates `satisfied`).
    pub fn comparison(&self) -> FixtureResult {
        self.comparison
    }
    /// Total distinct groups evaluated (as an exact decimal string).
    pub fn groups(&self) -> &str {
        &self.groups
    }
    /// Per-input contract counts keyed by policy-declared alias (as exact decimal strings).
    pub fn contracts(&self) -> &BTreeMap<String, String> {
        &self.contracts
    }
    /// Top-level redacted failure code if evaluation aborted before per-group evaluation.
    pub fn error_code(&self) -> Option<&'static str> {
        self.error_code
    }
}

/// Error classifications are stable and redacted; driver/parser text and supplied values are excluded.
pub(super) fn code(error: ModelError) -> &'static str {
    match error {
        ModelError::Document => "document",
        ModelError::Definition => "definition",
        ModelError::Type => "type",
        ModelError::Path => "path",
        ModelError::Missing => "missing",
        ModelError::Overflow => "overflow",
        ModelError::Limit => "limit",
        ModelError::Query => "query",
    }
}
