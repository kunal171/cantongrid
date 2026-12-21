use super::*;

fn scope() -> ScopeBinding {
    ScopeBinding::new("synthetic-source", 1).unwrap()
}

fn parties(names: &[&str]) -> Vec<PartyId> {
    names
        .iter()
        .map(|name| PartyId::new(*name).unwrap())
        .collect()
}

fn record(names: &[&str]) -> VisibilityPolicy {
    VisibilityPolicy::from_witnesses(scope(), parties(names)).unwrap()
}

fn caller(names: &[&str]) -> CallerGrants {
    CallerGrants::from_verified(scope(), parties(names))
}

#[test]
fn joint_record_is_visible_to_either_authorized_party() {
    let joint = record(&["A", "B"]);
    for allowed in [&["A"][..], &["B"][..], &["A", "B"][..]] {
        assert!(joint.allows(&caller(allowed)));
    }
    assert!(!joint.allows(&caller(&[])));
    assert!(!joint.allows(&caller(&["C"])));
}

#[test]
fn independent_records_require_all_input_dependencies() {
    let combined = VisibilityPolicy::join(&[record(&["A"]), record(&["B"])]).unwrap();
    assert!(!combined.allows(&caller(&["A"])));
    assert!(!combined.allows(&caller(&["B"])));
    assert!(combined.allows(&caller(&["A", "B"])));
}

#[test]
fn nested_derivations_preserve_conjunctions_and_deduplicate_identical_clauses() {
    let first = VisibilityPolicy::join(&[record(&["A"]), record(&["B"])]).unwrap();
    let nested = VisibilityPolicy::join(&[first.clone(), record(&["A"])]).unwrap();
    assert_eq!(nested, first);
    assert!(!nested.allows(&caller(&["A"])));
    assert!(nested.allows(&caller(&["A", "B"])));
}

#[test]
fn empty_evidence_cannot_become_public_access() {
    assert_eq!(
        VisibilityPolicy::from_witnesses(scope(), []),
        Err(PolicyError::MissingEvidence)
    );
    assert_eq!(
        VisibilityPolicy::join(&[]),
        Err(PolicyError::MissingEvidence)
    );
}

#[test]
fn source_and_generation_mismatches_deny_reads_and_joins() {
    let original = record(&["A"]);
    for different in [
        ScopeBinding::new("other-source", 1).unwrap(),
        ScopeBinding::new("synthetic-source", 2).unwrap(),
    ] {
        assert!(!original.allows(&CallerGrants::from_verified(
            different.clone(),
            parties(&["A"])
        )));
        let foreign = VisibilityPolicy::from_witnesses(different, parties(&["A"])).unwrap();
        assert_eq!(
            VisibilityPolicy::join(&[original.clone(), foreign]),
            Err(PolicyError::ScopeMismatch)
        );
    }
}

#[test]
fn identity_is_opaque_validated_and_redacted() {
    assert!(PartyId::new("").is_err());
    assert!(PartyId::new("A\nB").is_err());
    assert!(ScopeBinding::new("", 1).is_err());
    let identity = PartyId::new("private-party").unwrap();
    assert_eq!(identity.as_str(), "private-party");
    assert!(!format!("{identity:?}").contains("private-party"));
    assert!(
        !format!("{:?}", ScopeBinding::new("private-source", 1).unwrap())
            .contains("private-source")
    );
}
