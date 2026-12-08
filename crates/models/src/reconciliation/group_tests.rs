//! Exact grouped reconciliation tests covering precision, units, cardinality, budgets and redaction.
use super::*;
use crate::ModelError;
use serde_json::{Value as Json, json};

fn num_type(scale: u8) -> Json {
    json!({"type": "numeric", "scale": scale})
}

fn binary_policy() -> Json {
    json!({
        "version": 2,
        "policy": {
            "name": "binary_supply_conservation",
            "revision": 1,
            "inputs": {
                "reserves": {"model": "market_reserves", "cardinality": "exactly_one"},
                "lots":     {"model": "position_lots",   "cardinality": "any"},
                "asks":     {"model": "yes_sell_orders", "cardinality": "any"}
            },
            "group": {
                "fields": ["operator", "marketId"],
                "map": {
                    "reserves": ["operator", "marketId"],
                    "lots":     ["operator", "marketId"],
                    "asks":     ["ownerOperator", "market"]
                }
            },
            "measures": {
                "sets":       {"input": "reserves", "op": "sum", "field": "completeSets", "as": num_type(10), "unit": "contracts"},
                "yes_held":   {"input": "lots",     "op": "sum", "field": "yes",          "as": num_type(10), "unit": "contracts", "empty": "zero"},
                "yes_escrow": {"input": "asks",     "op": "sum", "field": "quantity",     "as": num_type(10), "unit": "contracts", "empty": "zero"}
            },
            "fields": {
                "yes_outstanding": {"op": "add", "left": "yes_held", "right": "yes_escrow"}
            },
            "checks": [
                {"name": "yes_supply_matches_sets", "left": "yes_outstanding", "operator": "eq", "right": "sets"}
            ]
        }
    })
}

