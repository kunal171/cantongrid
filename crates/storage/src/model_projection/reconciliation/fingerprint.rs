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
mod tests {
    use super::*;

    fn parties(names: &[&str]) -> Vec<String> {
        names.iter().map(|p| p.to_string()).collect()
    }
    fn inputs(rows: &[(&str, &str)]) -> String {
        let mut digest = Inputs::new();
        for (contract, row) in rows {
            digest.add(contract, row);
        }
        digest.finish()
    }

    #[test]
    fn scope_changes_with_each_part_and_ignores_party_order() {
        let base = scope("pqs", "devnet", 1, &parties(&["A", "B"]));
        assert_eq!(base.len(), 64, "a SHA-256 in hex is 64 characters");
        assert_eq!(
            scope("pqs", "devnet", 1, &parties(&["B", "A"])),
            base,
            "the same parties in another order are the same scope"
        );
        for (changed, what) in [
            (scope("pqs", "devnet", 1, &parties(&["A"])), "fewer parties"),
            (
                scope("pqs", "devnet", 1, &parties(&["A", "B", "C"])),
                "more parties",
            ),
            (
                scope("pqs", "devnet", 2, &parties(&["A", "B"])),
                "a new generation",
            ),
            (
                scope("pqs", "mainnet", 1, &parties(&["A", "B"])),
                "another network",
            ),
            (
                scope("other", "devnet", 1, &parties(&["A", "B"])),
                "another source",
            ),
        ] {
            assert_ne!(changed, base, "{what} must change the scope fingerprint");
        }
    }

    #[test]
    fn inputs_change_with_any_contract_or_value() {
        let base = inputs(&[("c1", r#"{"free":"0.1"}"#), ("c2", r#"{"free":"0.2"}"#)]);
        assert_eq!(
            inputs(&[("c1", r#"{"free":"0.1"}"#), ("c2", r#"{"free":"0.2"}"#)]),
            base,
            "the same inputs give the same fingerprint"
        );
        for (changed, what) in [
            (
                inputs(&[("c1", r#"{"free":"0.1"}"#), ("c2", r#"{"free":"0.3"}"#)]),
                "a changed value",
            ),
            (
                inputs(&[("c1", r#"{"free":"0.1"}"#), ("c3", r#"{"free":"0.2"}"#)]),
                "a different contract",
            ),
            (inputs(&[("c1", r#"{"free":"0.1"}"#)]), "a missing contract"),
            (inputs(&[]), "no contracts"),
        ] {
            assert_ne!(changed, base, "{what} must change the input fingerprint");
        }
        assert_ne!(
            inputs(&[("ab", "c")]),
            inputs(&[("a", "bc")]),
            "moving characters between a contract ID and its row must change the fingerprint"
        );
    }
}
