use super::*;
fn valid() -> serde_json::Value {
    serde_json::json!({"version":1,"model_version":1,"payload_schema_version":1,
        "source":{"adapter":"fixture","id":"test","network":"synthetic","generation":1,
            "parties":["A","B"],"fixture":"events.json"},
        "selection":{"templates":[{"package_id":"0".repeat(64),"module":"Demo","entity":"Record"}],
            "events":["create","archive"],"require_complete_history":true}})
}
#[test]
fn strict_config_and_redacted_errors() {
    assert!(Plan::parse(&valid().to_string()).is_ok());
    for (field, value) in [
        ("version", serde_json::json!(2)),
        ("secret-token", serde_json::json!("PRIVATE")),
    ] {
        let mut input = valid();
        input[field] = value;
        let error = Plan::parse(&input.to_string()).unwrap_err();
        assert!(!format!("{error:?}: {error}").contains("PRIVATE"));
    }
    let mut input = valid();
    input["source"]["adapter"] = "pqs".into();
    assert!(Plan::parse(&input.to_string()).is_err());
    input = valid();
    input["selection"]["events"] = serde_json::json!(["create"]);
    assert_eq!(
        Plan::parse(&input.to_string()).unwrap_err(),
        ConfigError::UnsupportedCapability
    );
}
#[test]
fn invalid_scope_templates_and_unknown_processing_fail_closed() {
    for path in ["parties", "fixture", "generation"] {
        let mut input = valid();
        input["source"][path] = serde_json::Value::Null;
        assert!(Plan::parse(&input.to_string()).is_err());
    }
    let mut input = valid();
    input["source"]["parties"] = serde_json::json!(["A", "A"]);
    assert!(Plan::parse(&input.to_string()).is_err());
    input = valid();
    input["selection"]["templates"][0]["package_id"] = "*".into();
    assert!(Plan::parse(&input.to_string()).is_err());
    input = valid();
    input["models"] = serde_json::json!([{"operator":"sum"}]);
    assert!(Plan::parse(&input.to_string()).is_err());
}
#[test]
fn capabilities_and_context_are_explicit() {
    let limited = Capabilities {
        creates: true,
        archives: false,
        complete_history: false,
    };
    assert!(limited.require(&[EventKind::Archive], false).is_err());
    assert!(limited.require(&[EventKind::Create], true).is_err());
    assert!(limited.require(&[EventKind::Create], false).is_ok());
    let a = SourceContext::new("c".into(), "ab".into(), 1).unwrap();
    let b = SourceContext::new("bc".into(), "a".into(), 1).unwrap();
    assert_ne!(a.binding(), b.binding());
}