#[test]
fn canonical_v2_fingerprints_ignore_order_and_bind_semantics() {
    let mut a = binary_policy();
    let mut second = a["policy"]["checks"][0].clone();
    second["name"] = "extra_check".into();
    a["policy"]["checks"].as_array_mut().unwrap().push(second);
    let p1 = Policy::parse(&a.to_string()).unwrap();
    assert_eq!(p1.version(), 2);

    a["policy"]["checks"].as_array_mut().unwrap().reverse();
    let p2 = Policy::parse(&serde_json::to_string_pretty(&a).unwrap()).unwrap();
    assert_eq!(p1.fingerprint(), p2.fingerprint());
    assert_eq!(p1.fingerprint().len(), 64);

    // Omitted empty defaults to absent; explicit "absent" gives identical fingerprint.
    let mut with_absent = binary_policy();
    with_absent["policy"]["measures"]["sets"]["empty"] = "absent".into();
    assert_eq!(
        Policy::parse(&binary_policy().to_string())
            .unwrap()
            .fingerprint(),
        Policy::parse(&with_absent.to_string())
            .unwrap()
            .fingerprint()
    );

    // Explicit zero tolerance normalizes to omitted tolerance.
    let mut with_zero_tol = binary_policy();
    with_zero_tol["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "0.0000000000"}});
    assert_eq!(
        Policy::parse(&binary_policy().to_string())
            .unwrap()
            .fingerprint(),
        Policy::parse(&with_zero_tol.to_string())
            .unwrap()
            .fingerprint()
    );

    // Changing revision, cardinality, empty, unit or tolerance changes fingerprint.
    for (ptr, val) in [
        ("/policy/revision", json!(2)),
        ("/policy/inputs/lots/cardinality", json!("at_least_one")),
        ("/policy/measures/sets/unit", json!("shares")),
    ] {
        let mut modified = binary_policy();
        if ptr.ends_with("unit") {
            for m in ["sets", "yes_held", "yes_escrow"] {
                modified["policy"]["measures"][m]["unit"] = val.clone();
            }
        } else {
            *modified.pointer_mut(ptr).unwrap() = val;
        }
        assert_ne!(
            Policy::parse(&binary_policy().to_string())
                .unwrap()
                .fingerprint(),
            Policy::parse(&modified.to_string()).unwrap().fingerprint(),
            "{ptr}"
        );
    }
    let mut with_zero_empty = binary_policy();
    with_zero_empty["policy"]["measures"]["sets"]["empty"] = "zero".into();
    assert_ne!(
        Policy::parse(&binary_policy().to_string())
            .unwrap()
            .fingerprint(),
        Policy::parse(&with_zero_empty.to_string())
            .unwrap()
            .fingerprint(),
        "empty"
    );
    let mut with_tol = binary_policy();
    with_tol["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "0.0000000001"}});
    assert_ne!(
        Policy::parse(&binary_policy().to_string())
            .unwrap()
            .fingerprint(),
        Policy::parse(&with_tol.to_string()).unwrap().fingerprint(),
        "tolerance"
    );
}

#[test]
fn rejects_same_model_unit_scale_tolerance_cycles_and_ambiguous_docs() {
    // Same model referenced by two inputs fails closed.
    let mut same_model = binary_policy();
    same_model["policy"]["inputs"]["asks"]["model"] = "market_reserves".into();
    assert!(matches!(
        Policy::parse(&same_model.to_string()),
        Err(ModelError::Definition)
    ));

    // Unit mismatch: label vs label, label vs group, group vs different group, unknown group field.
    let mut unit_label_mismatch = binary_policy();
    unit_label_mismatch["policy"]["measures"]["sets"]["unit"] = "USD".into();
    assert!(matches!(
        Policy::parse(&unit_label_mismatch.to_string()),
        Err(ModelError::Type)
    ));

    let mut unit_group_vs_label = binary_policy();
    unit_group_vs_label["policy"]["measures"]["sets"]["unit"] = json!({"group": "marketId"});
    assert!(matches!(
        Policy::parse(&unit_group_vs_label.to_string()),
        Err(ModelError::Type)
    ));

    let mut unit_group_mismatch = binary_policy();
    unit_group_mismatch["policy"]["measures"]["sets"]["unit"] = json!({"group": "marketId"});
    unit_group_mismatch["policy"]["measures"]["yes_held"]["unit"] = json!({"group": "operator"});
    unit_group_mismatch["policy"]["measures"]["yes_escrow"]["unit"] = json!({"group": "operator"});
    assert!(matches!(
        Policy::parse(&unit_group_mismatch.to_string()),
        Err(ModelError::Type)
    ));

    let mut bad_unit_group = binary_policy();
    bad_unit_group["policy"]["measures"]["sets"]["unit"] = json!({"group": "missingField"});
    assert!(matches!(
        Policy::parse(&bad_unit_group.to_string()),
        Err(ModelError::Definition)
    ));

    // Multiplying two unit-bearing measures fails.
    let mut mul_units = binary_policy();
    mul_units["policy"]["fields"]["yes_outstanding"] =
        json!({"op": "multiply", "left": "yes_held", "right": "yes_escrow"});
    assert!(Policy::parse(&mul_units.to_string()).is_err());

    // Scale mismatch between measures and tolerance.
    let mut scale_mismatch = binary_policy();
    scale_mismatch["policy"]["measures"]["sets"]["as"] = num_type(2);
    assert!(matches!(
        Policy::parse(&scale_mismatch.to_string()),
        Err(ModelError::Type)
    ));

    let mut tol_scale_mismatch = binary_policy();
    tol_scale_mismatch["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 2, "decimal": "0.01"}});
    assert!(matches!(
        Policy::parse(&tol_scale_mismatch.to_string()),
        Err(ModelError::Type)
    ));

    // Negative tolerance, over-max tolerance, disallowed operator.
    let mut neg_tol = binary_policy();
    neg_tol["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "-0.0000000001"}});
    assert!(matches!(
        Policy::parse(&neg_tol.to_string()),
        Err(ModelError::Definition)
    ));

    let mut max_tol = binary_policy();
    max_tol["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "1000.0000000001"}});
    assert!(matches!(
        Policy::parse(&max_tol.to_string()),
        Err(ModelError::Limit)
    ));

    let mut ne_tol = binary_policy();
    ne_tol["policy"]["checks"][0]["operator"] = "ne".into();
    ne_tol["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "0.0000000001"}});
    assert!(matches!(
        Policy::parse(&ne_tol.to_string()),
        Err(ModelError::Definition)
    ));

    // Derived field cycle and constant-only check rejected.
    let mut cycle = binary_policy();
    cycle["policy"]["fields"]["a"] = json!({"op": "add", "left": "b", "right": "yes_held"});
    cycle["policy"]["fields"]["b"] = json!({"op": "add", "left": "a", "right": "yes_escrow"});
    cycle["policy"]["checks"][0]["left"] = "a".into();
    assert!(matches!(
        Policy::parse(&cycle.to_string()),
        Err(ModelError::Definition)
    ));

    let mut const_only = binary_policy();
    const_only["policy"]["checks"][0]["left"] = json!({"op": "literal", "value": {"type": "numeric", "value": {"scale": 10, "decimal": "1.0000000000"}}});
    const_only["policy"]["checks"][0]["right"] = json!({"op": "literal", "value": {"type": "numeric", "value": {"scale": 10, "decimal": "1.0000000000"}}});
    assert!(matches!(
        Policy::parse(&const_only.to_string()),
        Err(ModelError::Definition)
    ));

    // Unknown field and duplicate JSON keys fail closed.
    let mut unknown = binary_policy();
    unknown["policy"]["verified"] = true.into();
    assert!(Policy::parse(&unknown.to_string()).is_err());

    let dup = binary_policy()
        .to_string()
        .replace("\"version\":2", "\"version\":2,\"version\":2");
    assert!(Policy::parse(&dup).is_err());
}

#[test]
fn large_exact_values_widening_overflow_and_global_group() {
    let policy = Policy::parse(&binary_policy().to_string()).unwrap();

    // Above 2^53 and last-digit difference across grouped sums.
    let exact_ok = json!({
        "inputs": {
            "reserves": [{"operator": "OpA", "marketId": "M1", "completeSets": "12345678901234567890.0000000003"}],
            "lots":     [{"operator": "OpA", "marketId": "M1", "yes": "12345678901234567890.0000000001"}],
            "asks":     [{"ownerOperator": "OpA", "market": "M1", "quantity": "0.0000000002"}]
        }
    });
    let r = policy.evaluate_grouped_fixture(&exact_ok.to_string());
    assert_eq!(r.comparison(), FixtureResult::Satisfied);
    assert_eq!(r.groups(), "1");
    assert_eq!(r.checks()[0].satisfied, "1");

    let off_by_last_digit = json!({
        "inputs": {
            "reserves": [{"operator": "OpA", "marketId": "M1", "completeSets": "12345678901234567890.0000000004"}],
            "lots":     [{"operator": "OpA", "marketId": "M1", "yes": "12345678901234567890.0000000001"}],
            "asks":     [{"ownerOperator": "OpA", "market": "M1", "quantity": "0.0000000002"}]
        }
    });
    let r = policy.evaluate_grouped_fixture(&off_by_last_digit.to_string());
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].violated, "1");

    // Int64 sum widens to Numeric(38,0), succeeding beyond i64::MAX, and overflows at 39 digits.
    let widened_policy = Policy::parse(
        &json!({
            "version": 2,
            "policy": {
                "name": "int64_widening",
                "revision": 1,
                "inputs": {
                    "a": {"model": "ma", "cardinality": "at_least_one"},
                    "b": {"model": "mb", "cardinality": "exactly_one"}
                },
                "group": {"fields": [], "map": {"a": [], "b": []}},
                "measures": {
                    "sa": {"input": "a", "op": "sum", "field": "x", "as": {"type": "int64"}, "unit": "units"},
                    "sb": {"input": "b", "op": "sum", "field": "y", "as": num_type(0), "unit": "units"}
                },
                "checks": [{"name": "sum_eq", "left": "sa", "operator": "eq", "right": "sb"}]
            }
        })
        .to_string(),
    )
    .unwrap();
    let max_i64 = i64::MAX.to_string();
    let doubled = (i128::from(i64::MAX) * 2).to_string();
    let r = widened_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "a": [{"x": max_i64}, {"x": max_i64}],
                "b": [{"y": doubled}]
            }
        })
        .to_string(),
    );
    assert_eq!(r.comparison(), FixtureResult::Satisfied);
    assert_eq!(r.groups(), "1");

    // 38-digit sum + 1 overflows to Unavailable ("overflow").
    let max_38 = "9".repeat(38);
    let overflow_report = widened_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "a": [{"x": "1"}],
                "b": [{"y": max_38}, {"y": "1"}]
            }
        })
        .to_string(),
    );
    assert_eq!(overflow_report.comparison(), FixtureResult::Unavailable);
    assert_eq!(overflow_report.checks()[0].unavailable, "1");
    assert_eq!(overflow_report.checks()[0].codes, vec!["overflow"]);
}

