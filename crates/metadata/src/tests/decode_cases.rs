//! LF signature and resource edges use the parent module's synthetic DALF builders.
use super::*;

fn describe(package: &w::Package) -> Result<s::Package, MetadataError> {
    let (bytes, _) = dalf(package, "1");
    decode::describe(&decode::decode(&bytes)?, &mut decode::Budget::new())
}

fn natural(value: i64) -> w::Type {
    w::Type {
        sum: Some(w::type_node::Sum::Nat(value)),
    }
}

#[test]
fn logical_type_depth_is_charged_when_unused_interned_links_are_walked() {
    let mut p = package("bounds");
    let mut node = builtin(7, vec![]);
    for _ in 0..80 {
        node = builtin(9, vec![node]);
    }
    p.types.push(node);
    // Construct the decoded tree so the interpretation limit is tested independently of
    // the wire parser's own recursion limit.
    let decoded = decode::Decoded {
        id: "a".repeat(64),
        package: p,
    };
    assert_eq!(
        decode::describe(&decoded, &mut decode::Budget::new()).unwrap_err(),
        MetadataError::Limit
    );
}

#[test]
fn numeric_scale_and_duplicate_fields_fail_before_signature_publication() {
    for value in [-1, 38] {
        let mut p = package("precision");
        attach_type(&mut p, builtin(5, vec![natural(value)]));
        assert_eq!(describe(&p).unwrap_err(), MetadataError::Definition);
    }
    let mut p = package("precision");
    attach_type(&mut p, builtin(5, vec![natural(37)]));
    assert!(describe(&p).is_ok());
    let definition = p.modules[0].data_types[0].definition.as_mut().unwrap();
    let w::data_type::Definition::Record(record) = definition else {
        panic!("the test fixture must declare a record");
    };
    record.fields.push(record.fields[0].clone());
    assert_eq!(describe(&p).unwrap_err(), MetadataError::Definition);
}

#[test]
fn backwards_interning_preserves_struct_field_order_and_rejects_missing_types() {
    let mut p = package("structures");
    p.types.push(builtin(7, vec![]));
    let text = w::Type {
        sum: Some(w::type_node::Sum::Interned(0)),
    };
    let fields = vec![
        field(&mut p, "z", text),
        field(&mut p, "a", builtin(4, vec![])),
    ];
    let structure = w::Type {
        sum: Some(w::type_node::Sum::Struct(w::Fields { fields })),
    };
    p.types.push(structure);
    attach_type(
        &mut p,
        w::Type {
            sum: Some(w::type_node::Sum::Interned(1)),
        },
    );
    let signature = describe(&p).unwrap();
    let s::Definition::Record { fields } = &signature.data_types[0].definition else {
        panic!("expected a record");
    };
    let s::Type::Struct { fields } = &fields[0].value_type else {
        panic!("expected an expanded struct");
    };
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["z", "a"]
    );
    assert_eq!(
        fields[0].value_type,
        s::Type::Builtin {
            name: "text".into(),
            arguments: vec![]
        }
    );
    assert_eq!(
        fields[1].value_type,
        s::Type::Builtin {
            name: "timestamp".into(),
            arguments: vec![]
        }
    );

    let Some(w::type_node::Sum::Struct(structure)) = &mut p.types[1].sum else {
        panic!("expected the interned struct");
    };
    structure.fields[0].value_type = None;
    assert_eq!(describe(&p).unwrap_err(), MetadataError::Reference);
}
