use super::*;
#[test]
fn duplicates_and_float_tokens_fail_at_any_depth() {
    for input in [
        r#"{"x":1,"x":2}"#,
        r#"{"a":{"x":1,"x":2}}"#,
        r#"{"a":[1.1]}"#,
    ] {
        assert!(parse::<Value>(input).is_err());
    }
    assert!(parse::<Value>(r#"{"a":[1,true,null,"exact"]}"#).is_ok());
}

#[test]
fn escaped_keys_are_compared_after_decoding_and_numbers_never_round() {
    for input in [
        r#"[{"private":true,"pri\u0076ate":false}]"#,
        r#"{"nested":{"\uD83D\uDE80":1,"🚀":2}}"#,
        r#"{"value":1e0}"#,
        r#"{"value":18446744073709551616}"#,
        r#"{"value":-9223372036854775809}"#,
    ] {
        assert_eq!(
            parse::<Value>(input).unwrap_err().to_string(),
            "invalid strict JSON document"
        );
    }
    let exact = parse::<Value>(r#"[-9223372036854775808,18446744073709551615,"1.00"]"#).unwrap();
    assert_eq!(exact[0].as_i64(), Some(i64::MIN));
    assert_eq!(exact[1].as_u64(), Some(u64::MAX));
    assert_eq!(exact[2].as_str(), Some("1.00"));
}
