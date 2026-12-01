//! Permission changes between two runs must never look like a change in the checked state.
use super::*;
use cantongrid_core::config::SourceContext;

/// Only party A's balanced contract, or both it and party B's violating one.
fn contracts(s: &Scenario, include_violation: bool) -> Batch {
    let mut initial = batch(
        s,
        10,
        "private-balanced",
        &payload("0.1", "0.2", "Ready"),
        true,
        "A",
    );
    if include_violation {
        initial.events.extend(violation(s, 10, true).events);
    }
    initial
}
/// A contract only party B witnesses, one decimal place short of its backing requirement.
fn violation(s: &Scenario, boundary: i64, snapshot: bool) -> Batch {
    batch(
        s,
        boundary,
        "private-violated",
        &payload("0.1", "0.1999999999", "Ready"),
        snapshot,
        "B",
    )
}
/// Archive party B's contract, a real state change under unchanged permissions.
fn archive_violation(s: &Scenario) -> Batch {
    let mut later = violation(s, 20, false);
    later.events[0].id = "archive-violated".into();
    later.events[0].witnesses.clear();
    later.events[0].action = Action::ArchiveByPriorContract;
    later
}
/// Read with explicit caller and source party sets instead of the full configured scope.
fn read_as(
    s: &Scenario,
    binding: &BoundModel,
    caller_parties: &[&str],
    source_parties: &[&str],
) -> Result<Json, StoreError> {
    s.open()
        .read_reconciliation(
            &s.plans[0],
            &caller(s, caller_parties),
            &lease(&s.plans[0], source_parties.to_vec()),
            binding,
            &policy(),
        )
        .map(|r| serde_json::to_value(r).unwrap())
}

/// Changing either side denies the run; unchanged state gives the same report after restoration.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn narrowing_then_restoring_permissions_returns_the_identical_report() {
    let s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    let before = read(&s, &binding).unwrap();
    assert_eq!(before["comparison"], "violated");
    for narrow in [&["A"][..], &["B"][..]] {
        for (caller_parties, source_parties) in
            [(narrow, &["A", "B"][..]), (&["A", "B"][..], narrow)]
        {
            assert_eq!(
                read_as(&s, &binding, caller_parties, source_parties).unwrap_err(),
                StoreError::Authorization
            );
            assert_eq!(read(&s, &binding).unwrap(), before);
        }
    }
    // Source rights wider than the configured scope are not accepted either.
    assert_eq!(
        read_as(&s, &binding, &["A", "B"], &["A", "B", "C"]).unwrap_err(),
        StoreError::Authorization
    );
    assert_eq!(read(&s, &binding).unwrap(), before);
}

/// A violation arriving during reduced access is neither leaked nor lost.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn violation_while_narrowed_is_reported_only_after_access_returns() {
    let s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, false), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    assert_eq!(read(&s, &binding).unwrap()["comparison"], "satisfied");
    let denied = || {
        for (caller_parties, source_parties) in
            [(&["A"][..], &["A", "B"][..]), (&["A", "B"][..], &["A"][..])]
        {
            assert_eq!(
                read_as(&s, &binding, caller_parties, source_parties).unwrap_err(),
                StoreError::Authorization
            );
        }
    };
    denied();
    s.open()
        .apply_authorized(&s.plans[0], &violation(&s, 20, false), &authority(&s))
        .unwrap();
    // The denial is the same whether or not a hidden violation exists.
    denied();
    let after = read(&s, &binding).unwrap();
    assert_eq!(after["comparison"], "violated");
    assert_eq!(after["contracts"], "2");
    assert_eq!(after["checks"][0]["violated"], "1");
}

/// Changing the party set inside one generation cannot reuse the progress stored for the old set.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn changed_party_scope_cannot_reuse_stored_progress() {
    let mut s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    let before = read(&s, &binding).unwrap();
    let full = s.plans[0].clone();
    for parties in [&["A"][..], &["A", "B", "C"][..]] {
        s.plans[0] = scoped(&s, full.context().clone(), parties);
        let grants = lease(&s.plans[0], parties.to_vec());
        assert_eq!(
            s.open().checkpoint(&s.plans[0]).unwrap_err(),
            StoreError::PlanChanged
        );
        // The authorization itself is complete for the new scope, so only stored progress refuses.
        assert_eq!(
            read_as(&s, &binding, parties, parties).unwrap_err(),
            StoreError::ReconciliationUnavailable
        );
        assert_eq!(
            s.open()
                .apply_authorized(&s.plans[0], &violation(&s, 20, false), &grants)
                .unwrap_err(),
            StoreError::PlanChanged
        );
    }
    s.plans[0] = full;
    assert_eq!(read(&s, &binding).unwrap(), before);
}

/// Known limitation, pinned deliberately: a report records neither its party scope nor its snapshot,
/// so a state change and a scope change can produce byte-identical reports. When reports bind
/// that evidence, the final assertion must become an inequality.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn reports_do_not_yet_distinguish_a_state_change_from_a_scope_change() {
    let mut s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    assert_eq!(read(&s, &binding).unwrap()["comparison"], "violated");
    // First cause: the violating contract is archived while both parties stay in scope.
    s.open()
        .apply_authorized(&s.plans[0], &archive_violation(&s), &authority(&s))
        .unwrap();
    let state_changed = read(&s, &binding).unwrap();
    // Second cause: a new generation selects only A, and B's contract was never in its scope.
    let (source, network, generation) = s.plans[0].context().identity();
    let next = SourceContext::new(source.into(), network.into(), generation + 1).unwrap();
    let narrowed = scoped(&s, next, &["A"]);
    // Keep the original plan in the scenario so both streams are cleaned up.
    s.plans.insert(0, narrowed);
    assert_eq!(s.open().checkpoint(&s.plans[0]).unwrap(), None);
    assert_eq!(
        read_as(&s, &binding, &["A"], &["A"]).unwrap_err(),
        StoreError::ReconciliationUnavailable
    );
    let grants = lease(&s.plans[0], vec!["A"]);
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, false), &grants)
        .unwrap();
    s.open()
        .bind_model(
            &s.plans[0],
            &grants,
            &s.namespace,
            &s.models[0].name,
            1,
            None,
        )
        .unwrap();
    let scope_changed = read_as(&s, &binding, &["A"], &["A"]).unwrap();
    assert_eq!(scope_changed["comparison"], "satisfied");
    assert_eq!(state_changed.to_string(), scope_changed.to_string());
}

/// Same template and source evidence, with a different party set or generation.
fn scoped(s: &Scenario, context: SourceContext, parties: &[&str]) -> Plan {
    Plan::pqs(
        context,
        parties.iter().map(|p| PartyId::new(*p).unwrap()).collect(),
        [s.models[0].template.clone()].into(),
    )
    .unwrap()
    .with_source_binding("a".repeat(64))
}
