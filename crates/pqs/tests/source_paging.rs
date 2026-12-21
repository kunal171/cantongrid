//! The real reader and SQL run against a synthetic schema-041 fixture under a restricted role.
#[path = "source_paging/tree.rs"]
mod tree;

use cantongrid_core::{
    authorization::{MAX_SOURCE_LEASE, SourceLease},
    config::{Plan, SourceContext, TemplateId},
    lifecycle::Action,
    value::Value,
    visibility::PartyId,
};
use cantongrid_pqs::{Cursor, InspectError, bounds_env, inspect_env, page_env};
use std::time::Instant;

const SOURCE: &str = "CANTONGRID_TEST_PQS_FIXTURE_URL";

fn source(template: &str) -> (Plan, SourceLease) {
    let plan = Plan::pqs(
        SourceContext::new("schema041-fixture".into(), "synthetic".into(), 1).unwrap(),
        [PartyId::new("A").unwrap()].into(),
        [TemplateId {
            package_id: "a".repeat(64),
            module: "Demo".into(),
            entity: template.into(),
        }]
        .into(),
    )
    .unwrap();
    let now = Instant::now();
    let lease = SourceLease::from_verified(
        plan.context().binding(),
        plan.source_parties().cloned(),
        now,
        MAX_SOURCE_LEASE,
        now + MAX_SOURCE_LEASE,
    )
    .unwrap();
    (plan, lease)
}

fn position(snapshot: bool, boundary: i64, pk: i64) -> String {
    serde_json::to_string(&Cursor {
        snapshot,
        boundary,
        through: boundary,
        offset: boundary,
        pk,
    })
    .unwrap()
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn snapshot_and_forward_pages_keep_party_scope_same_offset_ties_and_exact_payloads() {
    let (plan, lease) = source("T");
    let mut cursor = position(true, 10, 0);
    for (contract, offset, snapshot) in [
        ("old", 2, true),
        ("second", 3, true),
        ("tie-a", 12, false),
        ("tie-b", 12, false),
        ("old", 15, false),
    ] {
        let first = page_env(SOURCE, &plan, &lease, Some(&cursor), 1)
            .unwrap()
            .unwrap();
        let retry = page_env(SOURCE, &plan, &lease, Some(&cursor), 1)
            .unwrap()
            .unwrap();
        assert_eq!(first.position, retry.position);
        assert_eq!(first.events.len(), 1);
        assert_eq!(first.events[0].id, retry.events[0].id);
        let event = &first.events[0];
        assert_eq!(event.contract, contract);
        let origin = event.origin.as_ref().unwrap();
        assert_eq!(
            (origin.offset, origin.snapshot_observation),
            (offset, snapshot)
        );
        if offset == 15 {
            assert!(matches!(event.action, Action::ArchiveByPriorContract));
            assert!(event.witnesses.is_empty());
        } else {
            let Action::Create(Value::RawJson(payload)) = &event.action else {
                panic!("expected an exact source create");
            };
            let payload: serde_json::Value = serde_json::from_str(payload).unwrap();
            assert_eq!(payload["sequence"], "9007199254740993");
            assert!(event.witnesses.contains(&PartyId::new("A").unwrap()));
        }
        cursor = first.position;
    }
    let complete: Cursor = serde_json::from_str(&cursor).unwrap();
    assert_eq!(
        (complete.boundary, complete.through, complete.pk),
        (20, 20, i64::MAX)
    );
    assert!(
        page_env(SOURCE, &plan, &lease, Some(&cursor), 1)
            .unwrap()
            .is_none()
    );
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn oversized_payloads_and_archive_witness_mismatches_never_acknowledge_progress() {
    for (template, expected) in [
        ("Oversized", InspectError::Limit),
        ("UnsafeArchive", InspectError::Bounds),
    ] {
        let (plan, lease) = source(template);
        let resume = position(false, 10, i64::MAX);
        for _ in 0..2 {
            assert_eq!(
                page_env(SOURCE, &plan, &lease, Some(&resume), 1).err(),
                Some(expected),
                "{template}"
            );
        }
    }
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn qualified_reader_can_observe_bounds_but_neither_inspection_nor_snapshot_claims_complete_history()
{
    let (plan, lease) = source("T");
    let bounds = bounds_env(SOURCE, &plan, &lease).unwrap();
    assert_eq!(
        bounds,
        serde_json::json!({
            "schema":"041","oldest":"1","latest":"20","pruned":null,"historyComplete":false
        })
    );
    let observation = inspect_env(SOURCE).unwrap();
    assert!(observation.coverage.snapshot_available);
    assert!(!observation.history_completeness_verified);
    assert!(!observation.private_lifecycle_ingestion_enabled);
    let first = page_env(SOURCE, &plan, &lease, None, 64).unwrap().unwrap();
    assert_eq!(
        first
            .events
            .iter()
            .map(|event| event.contract.as_str())
            .collect::<Vec<_>>(),
        ["second", "tie-a", "tie-b"]
    );
    assert!(
        first
            .events
            .iter()
            .all(|event| event.origin.as_ref().unwrap().snapshot_observation)
    );
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn retained_window_distinguishes_set_drift_from_missing_or_unavailable_offsets() {
    use cantongrid_pqs::reconcile_env;

    let consistent = reconcile_env(SOURCE, 2, Some(5)).unwrap();
    assert_eq!((consistent.after_offset, consistent.through_offset), (2, 5));
    assert!(consistent.created_rows > 0);
    assert_eq!(
        consistent.observed_active_rows,
        consistent.baseline_rows + consistent.created_rows
    );
    assert!(consistent.retained_interval_consistent);
    assert!(!consistent.concurrent_handoff_verified);

    // The fixture's ending active inventory contains an extra divulged-only row which the
    // forward create set omits. The report records a count and leaves the interval unverified.
    let inconsistent = reconcile_env(SOURCE, 10, None).unwrap();
    assert_eq!(inconsistent.through_offset, 20);
    assert_eq!(
        (inconsistent.missing_rows, inconsistent.unexpected_rows),
        (0, 1)
    );
    assert!(!inconsistent.retained_interval_consistent);
    assert_eq!(inconsistent.coverage, "retained_interval_only");

    assert_eq!(
        reconcile_env(SOURCE, 0, Some(5)).unwrap_err(),
        InspectError::Gap
    );
    assert_eq!(
        reconcile_env(SOURCE, 10, Some(21)).unwrap_err(),
        InspectError::Bounds
    );
}
