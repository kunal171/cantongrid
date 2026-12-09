//! Compile version-2 grouped cross-contract reconciliation policies with unit and cardinality rules.
use super::definition::Operator;
use crate::{FieldType, ModelError, arithmetic, definition::identifier};
use cantongrid_core::value::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_INPUTS: usize = 4;
pub(super) const MAX_GROUP_FIELDS: usize = 4;
pub(super) const MAX_MEASURES: usize = 16;
pub(super) const MAX_FIELDS: usize = 32;
pub(super) const MAX_CHECKS: usize = 16;
const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 256;
const MAX_TOLERANCE_WHOLE: i128 = 1_000;

/// Per-input group cardinality rule; violations fail the invariant instead of becoming unavailable.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Cardinality {
    Any,
    AtLeastOne,
    ExactlyOne,
}

/// Absent groups never silently become zero unless the policy explicitly declares `empty: "zero"`.
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EmptyBehavior {
    #[default]
    Absent,
    Zero,
}

/// Group-derived unit selector, binding a measure's asset/unit to one declared group key field.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupUnit {
    pub group: String,
}

/// Unit labels are operator declarations; mixed labels or group units cannot combine.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum UnitSpec {
    Label(String),
    Group(GroupUnit),
}

/// Explicit model binding placeholder and required group cardinality for one policy input alias.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InputSpec {
    pub model: String,
    pub cardinality: Cardinality,
}

/// Canonical group key names and ordered per-input projected field mappings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupSpec {
    pub fields: Vec<String>,
    pub map: BTreeMap<String, Vec<String>>,
}

/// Contract count or exact Int64/Numeric sum over one declared input with explicit unit and empty rules.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum MeasureSpec {
    Count {
        input: String,
        unit: UnitSpec,
        #[serde(default)]
        empty: EmptyBehavior,
    },
    Sum {
        input: String,
        field: String,
        #[serde(rename = "as")]
        value_type: FieldType,
        unit: UnitSpec,
        #[serde(default)]
        empty: EmptyBehavior,
    },
}

impl MeasureSpec {
    pub(super) fn input(&self) -> &str {
        match self {
            Self::Count { input, .. } | Self::Sum { input, .. } => input,
        }
    }
    pub(super) fn unit(&self) -> &UnitSpec {
        match self {
            Self::Count { unit, .. } | Self::Sum { unit, .. } => unit,
        }
    }
    pub(super) fn empty(&self) -> EmptyBehavior {
        match self {
            Self::Count { empty, .. } | Self::Sum { empty, .. } => *empty,
        }
    }
    pub(super) fn output_type(&self) -> FieldType {
        match self {
            Self::Count { .. } => FieldType::Int64,
            Self::Sum { value_type, .. } => match value_type {
                FieldType::Int64 => FieldType::Numeric { scale: 0 },
                FieldType::Numeric { scale } => FieldType::Numeric { scale: *scale },
                other => other.clone(),
            },
        }
    }
}

/// Operand inside a v2 derived expression or check: either a named reference or an inline tree.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum GroupOperand {
    Ref(String),
    Expr(Box<GroupExpr>),
}

/// Pure arithmetic over measures, derived fields and typed scalar constants (no division/floats).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum GroupExpr {
    Literal {
        value: Value,
    },
    Add {
        left: GroupOperand,
        right: GroupOperand,
    },
    Subtract {
        left: GroupOperand,
        right: GroupOperand,
    },
    Multiply {
        left: GroupOperand,
        right: GroupOperand,
    },
}

/// Cross-contract check with optional bounded non-negative exact tolerance.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupCheck {
    pub name: String,
    pub left: GroupOperand,
    pub operator: Operator,
    pub right: GroupOperand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Value>,
}

/// Validated version-2 grouped reconciliation policy document payload.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupedDefinition {
    pub name: String,
    pub revision: u32,
    pub inputs: BTreeMap<String, InputSpec>,
    pub group: GroupSpec,
    pub measures: BTreeMap<String, MeasureSpec>,
    #[serde(default)]
    pub fields: BTreeMap<String, GroupExpr>,
    pub checks: Vec<GroupCheck>,
}

#[derive(Clone)]
struct Resolved {
    kind: FieldType,
    unit: Option<UnitSpec>,
    uses_measure: bool,
    depth: usize,
}

#[derive(Clone)]
enum VisitState {
    Visiting,
    Done(Resolved),
}