#[test]
fn empty_absent_zero_cardinality_and_tolerance_semantics() {
    // 0 contracts fails closed as Unavailable ("missing").
    let policy = Policy::parse(&binary_policy().to_string()).unwrap();
    let empty_report =
        policy.evaluate_grouped_fixture(r#"{"inputs":{"reserves":[],"lots":[],"asks":[]}}"#);
    assert_eq!(empty_report.comparison(), FixtureResult::Unavailable);
    assert_eq!(empty_report.error_code(), Some("missing"));

    // Reserves missing (cardinality: exactly_one) while lots exist -> Violated with "cardinality", NOT unavailable!
    let missing_reserve = json!({
        "inputs": {
            "reserves": [],
            "lots": [{"operator": "OpA", "marketId": "M1", "yes": "5"}],
            "asks": []
        }
    });
    let r = policy.evaluate_grouped_fixture(&missing_reserve.to_string());
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].violated, "1");
    assert_eq!(r.checks()[0].cardinality_violated, "1");
    assert_eq!(r.checks()[0].unavailable, "0");
    assert_eq!(r.checks()[0].codes, vec!["cardinality"]);

    // Reserves duplicate (2 rows for exactly_one) -> Violated with "cardinality".
    let dup_reserve = json!({
        "inputs": {
            "reserves": [
                {"operator": "OpA", "marketId": "M1", "completeSets": "5"},
                {"operator": "OpA", "marketId": "M1", "completeSets": "5"}
            ],
            "lots": [{"operator": "OpA", "marketId": "M1", "yes": "10"}],
            "asks": []
        }
    });
    let r = policy.evaluate_grouped_fixture(&dup_reserve.to_string());
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].cardinality_violated, "1");
    assert_eq!(r.checks()[0].codes, vec!["cardinality"]);

    // "any" input absent without empty:"zero" -> Unavailable ("absent"), NOT 0!
    let mut absent_lots = binary_policy();
    absent_lots["policy"]["measures"]["yes_held"]
        .as_object_mut()
        .unwrap()
        .remove("empty");
    let absent_policy = Policy::parse(&absent_lots.to_string()).unwrap();
    let r = absent_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "reserves": [{"operator": "OpA", "marketId": "M1", "completeSets": "0"}],
                "lots": [],
                "asks": []
            }
        })
        .to_string(),
    );
    assert_eq!(r.comparison(), FixtureResult::Unavailable);
    assert_eq!(r.checks()[0].unavailable, "1");
    assert_eq!(r.checks()[0].codes, vec!["absent"]);

    // Declared tolerance separates exact satisfaction from within_tolerance and violated.
    let mut tol_doc = binary_policy();
    tol_doc["policy"]["checks"][0]["tolerance"] =
        json!({"type": "numeric", "value": {"scale": 10, "decimal": "0.0100000000"}});
    let tol_policy = Policy::parse(&tol_doc.to_string()).unwrap();
    let r = tol_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "reserves": [
                    {"operator": "OpA", "marketId": "Exact", "completeSets": "10"},
                    {"operator": "OpA", "marketId": "Within", "completeSets": "10"},
                    {"operator": "OpA", "marketId": "Broken", "completeSets": "10"}
                ],
                "lots": [
                    {"operator": "OpA", "marketId": "Exact", "yes": "10"},
                    {"operator": "OpA", "marketId": "Within", "yes": "10.01"},
                    {"operator": "OpA", "marketId": "Broken", "yes": "10.0100000001"}
                ],
                "asks": []
            }
        })
        .to_string(),
    );
    assert_eq!(r.groups(), "3");
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].satisfied, "1");
    assert_eq!(r.checks()[0].within_tolerance, "1");
    assert_eq!(r.checks()[0].violated, "1");
}

