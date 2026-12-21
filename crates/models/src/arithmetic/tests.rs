use super::*;

fn numeric(text: &str, scale: u8) -> Value {
    Value::Numeric(decimal(text, scale).unwrap())
}

#[test]
fn decimal_normalization_preserves_scale_and_rejects_discarded_digits() {
    for (source, scale, expected) in [
        ("-0.00", 2, "0.00"),
        ("-1.2", 3, "-1.200"),
        ("9", 37, "9.0000000000000000000000000000000000000"),
        (
            "0.0000000000000000000000000000000000001",
            37,
            "0.0000000000000000000000000000000000001",
        ),
    ] {
        assert_eq!(
            decimal(source, scale).unwrap().decimal,
            expected,
            "{source}"
        );
    }
    for (source, scale) in [
        ("-0.01", 1),
        ("1.230", 2),
        ("01.0", 1),
        ("1.", 1),
        (".1", 1),
        ("0", 38),
        ("10", 37),
    ] {
        assert_eq!(
            decimal(source, scale).err(),
            Some(ModelError::Type),
            "{source}"
        );
    }
}

#[test]
fn numeric_operations_keep_sign_scale_and_operand_order() {
    let left = numeric("1.25", 2);
    let right = numeric("-0.5", 2);
    assert_eq!(
        calculate(Operation::Subtract, right.clone(), left.clone()),
        Ok(numeric("-1.75", 2))
    );
    assert_eq!(
        calculate(Operation::Add, left.clone(), numeric("-1.25", 2)),
        Ok(numeric("0", 2))
    );
    let multiplier = Value::Int64("-2".into());
    for (a, b) in [
        (left.clone(), multiplier.clone()),
        (multiplier, left.clone()),
    ] {
        assert_eq!(
            calculate(Operation::Multiply, a, b),
            Ok(numeric("-2.50", 2))
        );
    }
    assert_eq!(
        calculate(Operation::Add, left.clone(), numeric("0.5", 1)),
        Err(ModelError::Type)
    );
    assert_eq!(
        calculate(Operation::Multiply, left, right),
        Err(ModelError::Type)
    );
}

#[test]
fn arithmetic_distinguishes_integer_and_decimal_overflow_from_type_mismatches() {
    let int = |value: i64| Value::Int64(value.to_string());
    assert_eq!(
        calculate(Operation::Multiply, int(i64::MIN), int(-1)),
        Err(ModelError::Overflow)
    );
    assert_eq!(
        calculate(Operation::Subtract, int(i64::MIN), int(1)),
        Err(ModelError::Overflow)
    );
    assert_eq!(
        calculate(Operation::Add, int(i64::MAX), int(1)),
        Err(ModelError::Overflow)
    );
    let maximum = numeric(&"9".repeat(38), 0);
    assert_eq!(
        calculate(Operation::Add, maximum.clone(), numeric("1", 0)),
        Err(ModelError::Overflow)
    );
    assert_eq!(
        calculate(Operation::Multiply, maximum, int(2)),
        Err(ModelError::Overflow)
    );
    assert_eq!(fixed(i128::MIN, 0).err(), Some(ModelError::Overflow));
    assert_eq!(
        calculate(
            Operation::Multiply,
            numeric("1", 2),
            Value::Int64("9223372036854775808".into())
        ),
        Err(ModelError::Type)
    );
}
