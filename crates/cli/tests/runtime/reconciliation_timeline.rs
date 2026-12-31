//! Drive the offline grouped evaluator from authorized as-of reads on owned SQL.
use super::{fixture::Fixture, *};
use cantongrid_models::reconciliation::Policy;

const POLICY: &str = include_str!("../../assets/reconciliation/grouped-supply-policy.json");
const BASELINE: &str = include_str!("../../assets/reconciliation/grouped-supply-fixture.json");

/// Carry the synthetic input alias alongside the exact original row values.
fn create(fixture: &Fixture, id: &str, alias: &str, row: &Json, offset: i64) -> Event {
    let mut event = fixture.create(id, "A", offset, offset == 2);
    event.action = Action::Create(Value::RawJson(
        json!({"input": alias, "row": row}).to_string(),
    ));
    event
}

/// Archive by prior visibility, matching the source fixture's witness-free archive path.
fn archive(fixture: &Fixture, id: &str, offset: i64) -> Event {
    let mut event = fixture.create(id, "A", offset, false);
    event.id = format!("archive-{id}");
    event.witnesses.clear();
    event.action = Action::ArchiveByPriorContract;
    event
}

/// Use the deployed REST path and only evaluate the explicitly authorized synthetic rows.
fn comparison(fixture: &Fixture, policy: &Policy, offset: i64) -> Json {
    let (status, page) = fixture.get(&format!("/v1/contracts/as-of?asOfOffset={offset}"), "a");
    assert_eq!(status, 200);
    assert_eq!(page["provenance"]["coverage"], "observed_retained");
    assert_eq!(page["provenance"]["asOfOffset"], offset.to_string());
    assert!(page["nextCursor"].is_null());
    let mut inputs = json!({"reserves": [], "lots": [], "asks": []});
    for item in page["items"].as_array().unwrap() {
        let payload: Json =
            serde_json::from_str(item["payload"]["value"].as_str().unwrap()).unwrap();
        let alias = payload["input"].as_str().unwrap();
        inputs[alias]
            .as_array_mut()
            .unwrap()
            .push(payload["row"].clone());
    }
    let report = policy.evaluate_grouped_fixture(&json!({"inputs": inputs}).to_string());
    let evidence = serde_json::to_value(report).unwrap();
    assert_eq!(evidence["coverage"], "supplied_fixture_only");
    evidence["comparison"].clone()
}

#[test]
#[ignore = "requires owned PostgreSQL and mock source; no Canton writes"]
fn retained_snapshots_reveal_a_repaired_breach_at_a_committed_boundary() {
    let mut fixture = Fixture::new();
    let policy = Policy::parse(POLICY).unwrap();
    let data: Json = serde_json::from_str(BASELINE).unwrap();
    let mut initial = vec![];
    for (alias, rows) in data["inputs"].as_object().unwrap() {
        for (index, row) in rows.as_array().unwrap().iter().enumerate() {
            initial.push(create(&fixture, &format!("{alias}-{index}"), alias, row, 2));
        }
    }
    initial.push(fixture.create("private-for-b", "B", 3, true));
    fixture.commit(10, initial);

    let mut ask = data["inputs"]["asks"][0].clone();
    ask["quantity"] = "3.0000000001".into();
    fixture.commit(
        31,
        vec![
            archive(&fixture, "asks-0", 31),
            create(&fixture, "ask-drift", "asks", &ask, 31),
        ],
    );

    let mut reserve = data["inputs"]["reserves"][0].clone();
    reserve["completeSets"] = "10.5000000001".into();
    fixture.commit(
        90,
        vec![
            archive(&fixture, "reserves-0", 90),
            create(&fixture, "reserve-repair", "reserves", &reserve, 90),
        ],
    );

    // Both legs change at the same committed offset. There is no one-leg state to evaluate.
    ask["quantity"] = "3.0000000002".into();
    reserve["completeSets"] = "10.5000000002".into();
    fixture.commit(
        117,
        vec![
            archive(&fixture, "ask-drift", 117),
            archive(&fixture, "reserve-repair", 117),
            create(&fixture, "ask-atomic", "asks", &ask, 117),
            create(&fixture, "reserve-atomic", "reserves", &reserve, 117),
        ],
    );
    fixture.restart();

    for (offset, expected) in [
        (10, "satisfied"),
        (30, "satisfied"),
        (31, "violated"),
        (89, "violated"),
        (90, "satisfied"),
        (116, "satisfied"),
        (117, "satisfied"),
    ] {
        assert_eq!(
            comparison(&fixture, &policy, offset),
            expected,
            "offset {offset}"
        );
    }
    assert_eq!(
        fixture.get("/v1/contracts/as-of?asOfOffset=118", "a").0,
        409
    );
    fixture.revoke_a();
    assert_eq!(fixture.get("/v1/contracts/as-of?asOfOffset=31", "a").0, 401);
}