impl GroupedDefinition {
    /// Enforce strict identifier, cardinality, unit, type, scale, tolerance and work limits.
    pub(super) fn validate(&mut self) -> Result<(), ModelError> {
        if !identifier(&self.name) || self.revision == 0 {
            return Err(ModelError::Definition);
        }
        if self.inputs.is_empty() || self.measures.is_empty() || self.checks.is_empty() {
            return Err(ModelError::Definition);
        }
        if self.inputs.len() > MAX_INPUTS
            || self.group.fields.len() > MAX_GROUP_FIELDS
            || self.measures.len() > MAX_MEASURES
            || self.fields.len() > MAX_FIELDS
            || self.checks.len() > MAX_CHECKS
        {
            return Err(ModelError::Limit);
        }
        self.validate_inputs_and_group()?;
        let mut nodes = 0usize;
        let resolved_measures = self.validate_measures(&mut nodes)?;
        let mut cache: BTreeMap<String, VisitState> = resolved_measures
            .into_iter()
            .map(|(k, v)| (k, VisitState::Done(v)))
            .collect();
        for name in self.fields.keys() {
            if !identifier(name) || self.measures.contains_key(name) {
                return Err(ModelError::Definition);
            }
        }
        for name in self.fields.keys() {
            resolve_named(name, &self.fields, &mut cache, &mut nodes)?;
        }
        self.validate_checks(&mut cache, &mut nodes)?;
        Ok(())
    }

    fn validate_inputs_and_group(&self) -> Result<(), ModelError> {
        let mut seen_models = BTreeSet::new();
        for (alias, spec) in &self.inputs {
            if !identifier(alias)
                || !identifier(&spec.model)
                || !seen_models.insert(spec.model.as_str())
            {
                return Err(ModelError::Definition);
            }
        }
        let mut seen_group = BTreeSet::new();
        for field in &self.group.fields {
            if !identifier(field) || !seen_group.insert(field.as_str()) {
                return Err(ModelError::Definition);
            }
        }
        if self.group.map.len() != self.inputs.len() {
            return Err(ModelError::Definition);
        }
        for (alias, mapped) in &self.group.map {
            if !self.inputs.contains_key(alias) || mapped.len() != self.group.fields.len() {
                return Err(ModelError::Definition);
            }
            if mapped.iter().any(|field| !identifier(field)) {
                return Err(ModelError::Definition);
            }
        }
        Ok(())
    }

    fn validate_measures(
        &self,
        nodes: &mut usize,
    ) -> Result<BTreeMap<String, Resolved>, ModelError> {
        let mut seen_sum_types: BTreeMap<(&str, &str), &FieldType> = BTreeMap::new();
        let mut out = BTreeMap::new();
        for (name, spec) in &self.measures {
            *nodes += 1;
            if *nodes > MAX_NODES {
                return Err(ModelError::Limit);
            }
            if !identifier(name) || !self.inputs.contains_key(spec.input()) {
                return Err(ModelError::Definition);
            }
            match spec.unit() {
                UnitSpec::Label(label) => {
                    if !identifier(label) {
                        return Err(ModelError::Definition);
                    }
                }
                UnitSpec::Group(GroupUnit { group }) => {
                    if !self.group.fields.contains(group) {
                        return Err(ModelError::Definition);
                    }
                }
            }
            if let MeasureSpec::Sum {
                input,
                field,
                value_type,
                ..
            } = spec
            {
                if !identifier(field) {
                    return Err(ModelError::Definition);
                }
                value_type.validate()?;
                if !matches!(value_type, FieldType::Int64 | FieldType::Numeric { .. }) {
                    return Err(ModelError::Type);
                }
                if let Some(prev) =
                    seen_sum_types.insert((input.as_str(), field.as_str()), value_type)
                    && prev != value_type
                {
                    return Err(ModelError::Type);
                }
            }
            out.insert(
                name.clone(),
                Resolved {
                    kind: spec.output_type(),
                    unit: Some(spec.unit().clone()),
                    uses_measure: true,
                    depth: 0,
                },
            );
        }
        Ok(out)
    }

    fn validate_checks(
        &mut self,
        cache: &mut BTreeMap<String, VisitState>,
        nodes: &mut usize,
    ) -> Result<(), ModelError> {
        let mut seen_checks = BTreeSet::new();
        for check in &mut self.checks {
            if !identifier(&check.name) || !seen_checks.insert(check.name.clone()) {
                return Err(ModelError::Definition);
            }
            let left = resolve_operand(&check.left, &self.fields, cache, nodes)?;
            let right = resolve_operand(&check.right, &self.fields, cache, nodes)?;
            if left.kind != right.kind {
                return Err(ModelError::Type);
            }
            if !left.uses_measure && !right.uses_measure {
                return Err(ModelError::Definition);
            }
            if let (Some(u1), Some(u2)) = (&left.unit, &right.unit)
                && u1 != u2
            {
                return Err(ModelError::Type);
            }
            if let Some(tolerance) = check.tolerance.take() {
                if !matches!(check.operator, Operator::Eq | Operator::Lte | Operator::Gte) {
                    return Err(ModelError::Definition);
                }
                left.kind.accepts(&tolerance)?;
                let coeff = match &tolerance {
                    Value::Int64(s) => i128::from(s.parse::<i64>().map_err(|_| ModelError::Type)?),
                    Value::Numeric(d) => arithmetic::coefficient(d)?,
                    _ => return Err(ModelError::Type),
                };
                if coeff < 0 {
                    return Err(ModelError::Definition);
                }
                let scale = match &left.kind {
                    FieldType::Int64 => 0,
                    FieldType::Numeric { scale } => *scale,
                    _ => return Err(ModelError::Type),
                };
                if let Some(max) = 10_i128
                    .checked_pow(scale as u32)
                    .and_then(|unit| unit.checked_mul(MAX_TOLERANCE_WHOLE))
                    && coeff > max
                {
                    return Err(ModelError::Limit);
                }
                if coeff > 0 {
                    check.tolerance = Some(tolerance);
                }
            }
        }
        Ok(())
    }
}

