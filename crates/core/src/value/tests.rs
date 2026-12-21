use super::*;
#[test]
fn exact_values_round_trip_without_numeric_coercion() {
    let value = Value::Record(BTreeMap::from([
        (
            "amount".into(),
            Value::Numeric(Decimal {
                scale: 10,
                decimal: "12345678901234567890.1234567891".into(),
            }),
        ),
        ("sequence".into(), Value::Int64(i64::MAX.to_string())),
        ("minimum".into(), Value::Int64(i64::MIN.to_string())),
        ("note".into(), Value::Optional(None)),
    ]));
    value.validate().unwrap();
    let encoded = serde_json::to_string(&value).unwrap();
    assert!(encoded.contains("\"9223372036854775807\""));
    assert_eq!(serde_json::from_str::<Value>(&encoded).unwrap(), value);
    assert!(!format!("{value:?}").contains("123456789"));
}
#[test]
fn precision_scale_noncanonical_and_unsupported_values_are_rejected() {
    for decimal in [
        "1e2",
        "+1.00",
        "01.00",
        "-0.00",
        "1.0",
        "1.000",
        "9999999999999999999999999999999999999.00",
    ] {
        assert!(
            Value::Numeric(Decimal {
                scale: 2,
                decimal: decimal.into()
            })
            .validate()
            .is_err(),
            "{decimal}"
        );
    }
    for integer in [
        "9223372036854775808",
        "-9223372036854775809",
        "01",
        "+1",
        "-0",
        "1.0",
    ] {
        assert!(Value::Int64(integer.into()).validate().is_err());
    }
    assert!(
        serde_json::from_str::<Value>(r#"{"type":"int64","value":9223372036854775807}"#).is_err()
    );
    assert!(serde_json::from_str::<Value>(r#"{"type":"timestamp","value":"unknown"}"#).is_err());
}
