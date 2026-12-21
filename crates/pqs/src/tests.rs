use super::*;
#[test]
#[ignore = "requires existing schema-041 LocalNet source and CANTONGRID_PQS_URL"]
fn existing_read_only_source_reports_coverage_without_enabling_private_ingestion() {
    let report = inspect_env("CANTONGRID_PQS_URL").unwrap();
    assert_eq!(report.sql_schema_version, 41);
    assert!(report.latest_offset >= report.oldest_offset);
    assert!(!report.private_lifecycle_ingestion_enabled);
    assert!(!report.history_completeness_verified);
    assert_eq!(report.archives_with_witnesses, 0);
}
#[test]
#[ignore = "requires owned PostgreSQL fixture and CANTONGRID_DESTINATION_URL"]
fn destination_owner_cannot_be_used_as_a_source_reader() {
    assert_eq!(
        inspect_env("CANTONGRID_DESTINATION_URL").unwrap_err(),
        InspectError::Reader
    );
}

#[test]
fn source_settings_do_not_fall_back_to_unrelated_environment() {
    assert_eq!(
        inspect_env("HOME").unwrap_err(),
        InspectError::Database(DatabaseError::Configuration)
    );
}
