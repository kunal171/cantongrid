//! Exact grouped cross-contract evaluation; offline fixtures remain unverified.
use super::{
    Policy,
    grouped::{
        Cardinality, EmptyBehavior, GroupExpr, GroupOperand, GroupedDefinition, MeasureSpec,
        UnitSpec,
    },
    report::{self, GroupedCheckFinding, GroupedReport},
};
use crate::{
    FieldType, ModelError,
    arithmetic::{self, Operation},
    evaluate::convert,
};
use cantongrid_core::value::Value;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_FIXTURE_BYTES: usize = 16 * 1024 * 1024;
const MAX_CONTRACTS_PER_INPUT: usize = 1024;
const MAX_TOTAL_CONTRACTS: usize = 4096;
const MAX_GROUPS: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureEnvelope {
    inputs: BTreeMap<String, Vec<serde_json::Value>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Bool,
    Text,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SlotValue {
    Bool(bool),
    Text(String),
}

impl SlotValue {
    fn kind(&self) -> SlotKind {
        match self {
            Self::Bool(_) => SlotKind::Bool,
            Self::Text(_) => SlotKind::Text,
        }
    }
}

enum MeasureAccum {
    Count(usize),
    Sum {
        scale: u8,
        sum: Result<i128, ModelError>,
    },
}

enum MeasureIssue {
    Absent,
    Error(ModelError),
}

struct GroupBucket {
    counts: BTreeMap<String, usize>,
    accum: BTreeMap<String, MeasureAccum>,
}

/// Evaluate an untrusted multi-input JSON fixture against a compiled version-2 policy.
pub(super) fn evaluate_fixture(
    policy: &Policy,
    def: &GroupedDefinition,
    payload: &str,
) -> GroupedReport {
    if payload.len() > MAX_FIXTURE_BYTES {
        return GroupedReport::fixture_error(policy, report::code(ModelError::Limit));
    }
    let envelope: FixtureEnvelope = match cantongrid_core::document::parse(payload) {
        Ok(env) => env,
        Err(_) => return GroupedReport::fixture_error(policy, report::code(ModelError::Document)),
    };
    match evaluate_json_inputs(policy, def, &envelope.inputs) {
        Ok(report) => report,
        Err(error) => GroupedReport::fixture_error(policy, report::code(error)),
    }
}

fn evaluate_json_inputs(
    policy: &Policy,
    def: &GroupedDefinition,
    inputs: &BTreeMap<String, Vec<serde_json::Value>>,
) -> Result<GroupedReport, ModelError> {
    if inputs.len() != def.inputs.len() || !def.inputs.keys().all(|k| inputs.contains_key(k)) {
        return Err(ModelError::Definition);
    }
    let mut contracts = BTreeMap::new();
    let mut total_contracts = 0usize;
    for (alias, rows) in inputs {
        if rows.len() > MAX_CONTRACTS_PER_INPUT {
            return Err(ModelError::Limit);
        }
        total_contracts = total_contracts
            .checked_add(rows.len())
            .ok_or(ModelError::Limit)?;
        if total_contracts > MAX_TOTAL_CONTRACTS {
            return Err(ModelError::Limit);
        }
        contracts.insert(alias.clone(), rows.len());
    }
    if total_contracts == 0 {
        return Err(ModelError::Missing);
    }
    let group_unit_slots: BTreeSet<usize> = def
        .measures
        .values()
        .filter_map(|m| match m.unit() {
            UnitSpec::Group(g) => def.group.fields.iter().position(|f| f == &g.group),
            UnitSpec::Label(_) => None,
        })
        .collect();
    let mut slot_kinds: Vec<Option<SlotKind>> = vec![None; def.group.fields.len()];
    let mut buckets: BTreeMap<Vec<SlotValue>, GroupBucket> = BTreeMap::new();
    for (alias, rows) in inputs {
        let key_fields = &def.group.map[alias];
        let input_measures: Vec<(&String, &MeasureSpec)> = def
            .measures
            .iter()
            .filter(|(_, spec)| spec.input() == alias)
            .collect();
        for row in rows {
            let obj = row.as_object().ok_or(ModelError::Type)?;
            let mut key = Vec::with_capacity(key_fields.len());
            for (slot_idx, field_name) in key_fields.iter().enumerate() {
                let value = decode_slot(obj.get(field_name), group_unit_slots.contains(&slot_idx))?;
                match slot_kinds[slot_idx] {
                    None => slot_kinds[slot_idx] = Some(value.kind()),
                    Some(expected) if expected == value.kind() => {}
                    Some(_) => return Err(ModelError::Type),
                }
                key.push(value);
            }
            let is_new = !buckets.contains_key(&key);
            if is_new && buckets.len() >= MAX_GROUPS {
                return Err(ModelError::Limit);
            }
            let bucket = buckets.entry(key).or_insert_with(|| GroupBucket {
                counts: def.inputs.keys().map(|k| (k.clone(), 0)).collect(),
                accum: BTreeMap::new(),
            });
            *bucket.counts.get_mut(alias).ok_or(ModelError::Definition)? += 1;
            for &(m_name, m_spec) in &input_measures {
                accumulate_json_measure(bucket, m_name, m_spec, obj)?;
            }
        }
    }
    let checks = evaluate_buckets(def, &buckets)?;
    Ok(GroupedReport::fixture_evaluated(
        policy,
        buckets.len(),
        contracts,
        checks,
    ))
}

fn decode_slot(
    raw: Option<&serde_json::Value>,
    require_non_empty_text: bool,
) -> Result<SlotValue, ModelError> {
    let val = raw.filter(|v| !v.is_null()).ok_or(ModelError::Missing)?;
    match val {
        serde_json::Value::Bool(b) => {
            if require_non_empty_text {
                return Err(ModelError::Type);
            }
            Ok(SlotValue::Bool(*b))
        }
        serde_json::Value::String(s) => {
            if s.contains('\0') || (require_non_empty_text && s.is_empty()) {
                return Err(ModelError::Type);
            }
            Ok(SlotValue::Text(s.clone()))
        }
        _ => Err(ModelError::Type),
    }
}

fn accumulate_json_measure(
    bucket: &mut GroupBucket,
    name: &str,
    spec: &MeasureSpec,
    row: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), ModelError> {
    match spec {
        MeasureSpec::Count { .. } => {
            let entry = bucket
                .accum
                .entry(name.to_owned())
                .or_insert(MeasureAccum::Count(0));
            if let MeasureAccum::Count(count) = entry {
                *count += 1;
            }
        }
        MeasureSpec::Sum {
            field, value_type, ..
        } => {
            let val = convert(value_type, row.get(field))?;
            let (coeff, sum_scale) = match &val {
                Value::Int64(text) => (
                    i128::from(text.parse::<i64>().map_err(|_| ModelError::Type)?),
                    0,
                ),
                Value::Numeric(dec) => (arithmetic::coefficient(dec)?, dec.scale),
                _ => return Err(ModelError::Type),
            };
            let entry = bucket
                .accum
                .entry(name.to_owned())
                .or_insert(MeasureAccum::Sum {
                    scale: sum_scale,
                    sum: Ok(0),
                });
            if let MeasureAccum::Sum { sum, .. } = entry
                && let Ok(current) = *sum
            {
                *sum = current.checked_add(coeff).ok_or(ModelError::Overflow);
            }
        }
    }
    Ok(())
}

fn evaluate_buckets(
    def: &GroupedDefinition,
    buckets: &BTreeMap<Vec<SlotValue>, GroupBucket>,
) -> Result<Vec<GroupedCheckFinding>, ModelError> {
    #[derive(Default)]
    struct Tallies {
        satisfied: usize,
        within_tolerance: usize,
        violated: usize,
        cardinality_violated: usize,
        unavailable: usize,
        codes: BTreeSet<&'static str>,
    }

    let mut tallies: Vec<Tallies> = (0..def.checks.len()).map(|_| Tallies::default()).collect();
    let tolerances: Vec<Option<u128>> = def
        .checks
        .iter()
        .map(|check| match &check.tolerance {
            None => Ok(None),
            Some(val) => {
                let coeff = value_coefficient(val)?;
                if coeff < 0 {
                    return Err(ModelError::Definition);
                }
                Ok(Some(coeff as u128))
            }
        })
        .collect::<Result<_, ModelError>>()?;

    for bucket in buckets.values() {
        let cardinality_broken = def.inputs.iter().any(|(alias, spec)| {
            let count = bucket.counts.get(alias).copied().unwrap_or(0);
            match spec.cardinality {
                Cardinality::Any => false,
                Cardinality::AtLeastOne => count == 0,
                Cardinality::ExactlyOne => count != 1,
            }
        });
        let measure_values: BTreeMap<String, Result<Value, MeasureIssue>> = def
            .measures
            .iter()
            .map(|(name, spec)| (name.clone(), finalize_measure(name, spec, bucket)))
            .collect();

        for ((check, tally), tolerance) in def
            .checks
            .iter()
            .zip(tallies.iter_mut())
            .zip(tolerances.iter())
        {
            let left = eval_operand(&check.left, &def.fields, &measure_values);
            let right = eval_operand(&check.right, &def.fields, &measure_values);
            match (left, right) {
                (Err(MeasureIssue::Error(e)), _) | (_, Err(MeasureIssue::Error(e))) => {
                    tally.unavailable += 1;
                    tally.codes.insert(report::code(e));
                }
                _ if cardinality_broken => {
                    tally.violated += 1;
                    tally.cardinality_violated += 1;
                    tally.codes.insert("cardinality");
                }
                (Err(MeasureIssue::Absent), _) | (_, Err(MeasureIssue::Absent)) => {
                    tally.unavailable += 1;
                    tally.codes.insert("absent");
                }
                (Ok(l_val), Ok(r_val)) => {
                    let l = match value_coefficient(&l_val) {
                        Ok(v) => v,
                        Err(e) => {
                            tally.unavailable += 1;
                            tally.codes.insert(report::code(e));
                            continue;
                        }
                    };
                    let r = match value_coefficient(&r_val) {
                        Ok(v) => v,
                        Err(e) => {
                            tally.unavailable += 1;
                            tally.codes.insert(report::code(e));
                            continue;
                        }
                    };
                    if check.operator.accepts(l.cmp(&r)) {
                        tally.satisfied += 1;
                    } else if let Some(tol) = tolerance
                        && l.abs_diff(r) <= *tol
                    {
                        tally.within_tolerance += 1;
                    } else {
                        tally.violated += 1;
                    }
                }
            }
        }
    }

    Ok(def
        .checks
        .iter()
        .zip(tallies)
        .map(|(check, t)| GroupedCheckFinding {
            name: check.name.clone(),
            satisfied: t.satisfied.to_string(),
            within_tolerance: t.within_tolerance.to_string(),
            violated: t.violated.to_string(),
            cardinality_violated: t.cardinality_violated.to_string(),
            unavailable: t.unavailable.to_string(),
            codes: t.codes.into_iter().collect(),
        })
        .collect())
}

fn finalize_measure(
    name: &str,
    spec: &MeasureSpec,
    bucket: &GroupBucket,
) -> Result<Value, MeasureIssue> {
    let count = bucket.counts.get(spec.input()).copied().unwrap_or(0);
    if count == 0 {
        return match spec.empty() {
            EmptyBehavior::Absent => Err(MeasureIssue::Absent),
            EmptyBehavior::Zero => match spec.output_type() {
                FieldType::Int64 => Ok(Value::Int64("0".into())),
                FieldType::Numeric { scale } => arithmetic::fixed(0, scale)
                    .map(Value::Numeric)
                    .map_err(MeasureIssue::Error),
                _ => Err(MeasureIssue::Error(ModelError::Type)),
            },
        };
    }
    match bucket.accum.get(name) {
        Some(MeasureAccum::Count(n)) => {
            let count = i64::try_from(*n).map_err(|_| MeasureIssue::Error(ModelError::Overflow))?;
            Ok(Value::Int64(count.to_string()))
        }
        Some(MeasureAccum::Sum { scale, sum }) => {
            let coeff = (*sum).map_err(MeasureIssue::Error)?;
            arithmetic::fixed(coeff, *scale)
                .map(Value::Numeric)
                .map_err(MeasureIssue::Error)
        }
        None => Err(MeasureIssue::Absent),
    }
}

fn eval_operand(
    operand: &GroupOperand,
    fields: &BTreeMap<String, GroupExpr>,
    measures: &BTreeMap<String, Result<Value, MeasureIssue>>,
) -> Result<Value, MeasureIssue> {
    match operand {
        GroupOperand::Ref(name) => {
            if let Some(m) = measures.get(name) {
                return match m {
                    Ok(v) => Ok(v.clone()),
                    Err(MeasureIssue::Absent) => Err(MeasureIssue::Absent),
                    Err(MeasureIssue::Error(e)) => Err(MeasureIssue::Error(*e)),
                };
            }
            let expr = fields
                .get(name)
                .ok_or(MeasureIssue::Error(ModelError::Definition))?;
            eval_expr(expr, fields, measures)
        }
        GroupOperand::Expr(expr) => eval_expr(expr, fields, measures),
    }
}

fn eval_expr(
    expr: &GroupExpr,
    fields: &BTreeMap<String, GroupExpr>,
    measures: &BTreeMap<String, Result<Value, MeasureIssue>>,
) -> Result<Value, MeasureIssue> {
    match expr {
        GroupExpr::Literal { value } => Ok(value.clone()),
        GroupExpr::Add { left, right }
        | GroupExpr::Subtract { left, right }
        | GroupExpr::Multiply { left, right } => {
            let l = eval_operand(left, fields, measures);
            let r = eval_operand(right, fields, measures);
            let (lv, rv) = match (l, r) {
                (Err(MeasureIssue::Error(e)), _) | (_, Err(MeasureIssue::Error(e))) => {
                    return Err(MeasureIssue::Error(e));
                }
                (Err(MeasureIssue::Absent), _) | (_, Err(MeasureIssue::Absent)) => {
                    return Err(MeasureIssue::Absent);
                }
                (Ok(lv), Ok(rv)) => (lv, rv),
            };
            let op = match expr {
                GroupExpr::Add { .. } => Operation::Add,
                GroupExpr::Subtract { .. } => Operation::Subtract,
                GroupExpr::Multiply { .. } => Operation::Multiply,
                GroupExpr::Literal { .. } => unreachable!(),
            };
            arithmetic::calculate(op, lv, rv).map_err(MeasureIssue::Error)
        }
    }
}

fn value_coefficient(value: &Value) -> Result<i128, ModelError> {
    match value {
        Value::Int64(text) => text
            .parse::<i64>()
            .map(i128::from)
            .map_err(|_| ModelError::Type),
        Value::Numeric(dec) => arithmetic::coefficient(dec),
        _ => Err(ModelError::Type),
    }
}
