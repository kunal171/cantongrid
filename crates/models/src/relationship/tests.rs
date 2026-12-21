use super::*;
use crate::Catalog;
const EXAMPLE: &str = include_str!("../../assets/models/visibility.json");

#[test]
fn relationship_keys_reject_optional_boolean_scale_drift_and_untrusted_fields() {
    let model = Catalog::parse(EXAMPLE).unwrap().models()[0].clone();
    let link = Relationship {
        name: "links".into(),
        revision: 1,
        source_field: "amount".into(),
        target: RelationshipTarget {
            model: model.name.clone(),
            revision: 1,
            field: "amount".into(),
        },
        max_targets: 10,
        join: None,
    };
    let mut source = model.clone();
    source.relationships.push(link);
    source.validate_relationship("links", &model).unwrap();
    let mut target = model.clone();
    target.fields.insert(
        "amount".into(),
        crate::Expression::Field {
            path: vec!["amount".into()],
            value_type: FieldType::Numeric { scale: 2 },
        },
    );
    assert!(source.validate_relationship("links", &target).is_err());
    for kind in [
        FieldType::Bool,
        FieldType::Optional {
            item: Box::new(FieldType::Text),
        },
    ] {
        source.fields.insert(
            "key".into(),
            crate::Expression::Field {
                path: vec!["key".into()],
                value_type: kind,
            },
        );
        source.relationships[0].source_field = "key".into();
        assert!(source.validate().is_err());
    }
    source = model;
    source.relationships = vec![Relationship {
        name: "bad-name".into(),
        revision: 1,
        source_field: "label".into(),
        target: RelationshipTarget {
            model: source.name.clone(),
            revision: 1,
            field: "label".into(),
        },
        max_targets: 10,
        join: None,
    }];
    assert!(source.validate().is_err());
    let mut wire = serde_json::to_value(&source).unwrap();
    wire["relationships"][0]["name"] = "links".into();
    wire["relationships"][0]["sql"] = "SELECT 1".into();
    assert!(serde_json::from_value::<Model>(wire).is_err());
}

#[test]
fn declarations_are_versioned_typed_and_never_change_legacy_fingerprints() {
    let model = Catalog::parse(EXAMPLE).unwrap().models()[0].clone();
    let old = model.fingerprint().unwrap();
    let mut wire = serde_json::to_value(&model).unwrap();
    assert!(wire.get("relationships").is_none());
    wire["relationships"] = serde_json::json!([]);
    let round: Model = serde_json::from_value(wire).unwrap();
    assert_eq!(round.fingerprint().unwrap(), old);
    let field = model
        .fields
        .iter()
        .find(|(_, e)| matches!(e.output_type(), Ok(FieldType::Text)))
        .unwrap()
        .0
        .clone();
    let link = Relationship {
        name: "successors".into(),
        revision: 1,
        source_field: field.clone(),
        target: RelationshipTarget {
            model: model.name.clone(),
            revision: model.revision,
            field,
        },
        max_targets: 100,
        join: None,
    };
    let mut source = model.clone();
    source.relationships.push(link.clone());
    source.validate_relationship("successors", &model).unwrap();
    assert_ne!(source.fingerprint().unwrap(), old);
    source.relationships[0].revision = 2;
    assert_ne!(source.fingerprint().unwrap(), {
        let mut first = source.clone();
        first.relationships[0].revision = 1;
        first.fingerprint().unwrap()
    });
    let mut target = model.clone();
    target.revision += 1;
    assert!(source.validate_relationship("successors", &target).is_err());
    source.relationships.push(link);
    assert!(source.validate().is_err());
    source.relationships.pop();
    source.relationships[0].source_field = "missing".into();
    assert!(source.validate().is_err());
    source.relationships[0].source_field = model.fields.keys().next().unwrap().clone();
    source.relationships[0].max_targets = 101;
    assert!(source.validate().is_err());
}
