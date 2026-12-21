//! Read-only PostgreSQL controls for the schema-041 lineage gate.
use cantongrid_postgres::connect_env;

#[test]
#[ignore = "requires owned PostgreSQL destination; executes read-only SQL probes"]
fn lineage_gate_checks_only_exact_selected_templates_without_hiding_unknown_witnesses() {
    // Bind synthetic rows in place of the exporter function. The selection and gate predicates
    // are exactly the SQL that runs against PQS.
    let query = include_str!("../src/lineage_gate.sql")
        .replace(
            "WITH selected AS (",
            "WITH probe AS (
                SELECT $7::bigint AS created_at_offset, $8::text[] AS witnesses,
                       $9::text AS redaction_id, $10::text AS template_fqn,
                       $11::text AS creation_package_id, $12::text AS payload_type
                WHERE $1::bigint <= $2::bigint
            ), selected AS (",
        )
        .replace("FROM public.creates(NULL,$1,$2) c", "FROM probe c");
    let mut client = connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let mut tx = client.build_transaction().read_only(true).start().unwrap();
    let package_a = "a".repeat(64);
    let package_b = "b".repeat(64);
    let selected_packages = [&package_a, &package_b];
    let selected_modules = ["Main", "Other"];
    let selected_entities = ["Order", "Quote"];
    let visible = Some(vec!["A"]);
    let outside = Some(vec!["B"]);
    for (offset, witnesses, redaction, fqn, package, kind, reject) in [
        (
            Some(12_i64),
            visible.clone(),
            None,
            "pkg:Main:Order",
            &package_a,
            "template",
            false,
        ),
        (
            None,
            outside.clone(),
            None,
            "pkg:Main:Order",
            &package_a,
            "template",
            true,
        ),
        (
            Some(12),
            None,
            None,
            "pkg:Main:Order",
            &package_a,
            "template",
            true,
        ),
        (
            Some(12),
            Some(vec![]),
            None,
            "pkg:Main:Order",
            &package_a,
            "template",
            true,
        ),
        (
            Some(12),
            visible,
            Some("missing"),
            "pkg:Main:Order",
            &package_a,
            "template",
            true,
        ),
        (
            Some(12),
            outside,
            Some("missing"),
            "pkg:Main:Order",
            &package_a,
            "template",
            false,
        ),
        (
            Some(10),
            None,
            None,
            "pkg:Main:Order",
            &package_a,
            "template",
            false,
        ),
        (
            None,
            None,
            None,
            "pkg:Other:Quote",
            &package_a,
            "template",
            false,
        ),
        (
            None,
            None,
            None,
            "pkg:Main:Order",
            &package_b,
            "template",
            false,
        ),
        (
            None,
            None,
            None,
            "pkg:Main:Order",
            &package_a,
            "interface",
            false,
        ),
    ] {
        let actual: bool = tx
            .query_one(
                &query,
                &[
                    &10_i64,
                    &20_i64,
                    &&["A"][..],
                    &&selected_packages[..],
                    &&selected_modules[..],
                    &&selected_entities[..],
                    &offset,
                    &witnesses,
                    &redaction,
                    &fqn,
                    &package,
                    &kind,
                ],
            )
            .unwrap()
            .get(0);
        assert_eq!(actual, reject, "{offset:?} {witnesses:?} {fqn} {kind}");
    }
}
