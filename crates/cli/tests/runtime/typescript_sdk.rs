//! Exercise the installed npm archive against real HTTP handlers and owned PostgreSQL.
use super::{fixture::Fixture, model_cleanup::Cleanup, *};
use cantongrid_models::{Catalog, reconciliation::Policy};

#[test]
#[ignore = "run the SDK integration script with an isolated owned PostgreSQL database"]
fn npm_sdk_reads_and_resumes_through_the_runtime_api() {
    let Some(entrypoint) = std::env::var_os("CANTONGRID_SDK_TEST_ENTRY") else {
        eprintln!("Use npm run test:integration to include the installed SDK.");
        return;
    };
    let mut fixture = Fixture::new();
    let event = |fixture: &Fixture, id: &str, witness: &str, offset: i64, snapshot: bool| {
        let mut event = fixture.create(id, witness, offset, snapshot);
        event.action = Action::Create(Value::RawJson(
            r#"{"label":"shared","amount":"12345678901234567890.0000000001"}"#.into(),
        ));
        event
    };
    fixture.commit(
        10,
        vec![
            event(&fixture, "a", "A", 2, true),
            event(&fixture, "a-next", "A", 3, true),
            event(&fixture, "b", "B", 4, true),
        ],
    );
    let (source, _, _) = fixture.plan.context().identity();
    let namespace = source.replace('-', "_");
    let amount = json!({"op":"field","path":["amount"],"as":{"type":"numeric","scale":10}});
    let records_name = format!("{namespace}_records");
    let mut model = json!({
        "name":records_name, "revision":1,"template":fixture.template,
        "fields":{"label":{"op":"field","path":["label"],"as":{"type":"text"}},"amount":amount},
        "aggregation":{"group_by":["label"],"measures":{"contracts":{"op":"count"},"total":{"op":"sum","field":"amount"}}}
    });
    let target = model.clone();
    let name = format!("{namespace}_root");
    model["name"] = name.clone().into();
    model["relationships"] = json!([{
        "name":"sameLabel","revision":1,"source_field":"label",
        "target":{"model":records_name,"revision":1,"field":"label"},
        "max_targets":10,
        "join":{"kind":"inner","source_fields":["label"],"target_fields":["amount"]}
    }]);
    let catalog =
        Catalog::parse(&json!({"version":1,"models":[model, target]}).to_string()).unwrap();
    fixture.store.register_models(&namespace, &catalog).unwrap();
    let lease = fixture.lease();
    for model in catalog.models() {
        fixture
            .store
            .install_model(&namespace, &model.name, 1)
            .unwrap();
        fixture
            .store
            .bind_model(&fixture.plan, &lease, &namespace, &model.name, 1, None)
            .unwrap();
    }
    let stream: String = cantongrid_postgres::connect_env("CANTONGRID_DESTINATION_URL")
        .unwrap()
        .query_one(
            "SELECT stream_key FROM cantongrid.model_bindings WHERE namespace=$1 LIMIT 1",
            &[&namespace],
        )
        .unwrap()
        .get(0);
    let _cleanup = Cleanup {
        namespace: namespace.clone(),
        stream,
        models: catalog.models().to_vec(),
    };

    let policy_text = json!({"version":1,"policy":{"name":"positive","revision":1,
        "fields":{"actual":amount,"minimum":{"op":"literal","value":{"type":"numeric","value":{"decimal":"0.0000000000","scale":10}}}},
        "checks":[{"name":"funded","left":"actual","operator":"gt","right":"minimum"}]}})
    .to_string();
    let policy = Policy::parse(&policy_text).unwrap();
    let records = catalog
        .models()
        .iter()
        .find(|m| m.name == records_name)
        .unwrap();
    let directory = fixture.running.directory.clone();
    std::fs::write(directory.join("sdk-policy.json"), policy_text).unwrap();
    std::fs::write(
        directory.join("sdk-policies.json"),
        json!({"version":1,"policies":[{
            "name":"positive","namespace":namespace,"model":records.name,"model_revision":1,
            "model_fingerprint":records.fingerprint().unwrap(),"policy_file":"sdk-policy.json",
            "policy_fingerprint":policy.fingerprint()
        }]})
        .to_string(),
    )
    .unwrap();
    let config_path = directory.join("runtime.json");
    let mut config: Json = serde_json::from_slice(&std::fs::read(&config_path).unwrap()).unwrap();
    config["reconciliation_file"] = "sdk-policies.json".into();
    std::fs::write(config_path, config.to_string()).unwrap();
    fixture.restart();

    let run = |fixture: &Fixture, phase: &str| {
        let status = Command::new(std::env::var_os("CANTONGRID_SDK_TEST_NODE").unwrap())
            .arg(&entrypoint)
            .arg(phase)
            .env("SDK_FIXTURE_URL", &fixture.base)
            .env("SDK_FIXTURE_DIR", &directory)
            .env("SDK_FIXTURE_NAMESPACE", &namespace)
            .env("SDK_FIXTURE_ROOT_MODEL", &name)
            .env("SDK_FIXTURE_RECORDS_MODEL", &records_name)
            .env("SDK_FIXTURE_TOKEN_A", fixture.token("a"))
            .env("SDK_FIXTURE_TOKEN_B", fixture.token("b"))
            .env("SDK_FIXTURE_TOKEN_AB", fixture.token("ab"))
            .status()
            .unwrap();
        assert!(
            status.success(),
            "installed SDK integration failed in {phase}"
        );
    };
    run(&fixture, "baseline");
    fixture.commit(20, vec![event(&fixture, "later", "A", 15, false)]);
    fixture.restart();
    run(&fixture, "resume");
    fixture.commit(
        30,
        vec![
            event(&fixture, "gap-a", "A", 21, false),
            event(&fixture, "gap-b", "A", 22, false),
        ],
    );
    fixture
        .store
        .prune_deliveries(&fixture.plan, &fixture.lease(), 1, 256)
        .unwrap();
    run(&fixture, "gap");
    fixture.revoke_a();
    run(&fixture, "revoked");
}
