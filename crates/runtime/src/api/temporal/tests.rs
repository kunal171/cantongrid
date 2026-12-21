use super::*;
#[test]
fn offset_inputs_preserve_exact_i64_and_reject_aliases() {
    assert_eq!(offset("9223372036854775807"), Ok(i64::MAX));
    assert_eq!(offset("0"), Ok(0));
    for value in ["-1", "+1", "01", "1.0", "1e3", " 1", "9223372036854775808"] {
        assert!(offset(value).is_err());
    }
}
