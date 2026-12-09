//! Check projected field compatibility without consulting an installed or active database binding.
use super::{
    Policy, PolicyIdentity,
    definition::PolicyDefinition,
    grouped::{GroupedDefinition, MeasureSpec, UnitSpec},
};
use crate::{Catalog, Expression, FieldType, Model, ModelError};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Configured immutable model identity, not evidence of installation, activation or source selection.
#[derive(Debug, Serialize)]
struct ModelIdentity {
    namespace: String,
    name: String,
    revision: String,
    fingerprint: String,
}

/// Read-only schema diagnostic. Private fields and no Deserialize prevent supplied authorization claims.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreflight {
    format_version: u32,
    policy: PolicyIdentity,
    model: ModelIdentity,
    fingerprint: String,
    referenced_fields: usize,
    status: &'static str,
    source_access: &'static str,
    active_binding_checked: bool,
}

impl ModelPreflight {
    /// Bind a schema diagnostic to both definitions; this identity conveys no source authority.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

impl Policy {
    /// Resolve each policy leaf against projected output types, never the model's raw payload paths.
    /// Example: a model's amount may come from balances.amount; the policy still reads only amount.
    pub fn preflight_model(
        &self,
        namespace: &str,
        model: &Model,
    ) -> Result<ModelPreflight, ModelError> {
        let PolicyDefinition::V1(definition) = &self.definition else {
            return Err(ModelError::Definition);
        };
        validate_namespace(namespace)?;
        // Public Models can be changed by their owners: fingerprint() validates the complete model.
        let fingerprint = model.fingerprint()?;
        let types = model
            .fields
            .iter()
            .map(|(name, expression)| Ok((name.as_str(), expression.output_type()?)))
            .collect::<Result<BTreeMap<_, _>, ModelError>>()?;
        let mut referenced = BTreeSet::new();
        let dependencies = definition
            .fields
            .iter()
            .map(|(name, expression)| Ok((name, references(expression, &types, &mut referenced)?)))
            .collect::<Result<BTreeMap<_, _>, ModelError>>()?;
        // An unused source expression must not disguise a constant-only check as model-dependent.
        if definition
            .checks
            .iter()
            .any(|check| !dependencies[&check.left] && !dependencies[&check.right])
        {
            return Err(ModelError::Definition);
        }
        let policy = PolicyIdentity {
            name: self.name().into(),
            revision: self.revision().to_string(),
            fingerprint: self.fingerprint().into(),
        };
        let model = ModelIdentity {
            namespace: namespace.into(),
            name: model.name.clone(),
            revision: model.revision.to_string(),
            fingerprint,
        };
        // Both immutable definitions and the namespace matter; catalog order does not.
        let canonical =
            serde_json::to_vec(&(1_u32, &policy, &model)).map_err(|_| ModelError::Document)?;
        let mut digest = Sha256::new();
        digest.update(b"cantongrid:reconciliation:model-preflight:v1\0");
        digest.update(canonical);
        Ok(ModelPreflight {
            format_version: 1,
            policy,
            model,
            fingerprint: digest
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            referenced_fields: referenced.len(),
            status: "schema_compatible",
            source_access: "not_performed",
            active_binding_checked: false,
        })
    }
}

/// Offline schema diagnostic binding one version-2 policy to its exact catalog selections.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedModelPreflight {
    format_version: u32,
    policy: PolicyIdentity,
    models: BTreeMap<String, ModelIdentity>,
    fingerprint: String,
    referenced_fields: BTreeMap<String, usize>,
    status: &'static str,
    source_access: &'static str,
    active_binding_checked: bool,
}

