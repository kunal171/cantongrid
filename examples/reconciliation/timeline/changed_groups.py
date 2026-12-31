#!/usr/bin/env python3
"""Compare rechecking changed groups with a full grouped-policy evaluation."""

import argparse
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from fixture import EXAMPLES, evaluate

GROUPS = 64
ROUNDS = 12
COUNTERS = ("satisfied", "violated", "unavailable", "withinTolerance", "cardinalityViolated")


def create_groups():
    """Create disjoint complete groups from the nonzero market in the sample."""
    policy = json.loads((EXAMPLES / "grouped-supply-policy.json").read_text())["policy"]
    baseline = json.loads((EXAMPLES / "grouped-supply-fixture.json").read_text())["inputs"]
    market_keys = {alias: fields[1] for alias, fields in policy["group"]["map"].items()}
    groups = {}
    for index in range(GROUPS):
        name = f"market_{index:03d}"
        groups[name] = {
            alias: [{**row, market_keys[alias]: name}
                    for row in rows if row[market_keys[alias]] == "market_1"]
            for alias, rows in baseline.items()
        }
    return groups, market_keys["asks"]


def count_rows(inputs):
    return sum(map(len, inputs.values()))


def full_inputs(groups):
    aliases = next(iter(groups.values()))
    return {alias: [row for group in groups.values() for row in group[alias]] for alias in aliases}


def update_round(groups, ask_key, index):
    """Return touched keys, including the key a row left during a move."""
    source_name, target_name = f"market_{index:03d}", f"market_{index+1:03d}"
    source, target = groups[source_name], groups[target_name]
    # A one-unit drift and repair each touch one policy group.
    source["asks"][0]["quantity"] = "3.0000000001"
    yield "drift", {source_name}
    source["asks"][0]["quantity"] = "3.0000000000"
    yield "repair", {source_name}

    # Move an escrow row between two groups without changing its exact amount.
    moved = source["asks"].pop()
    target["asks"].append({**moved, ask_key: target_name})
    yield "move", {source_name, target_name}
    target["asks"].pop()
    source["asks"].append(moved)
    yield "move_back", {source_name, target_name}

    reserve = source["reserves"].pop()
    yield "remove_reserve", {source_name}
    source["reserves"].append(reserve)
    yield "restore_reserve", {source_name}


def tally(reports):
    """Combine a single fixture policy's group counts without sharing raw rows."""
    counters = {key: sum(int(report["checks"][0][key]) for report in reports) for key in COUNTERS}
    outcome = next((key for key in ("unavailable", "violated") if counters[key]), "satisfied")
    return outcome, counters


def run(cli):
    groups, ask_key = create_groups()
    expected = {"drift": "violated", "repair": "satisfied", "move": "violated",
                "move_back": "satisfied", "remove_reserve": "violated", "restore_reserve": "satisfied"}
    full_rows = changed_rows = updates = 0
    with TemporaryDirectory(prefix="cantongrid-affected-groups-") as temporary:
        path = Path(temporary) / "fixture.json"
        cached = {name: evaluate(cli, group, path) for name, group in groups.items()}
        for index in range(0, ROUNDS * 2, 2):
            for event, touched in update_round(groups, ask_key, index):
                whole = full_inputs(groups)
                full = evaluate(cli, whole, path)
                full_rows += count_rows(whole)
                for name in touched:
                    group = groups[name]
                    cached[name] = evaluate(cli, group, path)
                    changed_rows += count_rows(group)
                result, counts = tally(cached.values())
                assert result == full["comparison"] == expected[event], event
                assert counts == {key: int(full["checks"][0][key]) for key in COUNTERS}, event
                updates += 1

        # If only the destination is rechecked on a key move, the source violation is lost.
        stale = deepcopy(cached)
        for event, _ in update_round(groups, ask_key, 0):
            if event == "move":
                break
        destination = "market_001"
        stale[destination] = evaluate(cli, groups[destination], path)
        _, stale_counts = tally(stale.values())
        full = evaluate(cli, full_inputs(groups), path)
        assert stale_counts["violated"] == 1 and int(full["checks"][0]["violated"]) == 2

    return {
        "evidenceClass": "synthetic_fixture",
        "groups": GROUPS,
        "warmupRows": count_rows(full_inputs(groups)),
        "updatesWithExactParity": updates,
        "fullEvaluationRows": full_rows,
        "changedGroupEvaluationRows": changed_rows,
        "missedViolationsIfOnlyDestinationRechecked": 1,
    }

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="cantongrid")
    print(json.dumps(run(parser.parse_args().cli), indent=2))
