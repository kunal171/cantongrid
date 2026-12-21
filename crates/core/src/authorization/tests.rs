use super::*;

fn scope() -> ScopeBinding {
    ScopeBinding::new("synthetic-source", 1).unwrap()
}

fn parties(names: &[&str]) -> Vec<PartyId> {
    names
        .iter()
        .map(|name| PartyId::new(*name).unwrap())
        .collect()
}

fn record(names: &[&str]) -> VisibilityPolicy {
    VisibilityPolicy::from_witnesses(scope(), parties(names)).unwrap()
}

fn caller(names: &[&str]) -> CallerGrants {
    CallerGrants::from_verified(scope(), parties(names))
}

fn lease(names: &[&str], now: Instant) -> SourceLease {
    SourceLease::from_verified(
        scope(),
        parties(names),
        now,
        MAX_SOURCE_LEASE,
        now + Duration::from_secs(60),
    )
    .unwrap()
}

#[test]
fn backend_read_parties_require_current_scope_and_grant_intersection() {
    let now = Instant::now();
    let mut source = lease(&["A"], now);
    assert_eq!(
        source.read_parties(&scope(), &caller(&["A", "B"]), now),
        Some(parties(&["A"]))
    );
    assert_eq!(
        source.read_parties(&scope(), &caller(&["B"]), now),
        Some(vec![])
    );
    let changed = ScopeBinding::new("synthetic-source", 2).unwrap();
    assert!(
        source
            .read_parties(&changed, &caller(&["A"]), now)
            .is_none()
    );
    assert!(
        source
            .read_parties(
                &scope(),
                &CallerGrants::from_verified(changed, parties(&["A"])),
                now
            )
            .is_none()
    );
    assert!(
        source
            .read_parties(&scope(), &caller(&["A"]), now + MAX_SOURCE_LEASE)
            .is_none()
    );
    source.invalidate();
    assert!(
        source
            .read_parties(&scope(), &caller(&["A"]), now)
            .is_none()
    );
}

#[test]
fn source_and_caller_must_both_allow_each_input() {
    let now = Instant::now();
    let source = lease(&["A"], now);
    assert!(!source.authorize(&record(&["B"]), &caller(&["A", "B"]), now));
    assert!(!source.authorize(&record(&["A", "B"]), &caller(&["B"]), now));
    assert!(source.authorize(&record(&["A", "B"]), &caller(&["A", "B"]), now));
    let joined = VisibilityPolicy::join(&[record(&["A"]), record(&["B"])]).unwrap();
    assert!(!source.authorize(&joined, &caller(&["A", "B"]), now));
}

#[test]
fn lease_expires_at_the_boundary_without_sleeping() {
    let now = Instant::now();
    let source = lease(&["A"], now);
    let record = record(&["A"]);
    let caller = caller(&["A"]);
    assert!(source.authorize(
        &record,
        &caller,
        now + MAX_SOURCE_LEASE - Duration::from_nanos(1)
    ));
    assert!(!source.authorize(&record, &caller, now + MAX_SOURCE_LEASE));
    assert!(!source.authorize(&record, &caller, now + Duration::from_secs(60)));
    assert!(!source.authorize(&record, &caller, now - Duration::from_secs(1)));
}

#[test]
fn credential_expiry_shortens_the_lease() {
    let now = Instant::now();
    let source = SourceLease::from_verified(
        scope(),
        parties(&["A"]),
        now,
        MAX_SOURCE_LEASE,
        now + Duration::from_secs(2),
    )
    .unwrap();
    assert!(!source.authorize(
        &record(&["A"]),
        &caller(&["A"]),
        now + Duration::from_secs(2)
    ));
}

#[test]
fn known_revocation_denies_an_unchanged_cached_record() {
    let now = Instant::now();
    let mut source = lease(&["A", "B"], now);
    let cached = record(&["B"]);
    let caller = caller(&["B"]);
    assert!(source.authorize(&cached, &caller, now));
    source.invalidate();
    assert!(!source.authorize(&cached, &caller, now));
}

#[test]
fn source_context_cannot_be_reused_for_another_generation() {
    let now = Instant::now();
    let source = lease(&["A"], now);
    let newer = ScopeBinding::new("synthetic-source", 2).unwrap();
    let policy = VisibilityPolicy::from_witnesses(newer.clone(), parties(&["A"])).unwrap();
    let caller = CallerGrants::from_verified(newer, parties(&["A"]));
    assert!(!source.authorize(&policy, &caller, now));
}

#[test]
fn absent_grants_invalid_lifetime_and_expired_credentials_are_rejected() {
    let now = Instant::now();
    let future = now + Duration::from_secs(60);
    assert_eq!(
        SourceLease::from_verified(scope(), [], now, MAX_SOURCE_LEASE, future).unwrap_err(),
        LeaseError::MissingGrants
    );
    for duration in [Duration::ZERO, MAX_SOURCE_LEASE + Duration::from_nanos(1)] {
        assert_eq!(
            SourceLease::from_verified(scope(), parties(&["A"]), now, duration, future)
                .unwrap_err(),
            LeaseError::InvalidDuration
        );
    }
    assert_eq!(
        SourceLease::from_verified(scope(), parties(&["A"]), now, MAX_SOURCE_LEASE, now)
            .unwrap_err(),
        LeaseError::ExpiredCredential
    );
}
