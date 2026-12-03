//! What happens when permissions change between two reconciliation runs.
//!
//! Setup in every test: two parties, A and B. Party A owns a contract that passes the check.
//! Party B owns one that fails it (its backing is one decimal place short).
//!
//! Each test prints its steps. Cargo shows them when a test fails, or always with
//! `-- --nocapture`.
use super::*;
use cantongrid_core::config::SourceContext;

/// The test's title, on its own line under cargo's test name.
fn title(text: &str) {
    println!("\n  {text}");
}
/// One line of the test's story, shown on failure or with `--nocapture`.
fn step(text: &str) {
    println!("  - {text}");
}

/// Party A's passing contract, plus party B's failing one if asked.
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
/// Party B's failing contract: its backing is one decimal place short.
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
/// Archive party B's failing contract. The data changes; permissions don't.
fn archive_violation(s: &Scenario) -> Batch {
    let mut later = violation(s, 20, false);
    later.events[0].id = "archive-violated".into();
    later.events[0].witnesses.clear();
    later.events[0].action = Action::ArchiveByPriorContract;
    later
}
/// Run the check as a caller with `caller_parties`, while the service's source rights
/// cover `source_parties`.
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

/// Take access away, then give it back. Every reduced run is refused, and once access
/// is back the report is exactly the same as before.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn narrowing_then_restoring_permissions_returns_the_identical_report() {
    title("Take access away, then give it back");
    let s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    step("with full access to A and B, the report shows B's failing contract");
    let before = read(&s, &binding).unwrap();
    assert_eq!(
        before["comparison"], "violated",
        "with full access, the report should show B's failing contract"
    );
    for narrow in [&["A"][..], &["B"][..]] {
        for (caller_parties, source_parties) in
            [(narrow, &["A", "B"][..]), (&["A", "B"][..], narrow)]
        {
            step(&format!(
                "caller sees {caller_parties:?}, source rights cover {source_parties:?}: refused"
            ));
            assert_eq!(
                read_as(&s, &binding, caller_parties, source_parties).unwrap_err(),
                StoreError::Authorization,
                "caller {caller_parties:?} with source {source_parties:?} must be refused"
            );
            step("full access again: same report as before");
            assert_eq!(
                read(&s, &binding).unwrap(),
                before,
                "after access comes back, the report must not change"
            );
        }
    }
    step("source rights cover more parties than configured (A, B, C): refused");
    assert_eq!(
        read_as(&s, &binding, &["A", "B"], &["A", "B", "C"]).unwrap_err(),
        StoreError::Authorization,
        "source rights wider than the configured parties must be refused"
    );
    assert_eq!(
        read(&s, &binding).unwrap(),
        before,
        "after access comes back, the report must not change"
    );
}

/// A failing contract appears while the caller has less access. It isn't shown during
/// that time, the refusal looks the same as before it appeared, and it shows up once
/// access is back.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn violation_while_narrowed_is_reported_only_after_access_returns() {
    title("A failing contract arrives while access is reduced");
    let s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, false), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    step("only A's passing contract exists: the report passes");
    assert_eq!(
        read(&s, &binding).unwrap()["comparison"],
        "satisfied",
        "with only A's passing contract, the report should pass"
    );
    let refused = || {
        for (caller_parties, source_parties) in
            [(&["A"][..], &["A", "B"][..]), (&["A", "B"][..], &["A"][..])]
        {
            assert_eq!(
                read_as(&s, &binding, caller_parties, source_parties).unwrap_err(),
                StoreError::Authorization,
                "caller {caller_parties:?} with source {source_parties:?} must be refused"
            );
        }
    };
    step("access reduced to A only: refused");
    refused();
    step("B's failing contract arrives while access is reduced");
    s.open()
        .apply_authorized(&s.plans[0], &violation(&s, 20, false), &authority(&s))
        .unwrap();
    step("still refused, in exactly the same way, so nothing leaks");
    refused();
    step("full access again: the failing contract is reported");
    let after = read(&s, &binding).unwrap();
    assert_eq!(
        after["comparison"], "violated",
        "once access is back, the new failing contract must be reported"
    );
    assert_eq!(after["contracts"], "2", "both contracts must be counted");
    assert_eq!(
        after["checks"][0]["violated"], "1",
        "exactly one contract should fail"
    );
}

