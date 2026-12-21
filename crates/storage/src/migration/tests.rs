use super::*;
/// Privilege drift must fail even when migration checksums and table ownership still match.
/// Newer tables must be removed with their migration entries when reconstructing an old
/// schema inside a rollback-only test. Leaving newer entries is intentionally rejected.
fn drop_upgrade_schema(tx: &mut cantongrid_postgres::postgres::Transaction<'_>) {
    tx.batch_execute("DROP TABLE cantongrid.delivery_receipts,cantongrid.delivery_subscriptions; DROP INDEX cantongrid.outbox_stream_delivery; DELETE FROM cantongrid.runtime_migrations WHERE version IN (11,12); DROP TABLE cantongrid.lineage_outbox,cantongrid.lineage_edges,cantongrid.creation_events,cantongrid.lineage_pages; DELETE FROM cantongrid.runtime_migrations WHERE version=10; DROP TABLE cantongrid.exercise_outbox,cantongrid.exercise_events,cantongrid.exercise_pages; DELETE FROM cantongrid.runtime_migrations WHERE version=9; DROP TABLE cantongrid.selection_upgrade_pages,cantongrid.selection_upgrade_jobs,cantongrid.selection_upgrades; DELETE FROM cantongrid.runtime_migrations WHERE version IN (7,8)").unwrap();
}

/// An intact alpha.6 installation requires explicit migration and retains every consumer row.
#[test]
#[ignore = "requires owned PostgreSQL; run serially"]
fn bootstrap_migration_upgrades_alpha6_without_resetting_delivery_state() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut tx = client.transaction().unwrap();
    let before: i64 = tx
        .query_one(
            "SELECT count(*) FROM cantongrid.delivery_subscriptions",
            &[],
        )
        .unwrap()
        .get(0);
    tx.batch_execute("ALTER TABLE cantongrid.delivery_subscriptions DROP CONSTRAINT delivery_bootstrap_pair, DROP COLUMN baseline_offset, DROP COLUMN baseline_after; DELETE FROM cantongrid.runtime_migrations WHERE version=12").unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    upgrade_models(&mut tx).unwrap();
    let unchanged: bool = tx.query_one("SELECT count(*)=$1 AND count(baseline_offset)=0 AND count(baseline_after)=0 FROM cantongrid.delivery_subscriptions", &[&before]).unwrap().get(0);
    assert!(unchanged);
    tx.rollback().unwrap();
}

#[test]
#[ignore = "requires owned PostgreSQL; run serially"]
fn canonical_schema_tables_columns_and_sequences_reject_nonowner_grants() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    for grant in [
        "GRANT USAGE ON SCHEMA cantongrid TO PUBLIC",
        "GRANT SELECT ON cantongrid.contracts TO PUBLIC",
        "GRANT SELECT ON cantongrid.exercise_events TO PUBLIC",
        "GRANT SELECT ON cantongrid.lineage_edges TO PUBLIC",
        "GRANT SELECT ON cantongrid.delivery_receipts TO PUBLIC",
        "GRANT SELECT(parties) ON cantongrid.delivery_subscriptions TO PUBLIC",
        "GRANT SELECT(baseline_offset) ON cantongrid.delivery_subscriptions TO PUBLIC",
        "GRANT SELECT(envelope) ON cantongrid.exercise_pages TO PUBLIC",
        "GRANT SELECT(payload) ON cantongrid.contracts TO PUBLIC",
        "GRANT SELECT(definition) ON cantongrid.model_revisions TO PUBLIC",
        "GRANT SELECT(contract_id) ON cantongrid.model_rebuild_dirty TO PUBLIC",
        "GRANT SELECT ON cantongrid.runtime_migrations TO PUBLIC",
        "GRANT SELECT ON cantongrid.selection_upgrade_pages TO PUBLIC",
        "GRANT SELECT(manifest) ON cantongrid.selection_upgrade_jobs TO PUBLIC",
        "GRANT USAGE ON SEQUENCE cantongrid.outbox_delivery_id_seq TO PUBLIC",
    ] {
        let mut tx = client.transaction().unwrap();
        tx.batch_execute(grant).unwrap();
        assert_eq!(check_schema(&mut tx), Err(StoreError::Schema), "{grant}");
        tx.rollback().unwrap();
    }
    check_schema(&mut client).unwrap();
}

#[test]
#[ignore = "requires the owned PostgreSQL fixture and CANTONGRID_DESTINATION_URL"]
fn initialization_is_idempotent_and_migration_drift_is_rejected() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut tx = client.transaction().unwrap();
    tx.execute(
        "UPDATE cantongrid.schema_version SET migration_sha256='synthetic-drift'",
        &[],
    )
    .unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    let mut tx = client.transaction().unwrap();
    tx.execute(
        "UPDATE cantongrid.runtime_migrations SET migration_sha256='synthetic-progress-drift'",
        &[],
    )
    .unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    check_schema(&mut client).unwrap();
}