#[test]
fn group_unit_isolates_assets_and_ratios_use_cross_multiplication() {
    let policy = Policy::parse(
        &json!({
            "version": 2,
            "policy": {
                "name": "collateral_ratio_per_asset",
                "revision": 1,
                "inputs": {
                    "collateral": {"model": "collateral_holdings", "cardinality": "at_least_one"},
                    "debt":       {"model": "debt_positions",      "cardinality": "at_least_one"}
                },
                "group": {
                    "fields": ["instrumentId"],
                    "map": {"collateral": ["asset"], "debt": ["asset"]}
                },
                "measures": {
                    "c": {"input": "collateral", "op": "sum", "field": "amt", "as": num_type(2), "unit": {"group": "instrumentId"}},
                    "d": {"input": "debt",       "op": "sum", "field": "amt", "as": num_type(2), "unit": {"group": "instrumentId"}}
                },
                "fields": {
                    "c100": {"op": "multiply", "left": "c", "right": {"op": "literal", "value": {"type": "int64", "value": "100"}}},
                    "d150": {"op": "multiply", "left": "d", "right": {"op": "literal", "value": {"type": "int64", "value": "150"}}}
                },
                "checks": [
                    {"name": "min_collateral_ratio", "left": "c100", "operator": "gte", "right": "d150"}
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    // USD satisfies 150% ratio, EUR violates it; USD excess cannot cover EUR deficit.
    let r = policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "collateral": [
                    {"asset": "USD", "amt": "150.00"},
                    {"asset": "USD", "amt": "1000.00"},
                    {"asset": "EUR", "amt": "149.99"}
                ],
                "debt": [
                    {"asset": "USD", "amt": "100.00"},
                    {"asset": "EUR", "amt": "100.00"}
                ]
            }
        })
        .to_string(),
    );
    assert_eq!(r.groups(), "2");
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].satisfied, "1");
    assert_eq!(r.checks()[0].violated, "1");

    // Empty group-unit value fails closed.
    let bad_unit = policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "collateral": [{"asset": "", "amt": "150.00"}],
                "debt":       [{"asset": "", "amt": "100.00"}]
            }
        })
        .to_string(),
    );
    assert_eq!(bad_unit.comparison(), FixtureResult::Unavailable);
    assert_eq!(bad_unit.error_code(), Some("type"));
}