/// Changing which parties are tracked, without starting a new source generation, can't
/// reuse the progress saved for the old party set.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn changed_party_scope_cannot_reuse_stored_progress() {
    title("Tracked parties change without a new source generation");
    let mut s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    let before = read(&s, &binding).unwrap();
    let full = s.plans[0].clone();
    for parties in [&["A"][..], &["A", "B", "C"][..]] {
        step(&format!(
            "tracked parties changed to {parties:?}: saved progress is refused"
        ));
        s.plans[0] = scoped(&s, full.context().clone(), parties);
        let grants = lease(&s.plans[0], parties.to_vec());
        assert_eq!(
            s.open().checkpoint(&s.plans[0]).unwrap_err(),
            StoreError::PlanChanged,
            "progress saved for A and B must not be reused for {parties:?}"
        );
        // Access is complete for the new party set, so only the saved progress refuses.
        assert_eq!(
            read_as(&s, &binding, parties, parties).unwrap_err(),
            StoreError::ReconciliationUnavailable,
            "the check must be unavailable for {parties:?}, not run on old progress"
        );
        assert_eq!(
            s.open()
                .apply_authorized(&s.plans[0], &violation(&s, 20, false), &grants)
                .unwrap_err(),
            StoreError::PlanChanged,
            "new data for {parties:?} must not be added on top of old progress"
        );
    }
    step("tracked parties back to A and B: same report as before");
    s.plans[0] = full;
    assert_eq!(
        read(&s, &binding).unwrap(),
        before,
        "with the original parties, the report must not change"
    );
}

/// Two different causes of a passing report can now be told apart. Archiving the failing
/// contract keeps the scope fingerprint and changes the input fingerprint. Tracking fewer
/// parties changes the scope fingerprint.
#[test]
#[ignore = "requires owned PostgreSQL; synthetic source authority; run serially"]
fn reports_distinguish_a_state_change_from_a_scope_change() {
    title("A fixed problem and a hidden problem give different reports");
    let mut s = scenario();
    s.open()
        .apply_authorized(&s.plans[0], &contracts(&s, true), &authority(&s))
        .unwrap();
    let binding = bind(&s);
    step("start: the report shows B's failing contract");
    let start = read(&s, &binding).unwrap();
    assert_eq!(
        start["comparison"], "violated",
        "at the start, the report should show B's failing contract"
    );
    for field in ["scopeFingerprint", "inputFingerprint"] {
        let value = start[field].as_str().unwrap_or_default();
        assert!(
            value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "{field} should be a 64-character hex SHA-256, got {value:?}"
        );
    }

    step("case 1: B's failing contract is archived; A and B are still tracked");
    s.open()
        .apply_authorized(&s.plans[0], &archive_violation(&s), &authority(&s))
        .unwrap();
    let state_changed = read(&s, &binding).unwrap();
    assert_eq!(
        state_changed["comparison"], "satisfied",
        "with B's failing contract archived, the report should pass"
    );
    step("result: same scope fingerprint, new input fingerprint, so the data changed");
    assert_eq!(
        state_changed["scopeFingerprint"], start["scopeFingerprint"],
        "the tracked parties didn't change, so the scope fingerprint must not change"
    );
    assert_ne!(
        state_changed["inputFingerprint"], start["inputFingerprint"],
        "a contract was archived, so the input fingerprint must change"
    );

    step("case 2: a new source generation tracks only A, so B's contract is never seen");
    let (source, network, generation) = s.plans[0].context().identity();
    let next = SourceContext::new(source.into(), network.into(), generation + 1).unwrap();
    let narrowed = scoped(&s, next, &["A"]);
    // Keep the original plan in the scenario so both streams are cleaned up.
    s.plans.insert(0, narrowed);
    assert_eq!(
        s.open().checkpoint(&s.plans[0]).unwrap(),
        None,
        "the new generation must start with no saved progress"
    );
    assert_eq!(
        read_as(&s, &binding, &["A"], &["A"]).unwrap_err(),
        StoreError::ReconciliationUnavailable,
        "before any data arrives, the new generation has no report"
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
    assert_eq!(
        scope_changed["comparison"], "satisfied",
        "tracking only A, the report should pass"
    );
    step("result: new scope fingerprint, so the report covers different parties");
    assert_ne!(
        scope_changed["scopeFingerprint"], start["scopeFingerprint"],
        "fewer tracked parties must change the scope fingerprint"
    );

    step("both reports pass, but they are no longer identical");
    assert_ne!(
        state_changed, scope_changed,
        "a fixed problem and a hidden problem must give different reports"
    );
}

/// The same template and source, with a different party set or generation.
fn scoped(s: &Scenario, context: SourceContext, parties: &[&str]) -> Plan {
    Plan::pqs(
        context,
        parties.iter().map(|p| PartyId::new(*p).unwrap()).collect(),
        [s.models[0].template.clone()].into(),
    )
    .unwrap()
    .with_source_binding("a".repeat(64))
}
