#[test]
fn diagnostics_never_echo_secret_inputs_values_or_parser_details() {
    let model = crate::Catalog::parse(include_str!("../../assets/models/visibility.json"))
        .unwrap()
        .models()[0]
        .clone();
    for payload in [
        "secret-sentinel-invalid-json",
        "{\"label\":\"secret-sentinel\"}",
        "{\"amount\":1.2}",
    ] {
        let finding = model.diagnose(payload).unwrap();
        assert_eq!(finding.status, "invalid");
        let encoded = serde_json::to_string(&finding).unwrap();
        assert!(!encoded.contains("secret-sentinel"));
        assert!(!encoded.contains("line "));
        assert!(!encoded.contains("amount"));
    }
    let mut payload = serde_json::json!({"label":"example","owner":"A","amount":"1.0000000000","sequence":"1","note":null,"state":"Ready"});
    assert_eq!(
        model.diagnose(&payload.to_string()).unwrap().status,
        "matched"
    );
    payload["state"] = "Other".into();
    assert_eq!(
        model.diagnose(&payload.to_string()).unwrap().status,
        "filtered"
    );
}
