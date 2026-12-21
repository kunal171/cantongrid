use super::*;
#[test]
fn exact_payloads_unknown_bounds_and_independent_witnesses_are_preserved() {
    let plan = Plan::pqs(
        crate::config::SourceContext::new("source".into(), "test".into(), 1).unwrap(),
        [PartyId::new("A").unwrap()].into(),
        [TemplateId {
            package_id: "0".repeat(64),
            module: "M".into(),
            entity: "T".into(),
        }]
        .into(),
    )
    .unwrap();
    let mut receipt = Exercise {
        version: 1,
        offset: 9007199254740993,
        node_id: 2,
        transaction_id: "tx".into(),
        contract: "not-indexed".into(),
        template: plan.templates().next().unwrap().clone(),
        choice: "Create".into(),
        consuming: false,
        argument: r#"{"quantity":"9223372036854775807"}"#.into(),
        result: "null".into(),
        controllers: ["operator".into()].into(),
        witnesses: ["A".into()].into(),
        ledger_at_micros: None,
        last_descendant_node_id: -1,
    };
    assert!(receipt.validate(&plan));
    let decoded: Exercise =
        serde_json::from_str(&serde_json::to_string(&receipt).unwrap()).unwrap();
    assert_eq!(receipt, decoded);
    receipt.witnesses = ["operator".into()].into();
    assert!(!receipt.validate(&plan));
    receipt.witnesses = ["A".into()].into();
    receipt.last_descendant_node_id = 1;
    assert!(!receipt.validate(&plan));
    receipt.last_descendant_node_id = 2;
    receipt.version = 2;
    assert!(!receipt.validate(&plan));
    receipt.version = 1;
    receipt.argument = serde_json::to_string(&"x".repeat(65536)).unwrap();
    assert!(!receipt.validate(&plan));
    receipt.argument = "{}".into();
    receipt.result = "broken JSON".into();
    assert!(!receipt.validate(&plan));
    receipt.result = "null".into();
    receipt.controllers.clear();
    assert!(!receipt.validate(&plan));
}