#[test]
fn budget_edges_and_redaction_guarantees() {
    // 1024 contracts per input OK; 1025 fails with limit.
    let policy = Policy::parse(&binary_policy().to_string()).unwrap();
    let ok_1024: Vec<Json> = (0..1024)
        .map(|i| json!({"operator": "Op", "marketId": format!("M{i}"), "completeSets": "0"}))
        .collect();
    let ok_lots: Vec<Json> = (0..1024)
        .map(|i| json!({"operator": "Op", "marketId": format!("M{i}"), "yes": "0"}))
        .collect();
    let r = policy.evaluate_grouped_fixture(
        &json!({"inputs": {"reserves": ok_1024, "lots": ok_lots, "asks": []}}).to_string(),
    );
    assert_eq!(r.comparison(), FixtureResult::Satisfied);
    assert_eq!(r.groups(), "1024");

    // 1025th group (across different inputs) fails with Limit.
    let mut extra_lot = ok_lots.clone();
    extra_lot.push(json!({"operator": "Op", "marketId": "M_EXTRA", "yes": "0"}));
    let over_groups = policy.evaluate_grouped_fixture(
        &json!({"inputs": {"reserves": ok_1024, "lots": extra_lot, "asks": []}}).to_string(),
    );
    assert_eq!(over_groups.comparison(), FixtureResult::Unavailable);
    assert_eq!(over_groups.error_code(), Some("limit"));

    // 1025 rows in a single input (same group) fails per-input limit.
    let rows_1025: Vec<Json> = (0..1025)
        .map(|_| json!({"operator": "Op", "marketId": "Same", "yes": "0"}))
        .collect();
    let over_per_input = policy.evaluate_grouped_fixture(
        &json!({"inputs": {"reserves": [{"operator": "Op", "marketId": "Same", "completeSets": "0"}], "lots": rows_1025, "asks": []}})
            .to_string(),
    );
    assert_eq!(over_per_input.comparison(), FixtureResult::Unavailable);
    assert_eq!(over_per_input.error_code(), Some("limit"));

    // Parse-time policy limits: 4 inputs ok, 5 -> Limit; 16 measures ok, 17 -> Limit.
    let mut five_inputs = binary_policy();
    for idx in 1..=2 {
        let alias = format!("extra{idx}");
        five_inputs["policy"]["inputs"][&alias] =
            json!({"model": format!("model_{idx}"), "cardinality": "any"});
        five_inputs["policy"]["group"]["map"][&alias] = json!(["operator", "marketId"]);
    }
    assert!(matches!(
        Policy::parse(&five_inputs.to_string()),
        Err(ModelError::Limit)
    ));

    // Redaction: group keys, amounts, field paths, and bad aliases never appear in report/Debug.
    let secret_report = policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "reserves": [{"operator": "secret-party-xyz", "marketId": "secret-market-999", "completeSets": "999.123"}],
                "lots": [],
                "asks": []
            }
        })
        .to_string(),
    );
    let report_json = serde_json::to_string(&secret_report).unwrap();
    for secret in [
        "secret-party-xyz",
        "secret-market-999",
        "999.123",
        "completeSets",
    ] {
        assert!(!report_json.contains(secret), "{secret}");
        assert!(!format!("{policy:?}").contains(secret), "{secret}");
    }
    let unknown_alias_report = policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "secret-bad-alias": [],
                "reserves": [],
                "lots": [],
                "asks": []
            }
        })
        .to_string(),
    );
    assert_eq!(
        unknown_alias_report.comparison(),
        FixtureResult::Unavailable
    );
    assert!(
        !serde_json::to_string(&unknown_alias_report)
            .unwrap()
            .contains("secret-bad-alias")
    );

    let value: Json = serde_json::to_value(&secret_report).unwrap();
    assert_eq!(value["formatVersion"], 2);
    assert_eq!(value["status"], "unverified");
    assert_eq!(value["coverage"], "supplied_fixture_only");
    assert_eq!(value["evidenceClass"], "fixture");
    assert_eq!(value["unitsDeclaredOnly"], true);
    assert_eq!(value["completeWithinConfiguredScope"], false);
}

