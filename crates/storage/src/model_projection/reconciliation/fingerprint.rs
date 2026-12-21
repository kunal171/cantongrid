//! Report fingerprints: SHA-256 in lowercase hex over a versioned JSON document,
//! like the model and query fingerprints.
use sha2::{Digest, Sha256};

fn hex(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Which source, network, generation and parties a report covered. Every value is already
/// known to an authorized caller; the hash only makes reports comparable. Party order is ignored.
pub(super) fn scope(source: &str, network: &str, generation: u64, parties: &[String]) -> String {
    let mut sorted = parties.to_vec();
    sorted.sort();
    let document = serde_json::json!([
        "cantongrid-reconciliation-scope-v1",
        source,
        network,
        generation.to_string(),
        sorted
    ]);
    hex(Sha256::digest(document.to_string().as_bytes()))
}

/// The evaluated inputs: each contract ID with its expected row, in contract order. Contract IDs
/// make it infeasible to reverse; no ledger position is hashed.
pub(super) struct Inputs(Sha256);
impl Inputs {
    pub fn new() -> Self {
        let mut digest = Sha256::new();
        digest.update(serde_json::json!(["cantongrid-reconciliation-inputs-v1"]).to_string());
        Self(digest)
    }
    /// One JSON line per input; JSON strings escape newlines, so lines can't run together.
    pub fn add(&mut self, contract: &str, row: &str) {
        self.0.update(b"\n");
        self.0
            .update(serde_json::json!([contract, row]).to_string());
    }
    pub fn finish(self) -> String {
        hex(self.0.finalize())
    }
}

#[cfg(test)]
mod tests;
