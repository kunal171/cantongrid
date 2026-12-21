//! Reviewed handoff pins are checked before any source request or destination write.
use super::*;
use cantongrid_core::{config::TemplateId, visibility::PartyId};
use cantongrid_storage::UpgradeBinding;
use serde_json::json;

fn template(entity: &str) -> TemplateId {
    TemplateId {
        package_id: "a".repeat(64),
        module: "Fixture".into(),
        entity: entity.into(),
    }
}

fn project(templates: impl IntoIterator<Item = TemplateId>) -> Project {
    let authorization = cantongrid_ledger::config::GrantCheckConfig::parse(
        br#"{
            "endpoint":"http://127.0.0.1:9/", "user":"reader",
            "source":"upgrade-fixture", "network":"localnet", "generation":1,
            "parties":["A"], "credential_env":"CANTONGRID_UPGRADE_TEST_TOKEN"
        }"#,
    )
    .unwrap();
    let plan = Plan::pqs(
        authorization.context().unwrap(),
        [PartyId::new("A").unwrap()].into(),
        templates.into_iter().collect(),
    )
    .unwrap()
    .with_source_binding("b".repeat(64));
    Project {
        authorization,
        plan,
        source_database_env: "CANTONGRID_UPGRADE_TEST_PQS".into(),
        destination_database_env: "CANTONGRID_UPGRADE_TEST_DESTINATION".into(),
        source_health: "http://127.0.0.1:9/readyz".into(),
        reconciliation_file: None,
        api: crate::config::Api {
            bind: "127.0.0.1:0".parse().unwrap(),
            issuer: "fixture".into(),
            audience: "fixture-api".into(),
            token_key_env: "CANTONGRID_UPGRADE_TEST_API_KEY".into(),
            cursor_key_env: "CANTONGRID_UPGRADE_TEST_CURSOR_KEY".into(),
            grants_file: "unused.json".into(),
        },
        page_size: 1,
    }
}

/// Two independent bindings make a duplicate able to preserve the count while omitting a model.
fn fixture() -> (Prepared, UpgradeManifest) {
    let old = template("Old");
    let new = template("New");
    let models = ["first", "second"].map(|name| {
        json!({
            "name":name,
            "revision":2,
            "template":new,
            "fields":{"label":{"op":"field","path":["label"],"as":{"type":"text"}}}
        })
    });
    let catalog = Catalog::parse(&json!({"version":1,"models":models}).to_string()).unwrap();
    let prepared = Prepared {
        before: project([old.clone()]),
        after: project([old, new]),
        artifact: "c".repeat(64),
        catalog,
        packages: vec![],
    };
    let bindings = prepared
        .catalog
        .models()
        .iter()
        .map(|m| UpgradeBinding {
            namespace: "fixture".into(),
            name: m.name.clone(),
            revision: m.revision,
            previous: None,
            fingerprint: m.sql_plan().unwrap().fingerprint,
        })
        .collect();
    let reviewed = UpgradeManifest {
        format_version: 1,
        before: prepared.before.plan.definition(),
        after: prepared.after.plan.definition(),
        checkpoint: json!({"snapshot":false,"boundary":10,"through":10,"offset":10,"pk":i64::MAX})
            .to_string(),
        artifact_sha256: prepared.artifact.clone(),
        bindings,
    };
    (prepared, reviewed)
}

#[test]
fn reviewed_upgrade_manifest_accepts_binding_order_but_rejects_even_one_changed_pin() {
    let (prepared, reviewed) = fixture();
    assert!(verify_manifest(&prepared, &reviewed).is_ok());
    let mut reordered = reviewed.clone();
    reordered.bindings.reverse();
    assert!(verify_manifest(&prepared, &reordered).is_ok());

    let edits: [fn(&mut UpgradeManifest); 8] = [
        |m| m.format_version += 1,
        |m| m.before["generation"] = 2.into(),
        |m| m.after["partyScope"] = json!(["other"]),
        |m| m.artifact_sha256 = "d".repeat(64),
        |m| {
            m.bindings.pop();
        },
        |m| m.bindings[0].revision += 1,
        |m| m.bindings[0].fingerprint = "e".repeat(64),
        |m| m.bindings[1] = m.bindings[0].clone(),
    ];
    for edit in edits {
        let mut changed = reviewed.clone();
        edit(&mut changed);
        assert_eq!(
            verify_manifest(&prepared, &changed).unwrap_err(),
            "upgrade artifacts differ from reviewed manifest"
        );
    }
}
