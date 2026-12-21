use super::*;
use async_graphql::parser::{
    parse_schema,
    types::{TypeKind, TypeSystemDefinition},
};
use cantongrid_models::Catalog;

/// Compare public type/argument signatures, ignoring SDL formatting and built-in definitions.
fn signatures(sdl: &str) -> BTreeMap<String, Vec<String>> {
    parse_schema(sdl)
        .unwrap()
        .definitions
        .into_iter()
        .filter_map(|definition| {
            let TypeSystemDefinition::Type(definition) = definition else {
                return None;
            };
            let mut fields: Vec<_> = match definition.node.kind {
                TypeKind::Object(object) => object
                    .fields
                    .into_iter()
                    .map(|field| {
                        let mut args: Vec<_> = field
                            .node
                            .arguments
                            .into_iter()
                            .map(|arg| format!("{}:{}", arg.node.name.node, arg.node.ty.node))
                            .collect();
                        args.sort();
                        format!(
                            "{}({}):{}",
                            field.node.name.node,
                            args.join(","),
                            field.node.ty.node
                        )
                    })
                    .collect(),
                TypeKind::InputObject(input) => input
                    .fields
                    .into_iter()
                    .map(|field| format!("{}:{}", field.node.name.node, field.node.ty.node))
                    .collect(),
                TypeKind::Enum(enumeration) => enumeration
                    .values
                    .into_iter()
                    .map(|value| value.node.value.node.to_string())
                    .collect(),
                _ => return None,
            };
            fields.sort();
            Some((definition.node.name.node.to_string(), fields))
        })
        .collect()
}

#[test]
fn offline_generated_inputs_match_served_schema_for_every_scalar_and_alias() {
    let mut fields = serde_json::Map::new();
    for (name, kind) in [
        ("price", serde_json::json!({"type":"numeric","scale":2})),
        (
            "flag",
            serde_json::json!({"type":"optional","item":{"type":"bool"}}),
        ),
        ("sequence", serde_json::json!({"type":"int64"})),
        ("owner", serde_json::json!({"type":"party"})),
        ("label", serde_json::json!({"type":"text"})),
    ] {
        fields.insert(
            name.into(),
            serde_json::json!({"op":"field","path":[name],"as":kind}),
        );
    }
    let catalog = Catalog::parse(&serde_json::json!({"version":1,"models":[{"name":"quotes","revision":1,"template":{"package_id":"0".repeat(64),"module":"Example","entity":"Quote"},"fields":fields}]}).to_string()).unwrap();
    let model = catalog.models()[0].clone();
    let binding = BoundModel {
        namespace: "demo".into(),
        fingerprint: model.fingerprint().unwrap(),
        model,
    };
    let mut alias = binding.clone();
    alias.namespace = "alias".into();
    let actual = signatures(&schema(&[binding, alias]).unwrap().sdl());
    for (name, expected) in signatures(&catalog.graphql_schema().unwrap()) {
        assert_eq!(
            actual.get(&name),
            Some(&expected),
            "schema mismatch: {name}"
        );
    }
}
#[test]
fn aggregate_generated_outputs_match_served_schema_and_aliases() {
    let mut doc = serde_json::json!({"version":1,"models":[{"name":"records","revision":1,
        "template":{"package_id":"0".repeat(64),"module":"Example","entity":"Record"},
        "fields":{"state":{"op":"field","path":["state"],"as":{"type":"text"}},
            "amount":{"op":"field","path":["amount"],"as":{"type":"numeric","scale":10}},
            "sequence":{"op":"field","path":["sequence"],"as":{"type":"int64"}}}}]});
    doc["models"][0]["aggregation"] = serde_json::json!({"group_by":["state"],"measures":{
        "contracts":{"op":"count"},"total":{"op":"sum","field":"amount"},"units":{"op":"sum","field":"sequence"}}});
    doc["models"][0]["relationships"] = serde_json::json!([{"name":"related","revision":1,"source_field":"state","target":{"model":"records","revision":1,"field":"state"},"max_targets":100}]);
    doc["models"][0]["relationships"][0]["join"] = serde_json::json!({"kind":"inner","source_fields":["state"],"target_fields":["amount","sequence"]});
    let catalog = Catalog::parse(&doc.to_string()).unwrap();
    let model = catalog.models()[0].clone();
    let binding = BoundModel {
        namespace: "aggregate".into(),
        fingerprint: model.fingerprint().unwrap(),
        model,
    };
    let mut alias = binding.clone();
    alias.namespace = "alias".into();
    let actual = signatures(&schema(&[binding, alias]).unwrap().sdl());
    for (name, expected) in signatures(&catalog.graphql_schema().unwrap()) {
        assert_eq!(
            actual.get(&name),
            Some(&expected),
            "aggregate schema mismatch: {name}"
        );
    }
}
#[test]
fn joined_target_types_are_distinct_across_namespace_aliases() {
    let mut target = serde_json::json!({"version":1,"models":[{"name":"children","revision":1,"template":{"package_id":"0".repeat(64),"module":"Example","entity":"Child"},"fields":{"label":{"op":"field","path":["label"],"as":{"type":"text"}},"amount":{"op":"field","path":["amount"],"as":{"type":"numeric","scale":10}},"note":{"op":"field","path":["note"],"as":{"type":"optional","item":{"type":"text"}}}}}]});
    target["models"][0]["name"] = "children".into();
    let mut source = target["models"][0].clone();
    source["name"] = "parents".into();
    source["relationships"] = serde_json::json!([{"name":"related","revision":1,"source_field":"label","target":{"model":"children","revision":1,"field":"label"},"max_targets":10,"join":{"kind":"inner","source_fields":["label"],"target_fields":["amount","note"]}}]);
    target["models"].as_array_mut().unwrap().push(source);
    let first = Catalog::parse(&target.to_string()).unwrap();
    target["models"][0]["fields"]["amount"]["as"] = serde_json::json!({"type":"text"});
    let second = Catalog::parse(&target.to_string()).unwrap();
    let mut bindings = Vec::new();
    for (namespace, catalog) in [("one", &first), ("two", &second)] {
        for model in catalog.models() {
            bindings.push(BoundModel {
                namespace: namespace.into(),
                model: model.clone(),
                fingerprint: model.fingerprint().unwrap(),
            });
        }
    }
    let actual = signatures(&schema(&bindings).unwrap().sdl());
    for catalog in [&first, &second] {
        for (name, expected) in signatures(&catalog.graphql_schema().unwrap()) {
            if name == "Query" {
                for field in expected {
                    assert!(actual[&name].contains(&field));
                }
            } else {
                assert_eq!(actual.get(&name), Some(&expected), "{name}");
            }
        }
    }
}
