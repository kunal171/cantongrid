use super::*;
#[test]
fn empty_archive_evidence_requires_prior_create_and_live_profile() {
    let context = SourceContext::new("scope-policy-test".into(), "synthetic".into(), 1).unwrap();
    let party = PartyId::new("A").unwrap();
    let template = TemplateId {
        package_id: "0".repeat(64),
        module: "Demo".into(),
        entity: "Record".into(),
    };
    let plan = Plan::pqs(
        context.clone(),
        BTreeSet::from([party.clone()]),
        BTreeSet::from([template.clone()]),
    )
    .unwrap();
    let create = Event {
        id: "create".into(),
        contract: "contract".into(),
        template,
        witnesses: BTreeSet::from([party.clone()]),
        observed_at_micros: 1,
        ledger_at_micros: None,
        origin: None,
        action: Action::Create(Value::RawJson(
            r#"{"amount":"12345678901234567890.1234567891","sequence":"9223372036854775807"}"#
                .into(),
        )),
    };
    let archive = Event {
        id: "archive".into(),
        witnesses: BTreeSet::new(),
        action: Action::ArchiveByPriorContract,
        ..create.clone()
    };
    let mut engine = Engine::new(plan.clone());
    assert!(
        engine
            .apply(Batch {
                context: context.clone(),
                position: "orphan".into(),
                events: vec![archive.clone()]
            })
            .is_err()
    );
    engine
        .apply(Batch {
            context: context.clone(),
            position: "1".into(),
            events: vec![create],
        })
        .unwrap();
    let batch = Batch {
        context: context.clone(),
        position: "2".into(),
        events: vec![archive],
    };
    let decoded = Batch::decode(&batch.encode().unwrap(), &plan).unwrap();
    assert!(decoded.events[0].witnesses.is_empty());
    engine.apply(decoded).unwrap();
    let now = Instant::now();
    let lease = SourceLease::from_verified(
        context.binding(),
        [party.clone()],
        now,
        crate::authorization::MAX_SOURCE_LEASE,
        now + std::time::Duration::from_secs(60),
    )
    .unwrap();
    let a = CallerGrants::from_verified(context.binding(), [party]);
    let b = CallerGrants::from_verified(context.binding(), [PartyId::new("B").unwrap()]);
    assert!(engine.active(&a, &lease, now).is_empty());
    assert_eq!(engine.history(&a, &lease, now).len(), 2);
    assert!(engine.history(&b, &lease, now).is_empty());
}