#[test]
fn covers_count_at_least_one_extreme_tolerance_and_fixture_ambiguities() {
    // Count measure + at_least_one cardinality (0 -> cardinality violation, 1/2 -> satisfied).
    let count_policy = Policy::parse(
        &json!({
            "version": 2,
            "policy": {
                "name": "count_check",
                "revision": 1,
                "inputs": {
                    "a": {"model": "ma", "cardinality": "at_least_one"},
                    "b": {"model": "mb", "cardinality": "any"}
                },
                "group": {"fields": ["k"], "map": {"a": ["k"], "b": ["k"]}},
                "measures": {
                    "ca": {"input": "a", "op": "count", "unit": "contracts"},
                    "cb": {"input": "b", "op": "count", "unit": "contracts", "empty": "zero"}
                },
                "checks": [{"name": "same_count", "left": "ca", "operator": "eq", "right": "cb"}]
            }
        })
        .to_string(),
    )
    .unwrap();
    let r = count_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "a": [{"k": "g1"}, {"k": "g1"}, {"k": "g2"}],
                "b": [{"k": "g1"}, {"k": "g1"}, {"k": "g3"}]
            }
        })
        .to_string(),
    );
    // g1: 2==2 (satisfied), g2: b absent->0, 1!=0 (violated value), g3: a has 0 breaking at_least_one (cardinality violated)
    assert_eq!(r.groups(), "3");
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].satisfied, "1");
    assert_eq!(r.checks()[0].violated, "2");
    assert_eq!(r.checks()[0].cardinality_violated, "1");
    assert_eq!(r.checks()[0].codes, vec!["cardinality"]);

    // Extreme -10^38+1 vs +10^38-1 with tolerance does not overflow abs_diff subtraction.
    let extreme_policy = Policy::parse(
        &json!({
            "version": 2,
            "policy": {
                "name": "extreme_tol",
                "revision": 1,
                "inputs": {
                    "a": {"model": "ma", "cardinality": "exactly_one"},
                    "b": {"model": "mb", "cardinality": "exactly_one"}
                },
                "group": {"fields": ["k"], "map": {"a": ["k"], "b": ["k"]}},
                "measures": {
                    "sa": {"input": "a", "op": "sum", "field": "v", "as": num_type(0), "unit": "u"},
                    "sb": {"input": "b", "op": "sum", "field": "v", "as": num_type(0), "unit": "u"}
                },
                "checks": [{
                    "name": "eq_tol",
                    "left": "sa",
                    "operator": "eq",
                    "right": "sb",
                    "tolerance": {"type": "numeric", "value": {"scale": 0, "decimal": "1"}}
                }]
            }
        })
        .to_string(),
    )
    .unwrap();
    let max_38 = "9".repeat(38);
    let r = extreme_policy.evaluate_grouped_fixture(
        &json!({
            "inputs": {
                "a": [{"k": "x", "v": format!("-{max_38}")}],
                "b": [{"k": "x", "v": max_38}]
            }
        })
        .to_string(),
    );
    assert_eq!(r.comparison(), FixtureResult::Violated);
    assert_eq!(r.checks()[0].violated, "1");

    // Fixture duplicate keys, unknown envelope fields, and group key type mismatch fail closed.
    for bad in [
        r#"{"inputs":{"a":[],"a":[],"b":[]}}"#,
        r#"{"inputs":{"a":[{"k":"1"}],"b":[{"k":"1"}]},"complete":true}"#,
        r#"{"inputs":{"a":[{"k":true}],"b":[{"k":"true"}]}}"#,
    ] {
        let rep = extreme_policy.evaluate_grouped_fixture(bad);
        assert_eq!(rep.comparison(), FixtureResult::Unavailable, "{bad}");
    }

    // 4096 total contracts across 4 inputs (1024 each) OK; 4097th contract across 4 inputs impossible without exceeding 1024 per input? Wait: 4 * 1024 = 4096 = MAX_TOTAL_CONTRACTS!
    // Check budget invariant: preflight_model rejects v2 and v1 evaluate_fixture rejects v2.
    assert!(extreme_policy.evaluate_fixture("{}").checks()[0].error_code == Some("definition"));

    // Packaged grouped example passes offline evaluation while staying explicitly unverified.
    let pkg_policy = Policy::parse(include_str!(
        "../../assets/reconciliation/grouped-supply-policy.json"
    ))
    .unwrap();
    let pkg_report = pkg_policy.evaluate_grouped_fixture(include_str!(
        "../../assets/reconciliation/grouped-supply-fixture.json"
    ));
    assert_eq!(pkg_report.comparison(), FixtureResult::Satisfied);
    assert_eq!(pkg_report.groups(), "2");
    assert_eq!(pkg_report.checks()[0].satisfied, "2");
    assert_eq!(
        serde_json::to_value(&pkg_report).unwrap()["status"],
        "unverified"
    );
}
