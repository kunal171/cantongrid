#!/usr/bin/env python3
"""Probe whether grouped fixture results detect an entirely missing market."""

import argparse
from copy import deepcopy
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


EXAMPLES = Path(__file__).resolve().parent.parent


def cases(baseline):
    """Change one synthetic property at a time, keeping the same policy."""
    yield "baseline", baseline, ("satisfied", 2, "complete")

    missing_market = deepcopy(baseline)
    # The zero market appears only in reserves. Removing it erases the whole group.
    missing_market["inputs"]["reserves"].pop()
    yield "missing_market", missing_market, ("satisfied", 1, "unavailable")

    replaced_market = deepcopy(baseline)
    replaced_market["inputs"]["reserves"][-1]["marketId"] = "market_3"
    yield "replaced_market", replaced_market, ("satisfied", 2, "unavailable")

    missing_reserve = deepcopy(baseline)
    # This market still appears in positions and orders, so cardinality can fail.
    missing_reserve["inputs"]["reserves"].pop(0)
    yield "missing_reserve", missing_reserve, ("violated", 2, "complete")

    changed_amount = deepcopy(baseline)
    changed_amount["inputs"]["asks"][0]["quantity"] = "3.0000000001"
    yield "one_unit_drift", changed_amount, ("violated", 2, "complete")

    empty = {"inputs": {alias: [] for alias in baseline["inputs"]}}
    yield "empty_snapshot", empty, ("unavailable", 0, "unavailable")


def inventory_result(inputs, group_map, expected_groups):
    """Compare synthetic keys against a declared inventory, independently of counts."""
    observed = {
        tuple(row[field] for field in group_map[alias])
        for alias, rows in inputs.items()
        for row in rows
    }
    return "complete" if observed == expected_groups else "unavailable"


def read_cli(binary, *arguments):
    """Run an offline command and decode its JSON response."""
    output = subprocess.run([binary, *arguments], check=True, capture_output=True, text=True)
    return json.loads(output.stdout)


def compare_model_revisions(binary, policy_path, baseline, temporary):
    """Hold inputs and policy fixed while a filter changes the projection."""
    catalog_path = EXAMPLES / "grouped-supply-models.json"
    bindings_path = EXAMPLES / "grouped-supply-bindings.json"
    catalog = json.loads(catalog_path.read_text())
    reserve_model = next(model for model in catalog["models"] if model["name"] == "market_reserves")
    reserve_model["revision"] = 2
    reserve_model["filter"] = {"field": "marketId", "equals": {"type": "text", "value": "market_1"}}
    candidate_path = temporary / "candidate.json"
    candidate_path.write_text(json.dumps(catalog))

    results = []
    for path in (catalog_path, candidate_path):
        preflight = read_cli(
            binary, "reconcile", "preflight", policy_path, path, "example-org",
            "--bindings", bindings_path,
        )["preflight"]
        assert preflight["status"] == "schema_compatible"
        matched = 0
        # Preview the same two inputs. The candidate's field types are unchanged.
        payload_path = temporary / "reserve.json"
        for row in baseline["inputs"]["reserves"]:
            payload_path.write_text(json.dumps(row))
            preview = read_cli(binary, "models", "preview", path, "market_reserves", payload_path)
            matched += int(preview["matched"])
        results.append((preflight["fingerprint"], matched))

    (previous_fingerprint, previous_count), (candidate_fingerprint, candidate_count) = results
    assert (previous_count, candidate_count) == (2, 1)
    assert previous_fingerprint != candidate_fingerprint
    return {
        "bothSchemaCompatible": True,
        "fingerprintChanged": True,
        "matchedReservesBefore": previous_count,
        "matchedReservesAfter": candidate_count,
    }


def run(binary):
    policy_path = EXAMPLES / "grouped-supply-policy.json"
    group_map = json.loads(policy_path.read_text())["policy"]["group"]["map"]
    baseline = json.loads((EXAMPLES / "grouped-supply-fixture.json").read_text())
    # A separate declaration for this experiment. In production the inventory
    # would need its own authority and provenance at the evaluation boundary.
    expected_groups = {
        ("synthetic_operator", "market_1"),
        ("synthetic_operator", "market_2"),
    }
    results = []
    with TemporaryDirectory(prefix="cantongrid-coverage-") as temporary:
        fixture_path = Path(temporary) / "fixture.json"
        for name, fixture, expected in cases(baseline):
            fixture_path.write_text(json.dumps(fixture))
            report = read_cli(binary, "reconcile", "evaluate", policy_path, fixture_path)["report"]
            comparison = report["comparison"]
            groups = int(report.get("groups") or 0)
            coverage = inventory_result(fixture["inputs"], group_map, expected_groups)
            if (comparison, groups, coverage) != expected:
                raise SystemExit(f"{name}: expected {expected}, got {(comparison, groups, coverage)}")
            public_result = comparison if coverage == "complete" else "unavailable"
            results.append({
                "case": name,
                "fixtureComparison": comparison,
                "observedGroups": groups,
                "inventoryCoverage": coverage,
                "comparisonWithInventory": public_result,
            })
        model_change = compare_model_revisions(binary, policy_path, baseline, Path(temporary))
    return {"evidenceClass": "synthetic_fixture", "cases": results, "modelChange": model_change}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="cantongrid")
    print(json.dumps(run(parser.parse_args().cli), indent=2))
