//! Offline compatibility tests use only synthetic catalog and policy definitions.
use super::Policy;
use crate::{Catalog, ModelError};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

const POLICY: &str = include_str!("../../assets/reconciliation/grouped-supply-policy.json");
const MODELS: &str = include_str!("../../assets/reconciliation/grouped-supply-models.json");
const BINDINGS: &str = include_str!("../../assets/reconciliation/grouped-supply-bindings.json");

fn bindings() -> BTreeMap<String, String> {
    serde_json::from_str(BINDINGS).unwrap()
}

fn catalog(document: &Json) -> Catalog {
    Catalog::parse(&document.to_string()).unwrap()
}

#[test]
fn grouped_preflight_reports_exact_bindings_without_source_or_model_values() {
    let policy = Policy::parse(POLICY).unwrap();
    let catalog = Catalog::parse(MODELS).unwrap();
    let result = policy
        .preflight_grouped_models("example-org", &catalog, &bindings())
        .unwrap();
    assert_eq!(result.fingerprint().len(), 64);
    let debug = format!("{result:?}");
    let result = serde_json::to_value(result).unwrap();
    assert_eq!(result["formatVersion"], 2);
    assert_eq!(result["policy"]["fingerprint"], policy.fingerprint());
    assert_eq!(result["status"], "schema_compatible");
    assert_eq!(result["sourceAccess"], "not_performed");
    assert_eq!(result["activeBindingChecked"], false);
    for (alias, name) in bindings() {
        let model = catalog
            .models()
            .iter()
            .find(|model| model.name == name)
            .unwrap();
        assert_eq!(
            result["models"][&alias],
            json!({
                "namespace": "example-org",
                "name": name,
                "revision": "1",
                "fingerprint": model.fingerprint().unwrap(),
            })
        );
        assert_eq!(result["referencedFields"][&alias], 3);
    }
    for text in [debug, result.to_string()] {
        for private in ["SyntheticReconciliation", "completeSets", "ownerOperator"] {
            assert!(!text.contains(private));
        }
    }
}

#[test]
fn grouped_fingerprint_uses_all_selected_models_and_ignores_catalog_order() {
    let policy = Policy::parse(POLICY).unwrap();
    let mut document: Json = serde_json::from_str(MODELS).unwrap();
    let bindings = bindings();
    let fingerprint = |namespace: &str, models: &Json| {
        policy
            .preflight_grouped_models(namespace, &catalog(models), &bindings)
            .unwrap()
            .fingerprint()
            .to_owned()
    };
    let original = fingerprint("example", &document);
    assert_ne!(fingerprint("another", &document), original);
    document["models"].as_array_mut().unwrap().reverse();
    assert_eq!(fingerprint("example", &document), original);
    for index in 0..bindings.len() {
        let mut revised = document.clone();
        let model = &mut revised["models"][index];
        let field = if model["name"] == "yes_sell_orders" {
            "market"
        } else {
            "marketId"
        };
        model["filter"] =
            json!({"field":field, "equals":{"type":"text", "value":"filtered_market"}});
        assert_ne!(fingerprint("example", &revised), original);
    }
    let mut unrelated = document["models"][0].clone();
    unrelated["name"] = "unrelated".into();
    document["models"].as_array_mut().unwrap().push(unrelated);
    assert_eq!(fingerprint("example", &document), original);
}

#[test]
fn grouped_preflight_rejects_missing_optional_and_inexact_fields() {
    let policy = Policy::parse(POLICY).unwrap();
    let document: Json = serde_json::from_str(MODELS).unwrap();
    let run = |doc: &Json| {
        policy
            .preflight_grouped_models("example", &catalog(doc), &bindings())
            .unwrap_err()
    };
    for field in ["market", "quantity"] {
        let mut missing = document.clone();
        missing["models"][2]["fields"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert_eq!(run(&missing), ModelError::Missing);
    }
    for (field, kind) in [
        ("market", json!({"type":"optional","item":{"type":"text"}})),
        ("market", json!({"type":"party"})),
        ("quantity", json!({"type":"numeric","scale":9})),
        ("quantity", json!({"type":"int64"})),
        (
            "quantity",
            json!({"type":"optional","item":{"type":"numeric","scale":10}}),
        ),
    ] {
        let mut incompatible = document.clone();
        incompatible["models"][2]["fields"][field]["as"] = kind;
        assert_eq!(run(&incompatible), ModelError::Type);
    }
}

#[test]
fn grouped_keys_match_exact_scales_and_units_require_text_or_party() {
    let mut definition: Json = serde_json::from_str(POLICY).unwrap();
    let mut document: Json = serde_json::from_str(MODELS).unwrap();
    for (model, field) in [(0, "marketId"), (1, "marketId"), (2, "market")] {
        document["models"][model]["fields"][field]["as"] = json!({"type":"numeric","scale":6});
    }
    let policy = Policy::parse(POLICY).unwrap();
    let bindings = bindings();
    assert!(
        policy
            .preflight_grouped_models("example", &catalog(&document), &bindings)
            .is_ok()
    );
    let mut wrong_scale = document.clone();
    wrong_scale["models"][2]["fields"]["market"]["as"]["scale"] = 5.into();
    assert_eq!(
        policy
            .preflight_grouped_models("example", &catalog(&wrong_scale), &bindings)
            .unwrap_err(),
        ModelError::Type
    );

    for measure in definition["policy"]["measures"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        measure["unit"] = json!({"group":"marketId"});
    }
    let unit_policy = Policy::parse(&definition.to_string()).unwrap();
    assert_eq!(
        unit_policy
            .preflight_grouped_models("example", &catalog(&document), &bindings)
            .unwrap_err(),
        ModelError::Type
    );
    let text_catalog = Catalog::parse(MODELS).unwrap();
    assert!(
        unit_policy
            .preflight_grouped_models("example", &text_catalog, &bindings)
            .is_ok()
    );
}

#[test]
fn grouped_preflight_rejects_invalid_selection_and_duplicate_templates() {
    let policy = Policy::parse(POLICY).unwrap();
    let document: Json = serde_json::from_str(MODELS).unwrap();
    let selected = catalog(&document);
    let mut missing = bindings();
    missing.remove("lots");
    let mut unknown = bindings();
    unknown.remove("lots");
    unknown.insert("unrecognized".into(), "position_lots".into());
    let mut redirected = bindings();
    redirected.insert("lots".into(), "yes_sell_orders".into());
    for invalid in [missing, unknown, redirected] {
        assert_eq!(
            policy
                .preflight_grouped_models("example", &selected, &invalid)
                .unwrap_err(),
            ModelError::Definition
        );
    }
    let valid = bindings();
    assert_eq!(
        policy
            .preflight_grouped_models("../invalid", &selected, &valid)
            .unwrap_err(),
        ModelError::Definition
    );
    let mut missing_model = document.clone();
    missing_model["models"].as_array_mut().unwrap().pop();
    assert_eq!(
        policy
            .preflight_grouped_models("example", &catalog(&missing_model), &valid)
            .unwrap_err(),
        ModelError::Missing
    );
    let mut overlapping = document;
    overlapping["models"][1]["template"] = overlapping["models"][0]["template"].clone();
    assert_eq!(
        policy
            .preflight_grouped_models("example", &catalog(&overlapping), &valid)
            .unwrap_err(),
        ModelError::Definition
    );
}
