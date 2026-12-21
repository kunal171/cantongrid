use super::*;
#[test]
fn principal_and_global_limits_release_after_cancellation_and_do_not_retain_identity_churn() {
    let polls = Polls::default();
    let a = polls.acquire("a").unwrap();
    let a2 = polls.acquire("a").unwrap();
    assert!(polls.acquire("a").is_err());
    let b = polls.acquire("b").unwrap();
    let b2 = polls.acquire("b").unwrap();
    assert!(polls.acquire("c").is_err());
    drop(a);
    let c = polls.acquire("c").unwrap();
    drop((a2, b, b2, c));
    assert!(polls.counts.lock().unwrap().is_empty());
    for n in 0..1000 {
        let permit = polls.acquire(&format!("principal{n}")).unwrap();
        let cancelled = async move {
            let _permit = permit;
            std::future::pending::<()>().await
        };
        drop(cancelled);
    }
    assert!(polls.counts.lock().unwrap().is_empty());
    assert_eq!(polls.slots.available_permits(), MAX_POLLS);
}
