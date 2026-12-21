use super::*;
#[test]
fn transaction_budget_preserves_same_offset_ties_without_blocking_an_earlier_small_transaction() {
    assert_eq!(
        transaction_target(&[10; 32], &[10; 33], &[]),
        Err(InspectError::Limit)
    );
    assert_eq!(transaction_target(&[10; 32], &[10; 32], &[]), Ok(Some(10)));
    assert_eq!(transaction_target(&[9], &[10; 65], &[]), Ok(Some(9)));
    assert_eq!(transaction_target(&[], &[], &[]), Ok(None));
}
/// Reject wider/narrower leases before even opening SQL, not just at destination commit.
#[test]
fn source_lease_must_match_the_exact_selected_party_set() {
    use cantongrid_core::{authorization::MAX_SOURCE_LEASE, config::SourceContext};
    use std::time::Duration;
    let party = |name: &str| PartyId::new(name).unwrap();
    let plan = Plan::pqs(
        SourceContext::new("scope-check".into(), "synthetic".into(), 1).unwrap(),
        [party("A"), party("B")].into(),
        [TemplateId {
            package_id: "0".repeat(64),
            module: "Example".into(),
            entity: "Record".into(),
        }]
        .into(),
    )
    .unwrap()
    .with_source_binding("a".repeat(64));
    for names in [vec!["A"], vec!["A", "B", "C"], vec!["C"]] {
        let lease = SourceLease::from_verified(
            plan.context().binding(),
            names.into_iter().map(party),
            Instant::now(),
            MAX_SOURCE_LEASE,
            Instant::now() + Duration::from_secs(10),
        )
        .unwrap();
        assert!(matches!(
            page_env("CANTONGRID_UNUSED_AUDIT_SOURCE", &plan, &lease, None, 1),
            Err(InspectError::Authorization)
        ));
    }
}

#[test]
fn cursor_keeps_same_offset_ties_and_fails_on_pruning_or_regression() {
    let c = Cursor {
        snapshot: false,
        boundary: 10,
        through: 20,
        offset: 15,
        pk: 42,
    };
    assert!(validate_cursor(&c, 0, 20, None).is_ok());
    assert!(validate_cursor(&c, 11, 20, None).is_err());
    assert!(validate_cursor(&c, 0, 19, None).is_err());
    assert!(validate_cursor(&c, 0, 20, Some(10)).is_err());
    let decoded: Cursor = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!((decoded.offset, decoded.pk), (15, 42));
}

#[test]
fn atomic_budget_covers_creation_provenance_even_without_lifecycle_rows() {
    assert_eq!(transaction_target(&[], &[12; 32], &[12; 32]), Ok(Some(12)));
    assert_eq!(
        transaction_target(&[], &[12; 32], &[12; 33]),
        Err(InspectError::Limit)
    );
    assert_eq!(
        transaction_target(&[11], &[12; 32], &[12; 33]),
        Ok(Some(11))
    );
    assert_eq!(
        transaction_target(&[], &[], &[0, 12]),
        Err(InspectError::Bounds)
    );
}

#[test]
fn wrong_reader_profiles_and_out_of_range_pages_fail_before_connecting() {
    use cantongrid_core::{authorization::MAX_SOURCE_LEASE, config::SourceContext};
    let plain = Plan::pqs(
        SourceContext::new("reader-profile".into(), "synthetic".into(), 1).unwrap(),
        [PartyId::new("A").unwrap()].into(),
        [TemplateId {
            package_id: "0".repeat(64),
            module: "Demo".into(),
            entity: "T".into(),
        }]
        .into(),
    )
    .unwrap();
    let exercises = plain.clone().with_exercises().unwrap();
    let lineage = exercises.clone().with_lineage().unwrap();
    let now = Instant::now();
    let lease = SourceLease::from_verified(
        plain.context().binding(),
        plain.source_parties().cloned(),
        now,
        MAX_SOURCE_LEASE,
        now + MAX_SOURCE_LEASE,
    )
    .unwrap();
    // An invalid credential reference would give Configuration if any probe opened SQL.
    let variable = "invalid";
    for limit in [0, 65, usize::MAX] {
        assert!(matches!(
            page_env(variable, &plain, &lease, None, limit),
            Err(InspectError::Bounds)
        ));
        assert!(matches!(
            exercise_page_env(variable, &exercises, &lease, None, limit),
            Err(InspectError::Bounds)
        ));
        assert!(matches!(
            lineage_page_env(variable, &lineage, &lease, None, limit),
            Err(InspectError::Bounds)
        ));
    }
    assert!(matches!(
        page_env(variable, &lineage, &lease, None, 1),
        Err(InspectError::Bounds)
    ));
    assert!(matches!(
        exercise_page_env(variable, &plain, &lease, None, 1),
        Err(InspectError::Bounds)
    ));
    assert!(matches!(
        exercise_page_env(variable, &lineage, &lease, None, 1),
        Err(InspectError::Bounds)
    ));
    assert!(matches!(
        lineage_page_env(variable, &exercises, &lease, None, 1),
        Err(InspectError::Bounds)
    ));
}
