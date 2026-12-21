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
