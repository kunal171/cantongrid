use super::*;
use crate::Catalog;
use serde_json::json;

/// Reuse the canonical unrelated Daml example; changes affect only aggregate declarations.
fn document() -> serde_json::Value {
    serde_json::from_str(include_str!("../../assets/models/visibility.json")).unwrap()
}
fn aggregation() -> serde_json::Value {
    json!({"group_by":["state"],"measures":{"contracts":{"op":"count"},
        "total":{"op":"sum","field":"amount"},"units":{"op":"sum","field":"sequence"}}})
}
#[test]
fn existing_fingerprints_and_exact_aggregate_types_are_preserved() {
    let mut doc = document();
    let old = Catalog::parse(&doc.to_string()).unwrap();
    assert_eq!(
        old.models()[0].fingerprint().unwrap(),
        "207804e002ff9b69208418ee9cf10e20d7fdc7aa7e282bf415f296344eb8f463"
    );
    doc["models"][0]["aggregation"] = aggregation();
    let catalog = Catalog::parse(&doc.to_string()).unwrap();
    let model = &catalog.models()[0];
    assert_ne!(
        model.fingerprint().unwrap(),
        old.models()[0].fingerprint().unwrap()
    );
    let fields = model.aggregate_fields().unwrap();
    assert_eq!(fields["units"], FieldType::Numeric { scale: 0 });
    assert_eq!(fields["total"], FieldType::Numeric { scale: 10 });
    assert_eq!(fields["contracts"], FieldType::Int64);
    let plan = model.aggregate_plan().unwrap();
    assert!(plan.groups.contains("COLLATE \"C\""));
    assert!(plan.values.contains("numeric(38,10)"));
    assert!(model.validate_aggregate_key(r#"["Ready"]"#).is_ok());
    for key in [
        r#"{"contract":"private"}"#,
        r#"[null]"#,
        r#"[]"#,
        r#"[true]"#,
    ] {
        assert!(model.validate_aggregate_key(key).is_err());
    }
}
#[test]
fn unsafe_or_ambiguous_aggregate_definitions_are_rejected() {
    let cases = [
        json!({"group_by":[],"measures":{"n":{"op":"count"}}}),
        json!({"group_by":["state","state"],"measures":{"n":{"op":"count"}}}),
        json!({"group_by":["note"],"measures":{"n":{"op":"count"}}}),
        json!({"group_by":["missing"],"measures":{"n":{"op":"count"}}}),
        json!({"group_by":["state"],"measures":{"state":{"op":"count"}}}),
        json!({"group_by":["state"],"measures":{"items":{"op":"count"}}}),
        json!({"group_by":["state"],"measures":{"n":{"op":"sum","field":"note"}}}),
        json!({"group_by":["state"],"measures":{"n":{"op":"sum","field":"label"}}}),
        json!({"group_by":["state"],"measures":{"n":{"op":"average","field":"amount"}}}),
        json!({"group_by":["state"],"measures":{"n":{"op":"count","sql":"private"}}}),
    ];
    for input in cases {
        let mut doc = document();
        doc["models"][0]["aggregation"] = input;
        assert!(Catalog::parse(&doc.to_string()).is_err());
    }
}