fn resolve_named(
    name: &str,
    fields: &BTreeMap<String, GroupExpr>,
    cache: &mut BTreeMap<String, VisitState>,
    nodes: &mut usize,
) -> Result<Resolved, ModelError> {
    if let Some(state) = cache.get(name) {
        return match state {
            VisitState::Visiting => Err(ModelError::Definition),
            VisitState::Done(resolved) => Ok(resolved.clone()),
        };
    }
    let expr = fields.get(name).ok_or(ModelError::Definition)?;
    cache.insert(name.to_owned(), VisitState::Visiting);
    let resolved = resolve_expr(expr, fields, cache, nodes)?;
    cache.insert(name.to_owned(), VisitState::Done(resolved.clone()));
    Ok(resolved)
}

fn resolve_operand(
    operand: &GroupOperand,
    fields: &BTreeMap<String, GroupExpr>,
    cache: &mut BTreeMap<String, VisitState>,
    nodes: &mut usize,
) -> Result<Resolved, ModelError> {
    match operand {
        GroupOperand::Ref(name) => {
            if !identifier(name) {
                return Err(ModelError::Definition);
            }
            *nodes += 1;
            if *nodes > MAX_NODES {
                return Err(ModelError::Limit);
            }
            let resolved = resolve_named(name, fields, cache, nodes)?;
            let depth = resolved.depth + 1;
            if depth > MAX_DEPTH {
                return Err(ModelError::Limit);
            }
            Ok(Resolved { depth, ..resolved })
        }
        GroupOperand::Expr(expr) => resolve_expr(expr, fields, cache, nodes),
    }
}

fn resolve_expr(
    expr: &GroupExpr,
    fields: &BTreeMap<String, GroupExpr>,
    cache: &mut BTreeMap<String, VisitState>,
    nodes: &mut usize,
) -> Result<Resolved, ModelError> {
    *nodes += 1;
    if *nodes > MAX_NODES {
        return Err(ModelError::Limit);
    }
    match expr {
        GroupExpr::Literal { value } => {
            let kind = match value {
                Value::Int64(_) => FieldType::Int64,
                Value::Numeric(n) => FieldType::Numeric { scale: n.scale },
                _ => return Err(ModelError::Type),
            };
            kind.accepts(value)?;
            Ok(Resolved {
                kind,
                unit: None,
                uses_measure: false,
                depth: 0,
            })
        }
        GroupExpr::Add { left, right }
        | GroupExpr::Subtract { left, right }
        | GroupExpr::Multiply { left, right } => {
            let is_mul = matches!(expr, GroupExpr::Multiply { .. });
            let l = resolve_operand(left, fields, cache, nodes)?;
            let r = resolve_operand(right, fields, cache, nodes)?;
            let depth = l.depth.max(r.depth) + 1;
            if depth > MAX_DEPTH {
                return Err(ModelError::Limit);
            }
            let kind = match (&l.kind, &r.kind) {
                (FieldType::Int64, FieldType::Int64) => FieldType::Int64,
                (FieldType::Numeric { scale: a }, FieldType::Numeric { scale: b })
                    if a == b && !is_mul =>
                {
                    l.kind.clone()
                }
                (FieldType::Numeric { .. }, FieldType::Int64) if is_mul => l.kind.clone(),
                (FieldType::Int64, FieldType::Numeric { .. }) if is_mul => r.kind.clone(),
                _ => return Err(ModelError::Type),
            };
            let unit = match (is_mul, l.unit, r.unit) {
                (false, Some(a), Some(b)) if a == b => Some(a),
                (false, None, None) => None,
                (true, Some(a), None) | (true, None, Some(a)) => Some(a),
                (true, None, None) => None,
                _ => return Err(ModelError::Type),
            };
            Ok(Resolved {
                kind,
                unit,
                uses_measure: l.uses_measure || r.uses_measure,
                depth,
            })
        }
    }
}