#[test]
#[ignore = "requires the disposable owned PostgreSQL fixture; run schema tests serially"]
fn model_registry_upgrade_is_explicit_and_preserves_previous_migrations() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let fixture: bool = client
        .query_one(
            "SELECT current_database()='cantongrid' AND current_user='cantongrid_owner'",
            &[],
        )
        .unwrap()
        .get(0);
    assert!(
        fixture,
        "schema controls require the disposable destination"
    );
    // Restore a 002 schema inside a rollback-only transaction; real rows survive this control.
    let mut tx = client.transaction().unwrap();
    tx.execute("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK])
        .unwrap();
    drop_upgrade_schema(&mut tx);
    tx.batch_execute("DROP TABLE cantongrid.model_rebuild_dirty,cantongrid.model_rebuilds; DROP TABLE cantongrid.model_bindings, cantongrid.model_installations, cantongrid.model_tables, cantongrid.model_revisions; DELETE FROM cantongrid.runtime_migrations WHERE version IN (3,4,5,6)").unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    upgrade_models(&mut tx).unwrap();
    upgrade_models(&mut tx).unwrap(); // Reinitialization never rewrites a recorded checksum.
    assert_eq!(
        tx.query_one("SELECT count(*) FROM cantongrid.runtime_migrations", &[])
            .unwrap()
            .get::<_, i64>(0),
        11
    );
    tx.execute(
        "INSERT INTO cantongrid.runtime_migrations VALUES(99,'synthetic-unknown-version')",
        &[],
    )
    .unwrap();
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.execute(
        "DELETE FROM cantongrid.runtime_migrations WHERE version=99",
        &[],
    )
    .unwrap();
    tx.execute("UPDATE cantongrid.runtime_migrations SET migration_sha256='synthetic-model-drift' WHERE version=3", &[]).unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    check_schema(&mut client).unwrap();
}

#[test]
#[ignore = "requires the disposable owned PostgreSQL fixture; run schema tests serially"]
fn installation_upgrade_preserves_registry_and_rejects_noncontiguous_history() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let fixture: bool = client
        .query_one(
            "SELECT current_database()='cantongrid' AND current_user='cantongrid_owner'",
            &[],
        )
        .unwrap()
        .get(0);
    assert!(
        fixture,
        "upgrade control requires the disposable owned destination"
    );
    let mut tx = client.transaction().unwrap();
    tx.execute("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK])
        .unwrap();
    let count: i64 = tx
        .query_one("SELECT count(*) FROM cantongrid.model_revisions", &[])
        .unwrap()
        .get(0);
    drop_upgrade_schema(&mut tx);
    tx.batch_execute("DROP TABLE cantongrid.model_rebuild_dirty,cantongrid.model_rebuilds; DROP TABLE cantongrid.model_bindings, cantongrid.model_installations, cantongrid.model_tables; DELETE FROM cantongrid.runtime_migrations WHERE version IN (4,5,6)").unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    upgrade_models(&mut tx).unwrap();
    assert_eq!(
        tx.query_one("SELECT count(*) FROM cantongrid.model_revisions", &[])
            .unwrap()
            .get::<_, i64>(0),
        count
    );
    tx.execute(
        "DELETE FROM cantongrid.runtime_migrations WHERE version=3",
        &[],
    )
    .unwrap();
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    let mut tx = client.transaction().unwrap();
    tx.execute("UPDATE cantongrid.runtime_migrations SET migration_sha256='synthetic-installation-drift' WHERE version IN (4,5,6)", &[]).unwrap();
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    check_schema(&mut client).unwrap();
}
#[test]
#[ignore = "requires the disposable owned PostgreSQL fixture; run schema tests serially"]
fn binding_upgrade_preserves_installed_tables_and_detects_checksum_drift() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut tx = client.transaction().unwrap();
    tx.execute("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK])
        .unwrap();
    let installed: i64 = tx
        .query_one("SELECT count(*) FROM cantongrid.model_tables", &[])
        .unwrap()
        .get(0);
    drop_upgrade_schema(&mut tx);
    tx.batch_execute("DROP TABLE cantongrid.model_rebuild_dirty,cantongrid.model_rebuilds; DROP TABLE cantongrid.model_bindings; DELETE FROM cantongrid.runtime_migrations WHERE version IN (5,6)").unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    upgrade_models(&mut tx).unwrap();
    upgrade_models(&mut tx).unwrap();
    assert_eq!(
        tx.query_one("SELECT count(*) FROM cantongrid.model_tables", &[])
            .unwrap()
            .get::<_, i64>(0),
        installed
    );
    tx.execute("UPDATE cantongrid.runtime_migrations SET migration_sha256='synthetic-binding-drift' WHERE version IN (5,6)", &[]).unwrap();
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    check_schema(&mut client).unwrap();
}
#[test]
#[ignore = "requires disposable owned PostgreSQL; run serially"]
fn rebuild_upgrade_is_explicit_and_rejects_checksum_and_public_access_drift() {
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut tx = client.transaction().unwrap();
    tx.execute("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK])
        .unwrap();
    drop_upgrade_schema(&mut tx);
    tx.batch_execute("DROP TABLE cantongrid.model_rebuild_dirty,cantongrid.model_rebuilds; DELETE FROM cantongrid.runtime_migrations WHERE version=6").unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    upgrade_models(&mut tx).unwrap();
    tx.batch_execute("GRANT SELECT ON cantongrid.model_rebuild_dirty TO PUBLIC")
        .unwrap();
    assert_eq!(check_schema(&mut tx), Err(StoreError::Schema));
    tx.batch_execute("REVOKE SELECT ON cantongrid.model_rebuild_dirty FROM PUBLIC")
        .unwrap();
    tx.execute(
        "UPDATE cantongrid.runtime_migrations SET migration_sha256='drift' WHERE version=6",
        &[],
    )
    .unwrap();
    assert_eq!(upgrade_models(&mut tx), Err(StoreError::Schema));
    tx.rollback().unwrap();
    check_schema(&mut client).unwrap();
}
