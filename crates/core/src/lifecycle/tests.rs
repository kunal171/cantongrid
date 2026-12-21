use super::*;
use crate::authorization::MAX_SOURCE_LEASE;
fn plan() -> Plan {
    Plan::parse(
        &serde_json::json!({"version":1,"model_version":1,"payload_schema_version":1,
        "source":{"adapter":"fixture","id":"test","network":"synthetic","generation":1,
            "parties":["A","B"],"fixture":"events.json"},
        "selection":{"templates":[{"package_id":"0".repeat(64),"module":"Demo","entity":"Record"}],
            "events":["create","archive"],"require_complete_history":true}})
        .to_string(),
    )
    .unwrap()
}
fn event(id: &str, contract: &str, parties: &[&str], action: Action) -> Event {
    Event {
        id: id.into(),
        contract: contract.into(),
        template: plan().templates.first().unwrap().clone(),
        witnesses: parties.iter().map(|p| PartyId::new(*p).unwrap()).collect(),
        observed_at_micros: 1,
        ledger_at_micros: Some(1),
        origin: None,
        action,
    }
}
fn create(id: &str, parties: &[&str]) -> Event {
    event(
        id,
        id,
        parties,
        Action::Create(Value::Text("synthetic".into())),
    )
}
fn batch(position: &str, events: Vec<Event>) -> Batch {
    Batch {
        context: plan().context,
        position: position.into(),
        events,
    }
}
fn caller(parties: &[&str]) -> CallerGrants {
    CallerGrants::from_verified(
        plan().context.binding(),
        parties.iter().map(|p| PartyId::new(*p).unwrap()),
    )
}
fn lease(now: Instant) -> SourceLease {
    SourceLease::from_verified(
        plan().context.binding(),
        plan().parties,
        now,
        MAX_SOURCE_LEASE,
        now + MAX_SOURCE_LEASE,
    )
    .unwrap()
}
#[test]
fn replay_archive_and_scoped_reads_are_deterministic() {
    let first = batch(
        "opaque-z",
        vec![
            create("a", &["A"]),
            create("b", &["B"]),
            create("joint", &["A", "B"]),
        ],
    );
    let second = batch(
        "opaque-a",
        vec![event("archive-a", "a", &["A"], Action::Archive)],
    );
    let mut engine = Engine::new(plan());
    engine.apply(first.clone()).unwrap();
    engine.apply(second.clone()).unwrap();
    let now = Instant::now();
    let mut lease = lease(now);
    for (parties, active, history) in [
        (&["A"][..], 1, 3),
        (&["B"][..], 2, 2),
        (&["A", "B"][..], 2, 4),
        (&[][..], 0, 0),
    ] {
        assert_eq!(engine.active(&caller(parties), &lease, now).len(), active);
        assert_eq!(engine.history(&caller(parties), &lease, now).len(), history);
    }
    assert!(!engine.apply(first.clone()).unwrap());
    assert!(!engine.apply(second.clone()).unwrap());
    assert_eq!(engine.checkpoint(), Some("opaque-a")); // no lexical position ordering
    let mut replay = Engine::new(plan());
    replay.apply(first).unwrap();
    replay.apply(second).unwrap();
    assert!(replay.contracts == engine.contracts && replay.history == engine.history);
    assert!(
        engine
            .active(&caller(&["A", "B"]), &lease, now + MAX_SOURCE_LEASE)
            .is_empty()
    );
    lease.invalidate();
    assert!(engine.history(&caller(&["A", "B"]), &lease, now).is_empty());
}
#[test]
fn rejected_batches_leave_no_partial_state_or_progress() {
    let mut engine = Engine::new(plan());
    engine
        .apply(batch("one", vec![create("existing", &["A"])]))
        .unwrap();
    for bad in [
        event("unknown-archive", "unknown", &["A"], Action::Archive),
        create("existing", &["A"]),
        create("empty-witness", &[]),
        create("outside", &["C"]),
        event(
            "bad-value",
            "v",
            &["A"],
            Action::Create(Value::Int64("9223372036854775808".into())),
        ),
    ] {
        assert!(
            engine
                .apply(batch("two", vec![create("staged", &["A"]), bad]))
                .is_err()
        );
        assert_eq!(engine.checkpoint(), Some("one"));
        assert_eq!(engine.contracts.len(), 1);
        assert_eq!(engine.history.len(), 1);
        assert!(!engine.event_positions.contains_key("staged"));
    }
}
#[test]
fn identities_and_context_cannot_be_reused_for_conflicting_content() {
    let mut engine = Engine::new(plan());
    let first = batch("one", vec![create("a", &["A"])]);
    engine.apply(first.clone()).unwrap();
    assert_eq!(
        engine.apply(batch("one", vec![create("b", &["B"])])),
        Err(IngestError::Conflict)
    );
    assert_eq!(
        engine.apply(batch("two", first.events.clone())),
        Err(IngestError::Conflict)
    );
    let mut different = first.clone();
    different.context = SourceContext::new("test".into(), "other-network".into(), 1).unwrap();
    assert_eq!(engine.apply(different), Err(IngestError::Context));
    let mut different = first;
    different.context = SourceContext::new("test".into(), "synthetic".into(), 2).unwrap();
    assert_eq!(engine.apply(different), Err(IngestError::Context));
    assert_eq!(engine.checkpoint(), Some("one"));
}
#[test]
fn archives_do_not_widen_original_visibility_or_invent_unknown_creates() {
    let mut engine = Engine::new(plan());
    engine
        .apply(batch("one", vec![create("a", &["A"])]))
        .unwrap();
    engine
        .apply(batch(
            "two",
            vec![event("archive", "a", &["B"], Action::Archive)],
        ))
        .unwrap();
    let now = Instant::now();
    let lease = lease(now);
    assert_eq!(engine.history(&caller(&["B"]), &lease, now).len(), 0);
    assert_eq!(engine.history(&caller(&["A"]), &lease, now).len(), 1);
    assert_eq!(engine.history(&caller(&["A", "B"]), &lease, now).len(), 2);
    assert!(
        engine
            .apply(batch(
                "three",
                vec![event("again", "a", &["A"], Action::Archive)]
            ))
            .is_err()
    );
    let mut recreate = create("new-id", &["A"]);
    recreate.contract = "a".into();
    assert!(engine.apply(batch("three", vec![recreate])).is_err());
}
#[test]
fn exact_template_selection_does_not_infer_archival_from_absence() {
    let mut engine = Engine::new(plan());
    let mut other = create("ignored", &["A"]);
    other.template.entity = "Unselected".into();
    engine
        .apply(batch("one", vec![create("a", &["A"]), other]))
        .unwrap();
    engine.apply(batch("empty", vec![])).unwrap();
    assert_eq!(engine.contracts.len(), 1);
    assert!(engine.contracts["a"].active);
    assert_eq!(engine.history.len(), 1);
}
