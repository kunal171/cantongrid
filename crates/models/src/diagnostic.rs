//! Sanitized evaluation summaries contain identities and finite codes, never payloads or field paths.
use crate::{Model, ModelError};
use serde::Serialize;

/// A local evaluator finding, not proof that an indexed projection or ledger transaction succeeded.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDiagnostic {
    pub model: String,
    pub revision: String,
    pub fingerprint: String,
    pub status: &'static str,
    pub error_code: Option<&'static str>,
}

impl Model {
    /// Reuse the exact bounded evaluator and discard all values before constructing public evidence.
    pub fn diagnose(&self, payload: &str) -> Result<ModelDiagnostic, ModelError> {
        let fingerprint = self.fingerprint()?;
        let (status, error_code) = match self.evaluate(payload) {
            Ok(Some(_)) => ("matched", None),
            Ok(None) => ("filtered", None),
            Err(error) => (
                "invalid",
                Some(match error {
                    ModelError::Document => "document",
                    ModelError::Definition => "definition",
                    ModelError::Type => "type",
                    ModelError::Path => "path",
                    ModelError::Missing => "missing",
                    ModelError::Overflow => "overflow",
                    ModelError::Limit => "limit",
                    ModelError::Query => "query",
                }),
            ),
        };
        Ok(ModelDiagnostic {
            model: self.name.clone(),
            revision: self.revision.to_string(),
            fingerprint,
            status,
            error_code,
        })
    }
}

impl ModelDiagnostic {
    /// Common generated output vocabulary for canonical/model identity and sanitized findings.
    pub const OUTPUT_FIELDS: &[&str] = &[
        "model",
        "revision",
        "fingerprint",
        "status",
        "contractId",
        "namespace",
        "projection",
        "coverage",
    ];
}
impl Model {
    /// Diagnostic roots have a separate operation domain from ordinary model queries.
    pub fn diagnostic_api_name(&self) -> Result<String, ModelError> {
        Ok(format!("{}_diagnostic", self.api_name()?))
    }
}

#[cfg(test)]
mod tests;