impl GroupedModelPreflight {
    /// Identify the declared policy and selected model definitions, including their filters.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

impl Policy {
    /// Check each declared alias against an explicit operator selection in a validated catalog.
    /// Group positions must resolve to the same required types, even when column names differ.
    pub fn preflight_grouped_models(
        &self,
        namespace: &str,
        catalog: &Catalog,
        bindings: &BTreeMap<String, String>,
    ) -> Result<GroupedModelPreflight, ModelError> {
        let PolicyDefinition::V2(definition) = &self.definition else {
            return Err(ModelError::Definition);
        };
        validate_namespace(namespace)?;
        if bindings.len() != definition.inputs.len() {
            return Err(ModelError::Definition);
        }

        let mut templates = BTreeSet::new();
        let mut group_types = None;
        let mut models = BTreeMap::new();
        let mut referenced_fields = BTreeMap::new();
        for (alias, input) in &definition.inputs {
            // The operator binds a catalog entry. A policy cannot redirect it to another model.
            if bindings.get(alias) != Some(&input.model) {
                return Err(ModelError::Definition);
            }
            let model = catalog
                .models()
                .iter()
                .find(|model| model.name == input.model)
                .ok_or(ModelError::Missing)?;
            // Two filtered models over the same template could count the same contract twice.
            if !templates.insert(&model.template) {
                return Err(ModelError::Definition);
            }

            let (mapped_types, field_count) = grouped_fields(definition, alias, model)?;
            match &group_types {
                Some(expected) if expected != &mapped_types => return Err(ModelError::Type),
                None => group_types = Some(mapped_types),
                Some(_) => {}
            }
            models.insert(
                alias.clone(),
                ModelIdentity {
                    namespace: namespace.into(),
                    name: model.name.clone(),
                    revision: model.revision.to_string(),
                    fingerprint: model.fingerprint()?,
                },
            );
            referenced_fields.insert(alias.clone(), field_count);
        }

        let policy = PolicyIdentity {
            name: self.name().into(),
            revision: self.revision().to_string(),
            fingerprint: self.fingerprint().into(),
        };
        // Hash only the selected definitions, in alias order. Unrelated catalog entries are immaterial.
        let canonical =
            serde_json::to_vec(&(2_u32, &policy, &models)).map_err(|_| ModelError::Document)?;
        let mut digest = Sha256::new();
        digest.update(b"cantongrid:reconciliation:model-preflight:v2\0");
        digest.update(canonical);
        Ok(GroupedModelPreflight {
            format_version: 2,
            policy,
            models,
            fingerprint: digest
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            referenced_fields,
            status: "schema_compatible",
            source_access: "not_performed",
            active_binding_checked: false,
        })
    }
}

/// Check required projected fields, exact numeric scales, and the text/party requirement for unit keys.
fn grouped_fields(
    definition: &GroupedDefinition,
    alias: &str,
    model: &Model,
) -> Result<(Vec<FieldType>, usize), ModelError> {
    let keys = &definition.group.map[alias];
    let mut referenced = keys.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let key_types = keys
        .iter()
        .zip(&definition.group.fields)
        .map(|(key, slot)| {
            let kind = projected_type(model, key)?;
            let unit_key = definition.measures.values().any(
                |measure| matches!(measure.unit(), UnitSpec::Group(unit) if unit.group == *slot),
            );
            if unit_key && !matches!(kind, FieldType::Text | FieldType::Party) {
                return Err(ModelError::Type);
            }
            Ok(kind)
        })
        .collect::<Result<Vec<_>, ModelError>>()?;

    for measure in definition.measures.values() {
        if let MeasureSpec::Sum {
            input,
            field,
            value_type,
            ..
        } = measure
            && input == alias
        {
            if projected_type(model, field)? != *value_type {
                return Err(ModelError::Type);
            }
            referenced.insert(field);
        }
    }
    Ok((key_types, referenced.len()))
}

/// Optional projected values cannot be used as group keys or summed as required inputs.
fn projected_type(model: &Model, field: &str) -> Result<FieldType, ModelError> {
    let kind = model
        .fields
        .get(field)
        .ok_or(ModelError::Missing)?
        .output_type()?;
    if matches!(kind, FieldType::Optional { .. }) {
        return Err(ModelError::Type);
    }
    Ok(kind)
}

/// Match registry namespace syntax, including hyphens and its 64-byte bound.
fn validate_namespace(namespace: &str) -> Result<(), ModelError> {
    if namespace.is_empty()
        || namespace.len() > 64
        || !namespace.as_bytes()[0].is_ascii_alphabetic()
        || !namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ModelError::Definition);
    }
    Ok(())
}

/// Walk an already bounded policy tree, checking every leaf even in currently unused expressions.
fn references<'a>(
    expression: &'a Expression,
    types: &BTreeMap<&str, FieldType>,
    referenced: &mut BTreeSet<&'a str>,
) -> Result<bool, ModelError> {
    match expression {
        Expression::Field { path, value_type } => {
            let [name] = path.as_slice() else {
                return Err(ModelError::Path);
            };
            let kind = types.get(name.as_str()).ok_or(ModelError::Missing)?;
            if kind != value_type {
                return Err(ModelError::Type);
            }
            referenced.insert(name);
            Ok(true)
        }
        Expression::Literal { .. } => Ok(false),
        Expression::Add { left, right }
        | Expression::Subtract { left, right }
        | Expression::Multiply { left, right } => {
            let left = references(left, types, referenced)?;
            let right = references(right, types, referenced)?;
            Ok(left || right)
        }
    }
}
