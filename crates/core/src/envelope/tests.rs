use super::*;
use crate::fixture::Fixture;
#[test]
fn envelopes_round_trip_and_reject_conflicting_context_or_duplicate_keys() {
    let plan = Plan::parse(include_str!(
        "../../assets/fixtures/visibility/cantongrid.json"
    ))
    .unwrap();
    let fixture = Fixture::parse(
        include_str!("../../assets/fixtures/visibility/events.json"),
        &plan,
    )
    .unwrap();
    for batch in fixture.batches() {
        let encoded = batch.encode().unwrap();
        assert_eq!(&Batch::decode(&encoded, &plan).unwrap(), batch);
        let bad = encoded.replacen("\"version\":1", "\"version\":1,\"version\":2", 1);
        assert!(Batch::decode(&bad, &plan).is_err());
        let mut bad: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        bad["context"]["generation"] = 2.into();
        assert!(Batch::decode(&bad.to_string(), &plan).is_err());
    }
}
#[test]
fn relocation_and_selection_order_do_not_change_the_persisted_definition() {
    let text = include_str!("../../assets/fixtures/visibility/cantongrid.json");
    let original = Plan::parse(text).unwrap();
    let mut raw: serde_json::Value = serde_json::from_str(text).unwrap();
    raw["source"]["fixture"] = "different/location.json".into();
    raw["source"]["parties"] = serde_json::json!(["B", "A"]);
    assert_eq!(
        original.definition(),
        Plan::parse(&raw.to_string()).unwrap().definition()
    );
    raw["source"]["parties"] = serde_json::json!(["A"]);
    assert_ne!(
        original.definition(),
        Plan::parse(&raw.to_string()).unwrap().definition()
    );
}
