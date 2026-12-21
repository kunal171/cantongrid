use super::*;
#[test]
fn an_available_snapshot_never_implies_authorization_freshness_or_complete_history() {
    for latest in [None, Some(0), Some(943)] {
        let coverage = Coverage::from_sql_observation(latest, None);
        assert_eq!(coverage.status, CoverageStatus::Unknown);
        assert!(!coverage.current_source_authorization_verified);
        assert!(!coverage.source_freshness_verified);
        assert!(
            coverage
                .reasons
                .contains(&CoverageReason::ArchiveWitnessEvidenceUnavailable)
        );
        assert_eq!(
            coverage.reasons.contains(&CoverageReason::NoSnapshot),
            latest.is_none()
        );
    }
}
#[test]
fn pruning_is_disclosed_even_when_the_snapshot_is_available() {
    let coverage = Coverage::from_sql_observation(Some(943), Some(100));
    assert_eq!(coverage.status, CoverageStatus::PartialHistory);
    assert!(
        coverage
            .reasons
            .contains(&CoverageReason::PruningMarkerPresent)
    );
    assert!(!coverage.current_source_authorization_verified);
}
