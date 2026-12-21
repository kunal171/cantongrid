//! Versioned application declarations are semantic policies, never source ancestry proofs.
use crate::{FieldType, Model, ModelError, definition::identifier};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One outgoing equality policy. Keys are selected projected fields, not SQL or executable code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relationship {
    pub name: String,
    pub revision: u32,
    pub source_field: String,
    pub target: RelationshipTarget,
    /// Visible fanout only; hidden matches must not change query success or public counts.
    pub max_targets: u32,
    /// Joined values require explicit opt-in; absence preserves M3 fingerprints and API behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<crate::JoinProjection>,
}

/// Exact target revision within the source binding's namespace and physical stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipTarget {
    pub model: String,
    pub revision: u32,
    pub field: String,
}

/// Check local declarations without requiring unrelated targets to be in this catalog upload.
pub(crate) fn validate(model: &Model) -> Result<(), ModelError> {
    if model.relationships.len() > 8 {
        return Err(ModelError::Limit);
    }
    let mut names = BTreeSet::new();
    for link in &model.relationships {
        if !identifier(&link.name)
            || !names.insert(&link.name)
            || link.revision == 0
            || !identifier(&link.target.model)
            || !identifier(&link.target.field)
            || link.target.revision == 0
            || !(1..=100).contains(&link.max_targets)
        {
            return Err(ModelError::Definition);
        }
        key_type(model, &link.source_field)?;
        if let Some(join) = &link.join {
            join.validate_source(model)?;
        }
    }
    Ok(())
}

/// Keys retain exact native types: Numeric scale 2 never silently equals scale 3 or Text.
fn key_type(model: &Model, field: &str) -> Result<FieldType, ModelError> {
    let kind = model
        .fields
        .get(field)
        .ok_or(ModelError::Definition)?
        .output_type()?;
    if matches!(
        kind,
        FieldType::Text | FieldType::Party | FieldType::Int64 | FieldType::Numeric { .. }
    ) {
        Ok(kind)
    } else {
        Err(ModelError::Type)
    }
}

impl Model {
    /// Resolve a locally validated named declaration, never one supplied by an API caller.
    pub fn relationship(&self, name: &str) -> Result<&Relationship, ModelError> {
        self.validate()?;
        self.relationships
            .iter()
            .find(|r| r.name == name)
            .ok_or(ModelError::Definition)
    }

    /// Validate target identity and exact key types again when resolving active bindings.
    pub fn validate_relationship(&self, name: &str, target: &Model) -> Result<(), ModelError> {
        let link = self.relationship(name)?;
        target.validate()?;
        if target.name != link.target.model
            || target.revision != link.target.revision
            || key_type(self, &link.source_field)? != key_type(target, &link.target.field)?
        {
            return Err(ModelError::Type);
        }
        if let Some(join) = &link.join {
            join.validate_target(target)?;
        }
        Ok(())
    }

    /// A separate generated field domain keeps declared links distinct from row and aggregate roots.
    pub fn relationship_api_name(&self, name: &str) -> Result<String, ModelError> {
        self.relationship(name)?;
        Ok(format!("{}_relationship_{}", self.api_name()?, name))
    }
}

impl Relationship {
    /// Public provenance vocabulary shared by generated SDL and the runtime schema.
    pub const OUTPUT_FIELDS: &[&str] = &[
        "sourceContractId",
        "targetContractId",
        "relationship",
        "declaration",
        "declarationRevision",
        "sourceModelRevision",
        "targetModelRevision",
        "sourceFingerprint",
        "targetFingerprint",
        "coverage",
    ];
}

#[cfg(test)]
mod tests;
