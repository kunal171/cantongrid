use super::*;
use crate::{config::SourceContext, exercise::Exercise, lifecycle::Batch};
/// A seven-node nested transaction with a transient child, matching the generic Daml fixture.
fn fixture() -> (Plan, LineagePage) {
    let template = TemplateId {
        package_id: "0".repeat(64),
        module: "M".into(),
        entity: "T".into(),
    };
    let plan = Plan::pqs(
        SourceContext::new("lineage".into(), "synthetic".into(), 1).unwrap(),
        [PartyId::new("A").unwrap(), PartyId::new("B").unwrap()].into(),
        [template.clone()].into(),
    )
    .unwrap()
    .with_exercises()
    .unwrap()
    .with_lineage()
    .unwrap();
    let exercises = [(0, 6, "factory"), (2, 5, "relay"), (4, 4, "temporary")]
        .into_iter()
        .map(|(node, last, contract)| Exercise {
            version: 1,
            offset: 9007199254740993,
            node_id: node,
            transaction_id: "tx".into(),
            contract: contract.into(),
            template: template.clone(),
            choice: "Create".into(),
            consuming: true,
            argument: "{}".into(),
            result: "null".into(),
            controllers: ["operator".into()].into(),
            witnesses: ["A".into(), "B".into()].into(),
            ledger_at_micros: None,
            last_descendant_node_id: last,
        })
        .collect();
    let creations = [
        (1, "relay"),
        (3, "temporary"),
        (5, "permanent"),
        (6, "successor"),
    ]
    .into_iter()
    .map(|(node, contract)| Creation {
        version: 1,
        offset: 9007199254740993,
        node_id: node,
        transaction_id: "tx".into(),
        contract: contract.into(),
        template: template.clone(),
        witnesses: ["A".into(), "B".into()].into(),
        divulged_only: node == 1 || node == 3,
    })
    .collect();
    let page = LineagePage {
        delivery: ExercisePage {
            batch: Batch {
                context: plan.context().clone(),
                position: "page".into(),
                events: vec![],
            },
            exercises,
        },
        creations,
    };
    (plan, page)
}
#[test]
fn direct_parent_proofs_require_complete_subtrees_and_keep_all_visibility_inputs() {
    let (plan, mut page) = fixture();
    page.creations[1].witnesses = ["B".into()].into();
    let edges = prove(&plan, &page).unwrap();
    assert_eq!(
        edges
            .iter()
            .map(|e| (e.parent_node, e.child_node))
            .collect::<Vec<_>>(),
        vec![(0, 1), (2, 3), (2, 5), (0, 6)]
    );
    assert!(
        edges[3]
            .visibility_clauses
            .contains(&BTreeSet::from(["B".into()]))
    );
    page.creations.remove(1);
    assert!(prove(&plan, &page).unwrap().is_empty()); // Never upgrade the nearest visible exercise.
}
#[test]
fn unknown_bounds_do_not_become_leaf_nodes_and_contradictory_identity_is_rejected() {
    let (plan, page) = fixture();
    let mut unknown = page.clone();
    unknown.delivery.exercises[1].last_descendant_node_id = -1;
    assert!(prove(&plan, &unknown).unwrap().is_empty());
    let mut crossing = page.clone();
    crossing.delivery.exercises[1].last_descendant_node_id = 7;
    assert_eq!(prove(&plan, &crossing), Err(EvidenceError));
    let mut mixed = page.clone();
    mixed.creations[0].transaction_id = "other".into();
    assert_eq!(prove(&plan, &mixed), Err(EvidenceError));
    let mut duplicate = page.clone();
    duplicate.creations[0].node_id = 2;
    assert_eq!(prove(&plan, &duplicate), Err(EvidenceError));
    let mut repeated = page.clone();
    repeated.creations[1].contract = repeated.creations[0].contract.clone();
    assert_eq!(prove(&plan, &repeated), Err(EvidenceError));
    let mut self_edge = page.clone();
    self_edge.creations[0].contract = self_edge.delivery.exercises[0].contract.clone();
    assert_eq!(prove(&plan, &self_edge), Err(EvidenceError));
    let mut huge = page;
    huge.delivery.exercises[0].last_descendant_node_id = i32::MAX;
    assert!(
        prove(&plan, &huge)
            .unwrap()
            .iter()
            .all(|e| e.parent_node != 0)
    );
}
