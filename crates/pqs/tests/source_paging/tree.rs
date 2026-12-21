//! Run receipt and lineage controls through the schema-041 SQL and the restricted source reader.
use super::{SOURCE, position, source};
use cantongrid_core::{lifecycle::Action, lineage::prove};
use cantongrid_pqs::{Cursor, InspectError, exercise_page_env, lineage_page_env};

/// Atomic deliveries acknowledge the whole offset, regardless of the requested page size.
fn assert_boundary(position: &str, offset: i64) {
    let cursor: Cursor = serde_json::from_str(position).unwrap();
    assert!(!cursor.snapshot);
    assert_eq!(
        (cursor.boundary, cursor.through, cursor.offset, cursor.pk),
        (offset, offset, offset, i64::MAX)
    );
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn receipt_retry_preserves_exact_payloads_and_same_transaction_effects() {
    let (plan, lease) = source("Tree");
    let plan = plan.with_exercises().unwrap();
    let start = position(true, 10, 0);
    let snapshot = exercise_page_env(SOURCE, &plan, &lease, Some(&start), 1)
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.batch.events.len(), 1);
    assert_eq!(snapshot.batch.events[0].contract, "tree-parent");
    assert!(snapshot.exercises.is_empty());
    assert_boundary(&snapshot.batch.position, 10);

    let read = || {
        exercise_page_env(SOURCE, &plan, &lease, Some(&snapshot.batch.position), 1)
            .unwrap()
            .unwrap()
    };
    let first = read();
    let retry = read();
    assert_boundary(&first.batch.position, 12);
    assert_eq!(first.batch.position, retry.batch.position);
    assert_eq!(first.exercises, retry.exercises);
    let effect_ids = |page: &cantongrid_core::exercise::ExercisePage| {
        page.batch
            .events
            .iter()
            .map(|event| event.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(effect_ids(&first), effect_ids(&retry));
    assert_eq!(first.batch.events.len(), 2);
    assert_eq!(first.batch.events[0].contract, "visible-child");
    assert_eq!(first.batch.events[1].contract, "tree-parent");
    assert!(matches!(
        first.batch.events[1].action,
        Action::ArchiveByPriorContract
    ));

    let [receipt] = first.exercises.as_slice() else {
        panic!("expected exactly one scoped exercise");
    };
    assert_eq!(
        (
            receipt.offset,
            receipt.node_id,
            receipt.last_descendant_node_id
        ),
        (12, 0, 2)
    );
    assert_eq!(&receipt.transaction_id, "tree-complete");
    assert_eq!(&receipt.choice, "Split");
    assert!(receipt.consuming);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&receipt.argument).unwrap()["amount"],
        "12345678901234567890.0000000001"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&receipt.result).unwrap()["sequence"],
        "9007199254740993"
    );
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn complete_lineage_preserves_divulged_evidence_without_materializing_its_contract() {
    let (plan, lease) = source("Tree");
    let plan = plan.with_exercises().unwrap().with_lineage().unwrap();
    let resume = position(false, 10, i64::MAX);
    let page = lineage_page_env(SOURCE, &plan, &lease, Some(&resume), 1)
        .unwrap()
        .unwrap();
    assert_boundary(&page.delivery.batch.position, 12);
    assert_eq!(page.creations.len(), 2);
    assert_eq!(page.creations[0].contract, "visible-child");
    assert!(!page.creations[0].divulged_only);
    assert_eq!(page.creations[1].contract, "divulged-child");
    assert!(page.creations[1].divulged_only);
    assert_eq!(
        page.delivery
            .batch
            .events
            .iter()
            .map(|event| event.contract.as_str())
            .collect::<Vec<_>>(),
        ["visible-child", "tree-parent"]
    );

    let edges = prove(&plan, &page).unwrap();
    assert_eq!(edges.len(), 2);
    for (edge, child) in edges.iter().zip(["visible-child", "divulged-child"]) {
        assert_eq!(edge.parent_contract, "tree-parent");
        assert_eq!(edge.child_contract, child);
        assert_eq!(
            edge.visibility_clauses,
            [
                ["A".to_owned()].into(),
                ["A".to_owned(), "B".to_owned()].into()
            ]
            .into()
        );
    }
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn hidden_nodes_produce_no_edge_and_independent_transactions_advance_in_order() {
    let (plan, lease) = source("Tree");
    let plan = plan.with_exercises().unwrap().with_lineage().unwrap();
    let mut resume = position(false, 12, i64::MAX);
    for (boundary, receipts, creations, events) in
        [(13, 1, 1, 1), (16, 1, 0, 0), (17, 0, 1, 1), (20, 0, 0, 0)]
    {
        let page = lineage_page_env(SOURCE, &plan, &lease, Some(&resume), 1)
            .unwrap()
            .unwrap();
        assert_boundary(&page.delivery.batch.position, boundary);
        assert_eq!(page.delivery.exercises.len(), receipts);
        assert_eq!(page.creations.len(), creations);
        assert_eq!(page.delivery.batch.events.len(), events);
        assert!(prove(&plan, &page).unwrap().is_empty());
        if boundary == 13 {
            assert_eq!(page.delivery.exercises[0].node_id, 0);
            assert_eq!(page.creations[0].node_id, 2);
        }
        if boundary == 16 {
            assert_eq!(page.delivery.exercises[0].last_descendant_node_id, -1);
        }
        resume = page.delivery.batch.position;
    }
    assert!(
        lineage_page_env(SOURCE, &plan, &lease, Some(&resume), 1)
            .unwrap()
            .is_none()
    );
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn invalid_receipt_evidence_fails_before_a_checkpoint_can_be_returned() {
    let resume = position(false, 10, i64::MAX);
    for template in [
        "UnknownExercise",
        "RedactedExercise",
        "IndirectChoice",
        "WrongExerciseOffset",
        "MissingTransaction",
        "DuplicateControllers",
    ] {
        let (plan, lease) = source(template);
        let plan = plan.with_exercises().unwrap();
        assert_eq!(
            exercise_page_env(SOURCE, &plan, &lease, Some(&resume), 64).err(),
            Some(InspectError::Bounds),
            "{template}"
        );
    }
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn receipt_field_node_and_aggregate_byte_limits_reject_the_entire_transaction() {
    let resume = position(false, 10, i64::MAX);
    for template in ["BigArgument", "BigResult", "NodeBudget", "ByteBudget"] {
        let (plan, lease) = source(template);
        let plan = plan.with_exercises().unwrap();
        assert_eq!(
            exercise_page_env(SOURCE, &plan, &lease, Some(&resume), 1).err(),
            Some(InspectError::Limit),
            "{template}"
        );
    }
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn contradictory_creation_or_subtree_evidence_cannot_advance_lineage() {
    let resume = position(false, 10, i64::MAX);
    for template in [
        "UnknownCreation",
        "WrongCreationOffset",
        "DuplicateCreationWitness",
        "MixedTransaction",
        "CrossingBounds",
    ] {
        let (plan, lease) = source(template);
        let plan = plan.with_exercises().unwrap().with_lineage().unwrap();
        assert_eq!(
            lineage_page_env(SOURCE, &plan, &lease, Some(&resume), 64).err(),
            Some(InspectError::Bounds),
            "{template}"
        );
    }
}

#[test]
#[ignore = "requires the synthetic schema-041 PostgreSQL source fixture"]
fn exact_node_and_field_limits_still_deliver_one_complete_transaction() {
    let (plan, lease) = source("ExactNodeBudget");
    let plan = plan.with_exercises().unwrap();
    let resume = position(false, 10, i64::MAX);
    let page = exercise_page_env(SOURCE, &plan, &lease, Some(&resume), 1)
        .unwrap()
        .unwrap();
    assert_boundary(&page.batch.position, 12);
    assert!(page.batch.events.is_empty());
    assert_eq!(page.exercises.len(), 64);
    assert_eq!(page.exercises.first().unwrap().argument.len(), 65536);
    assert_eq!(page.exercises.last().unwrap().node_id, 64);
}
