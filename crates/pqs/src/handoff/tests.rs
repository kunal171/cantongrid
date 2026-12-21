use super::*;
#[test]
fn rejects_missing_pruned_regressed_and_future_boundaries() {
    for (oldest, latest, pruned, after, through) in [
        (-1, 10, None, 0, 10),
        (0, -1, None, 0, 0),
        (5, 10, None, 4, 10),
        (0, 10, None, 7, 6),
        (0, 10, None, 0, 11),
        (0, 10, Some(5), 4, 10),
        (0, 10, Some(11), 5, 10),
        (0, 10, Some(-1), 5, 10),
    ] {
        assert!(RetainedWindow::new(oldest, latest, pruned, after, through).is_err());
    }
    assert!(RetainedWindow::new(0, 10, Some(5), 6, 10).is_ok());
    assert!(RetainedWindow::new(0, 10, None, 10, 10).is_ok());
    assert_eq!(
        RetainedWindow::new(5, 10, None, 4, 10),
        Err(InspectError::Gap)
    );
    assert_eq!(
        RetainedWindow::new(0, 10, Some(5), 5, 10),
        Err(InspectError::Gap)
    );
}
#[test]
#[ignore = "requires existing schema-041 source and CANTONGRID_PQS_URL"]
fn retained_historical_window_reconciles_without_inventing_concurrency_evidence() {
    let report = reconcile_env("CANTONGRID_PQS_URL", 80, None).unwrap();
    assert!(report.retained_interval_consistent);
    assert!(!report.concurrent_handoff_verified);
    let empty = reconcile_env(
        "CANTONGRID_PQS_URL",
        report.through_offset,
        Some(report.through_offset),
    )
    .unwrap();
    assert_eq!(empty.created_rows, 0);
    assert_eq!(empty.archived_rows, 0);
    assert!(empty.retained_interval_consistent);
}
