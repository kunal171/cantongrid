use super::*;
const PROJECT: &str = include_str!("../../assets/fixtures/visibility/cantongrid.json");
const EVENTS: &str = include_str!("../../assets/fixtures/visibility/events.json");
#[test]
fn examples_share_one_runner_and_preserve_party_isolation() {
    let plan = Plan::parse(PROJECT).unwrap();
    let fixture = Fixture::parse(EVENTS, &plan).unwrap();
    for (parties, active, history) in [
        (vec!["A"], 2, 4),
        (vec!["B"], 2, 2),
        (vec!["A", "B"], 3, 5),
        (vec![], 0, 0),
    ] {
        let result = fixture
            .run(&plan, parties.into_iter().map(String::from).collect())
            .unwrap();
        assert_eq!(result.visible_active, active);
        assert_eq!(result.visible_history, history);
        assert_eq!(result.replay_applied_batches, 0);
        assert!(result.has_checkpoint);
    }
    let plan = Plan::parse(include_str!(
        "../../assets/fixtures/outcomia/cantongrid.json"
    ))
    .unwrap();
    let fixture = Fixture::parse(
        include_str!("../../assets/fixtures/outcomia/events.json"),
        &plan,
    )
    .unwrap();
    let result = fixture.run(&plan, vec!["A".into()]).unwrap();
    assert_eq!(result.visible_active, 1);
    assert_eq!(result.visible_history, 3);
}
#[test]
fn mismatched_context_versions_coverage_and_unknown_events_fail() {
    let plan = Plan::parse(PROJECT).unwrap();
    for (field, value) in [
        ("format_version", serde_json::json!(2)),
        ("coverage", serde_json::json!("pruned")),
    ] {
        let mut input: serde_json::Value = serde_json::from_str(EVENTS).unwrap();
        input[field] = value;
        assert!(Fixture::parse(&input.to_string(), &plan).is_err());
    }
    let mut input: serde_json::Value = serde_json::from_str(EVENTS).unwrap();
    input["source"]["generation"] = 2.into();
    assert!(matches!(
        Fixture::parse(&input.to_string(), &plan),
        Err(FixtureError::Context)
    ));
    input = serde_json::from_str(EVENTS).unwrap();
    input["batches"][0]["events"][0]["action"]["kind"] = "exercise".into();
    assert!(Fixture::parse(&input.to_string(), &plan).is_err());
    assert!(
        Fixture::parse(EVENTS, &plan)
            .unwrap()
            .run(&plan, vec!["C".into()])
            .is_err()
    );
}
#[test]
fn parse_rejects_duplicate_keys_without_secret_diagnostics() {
    assert!(
        Plan::parse(&PROJECT.replacen("\"version\": 1", "\"version\": 1, \"version\": 2", 1))
            .is_err()
    );
    let plan = Plan::parse(PROJECT).unwrap();
    let duplicated = EVENTS.replacen(
        "\"coverage\":",
        "\"coverage\": \"PRIVATE\", \"coverage\":",
        1,
    );
    let error = Fixture::parse(&duplicated, &plan).err().unwrap();
    assert!(!error.to_string().contains("PRIVATE"));
}
