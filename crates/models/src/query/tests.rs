use super::*;
use crate::Catalog;
#[test]
fn queries_are_exact_bounded_and_do_not_expose_definition_literals() {
    let model = Catalog::parse(include_str!("../../assets/models/visibility.json"))
        .unwrap()
        .models()[0]
        .clone();
    let parse = |text: &str| serde_json::from_str::<QueryOptions>(text).unwrap();
    let a = model
        .validate_query(&parse(
            r#"{"filters":{"amount":{"gte":"1.2"}},"sort":{"field":"sequence"}}"#,
        ))
        .unwrap();
    let b=model.validate_query(&parse(r#"{"sort":{"field":"sequence","direction":"asc"},"filters":{"amount":{"gte":"1.2000000000"}}}"#)).unwrap();
    assert_eq!(a.fingerprint(), b.fingerprint());
    for invalid in [
        r#"{"filters":{"missing":{"eq":"a"}}}"#,
        r#"{"filters":{"label":{"gt":"a"}}}"#,
        r#"{"filters":{"amount":{"eq":"1.00000000001"}}}"#,
        r#"{"filters":{"sequence":{"eq":"9223372036854775808"}}}"#,
        r#"{"filters":{"amount":{"isNull":true}}}"#,
        r#"{"sort":{"field":"amount;DROP TABLE x"}}"#,
        r#"{"filters":{"label":{}}}"#,
    ] {
        assert!(model.validate_query(&parse(invalid)).is_err());
    }
    assert!(serde_json::from_str::<QueryOptions>(r#"{"filters":{"amount":{"eq":1.2}}}"#).is_err());
    assert!(serde_json::from_str::<QueryOptions>(r#"{"filters":{"note":{"eq":null}}}"#).is_err());
    let too_many = parse(
        r#"{"filters":{"amount":{"eq":"1","ne":"2","gt":"0","gte":"0","lt":"3","lte":"3"},"sequence":{"eq":"1","ne":"2","gt":"0"}}}"#,
    );
    assert!(model.validate_query(&too_many).is_err());
    let too_long: QueryOptions =
        serde_json::from_value(serde_json::json!({"filters":{"label":{"eq":"x".repeat(1025)}}}))
            .unwrap();
    assert!(model.validate_query(&too_long).is_err());
    let fields = serde_json::to_value(model.query_fields().unwrap()).unwrap();
    assert!(fields.to_string().contains("isNull"));
    assert!(!fields.to_string().contains("path"));
}
/// Single-object/list requests normalize identically, but key priority remains meaningful.
#[test]
fn compound_sort_order_is_bounded_unique_and_cursor_bound() {
    let model = Catalog::parse(include_str!("../../assets/models/visibility.json"))
        .unwrap()
        .models()[0]
        .clone();
    let query = |s: &str| serde_json::from_str::<QueryOptions>(s).unwrap();
    let one = model
        .validate_query(&query(r#"{"sort":{"field":"amount"}}"#))
        .unwrap();
    let list = model
        .validate_query(&query(r#"{"sort":[{"field":"amount"}]}"#))
        .unwrap();
    assert_eq!(one.fingerprint(), list.fingerprint());
    for invalid in [
        r#"{"sort":[]}"#,
        r#"{"sort":[{"field":"amount"},{"field":"amount"}]}"#,
        r#"{"sort":[{"field":"amount"},{"field":"sequence"},{"field":"label"},{"field":"note"},{"field":"flag"}]}"#,
    ] {
        assert!(model.validate_query(&query(invalid)).is_err());
    }
    let a = model
        .validate_query(&query(
            r#"{"sort":[{"field":"amount"},{"field":"sequence","direction":"desc"}]}"#,
        ))
        .unwrap();
    let b = model
        .validate_query(&query(
            r#"{"sort":[{"field":"sequence","direction":"desc"},{"field":"amount"}]}"#,
        ))
        .unwrap();
    assert_ne!(a.fingerprint(), b.fingerprint());
}
