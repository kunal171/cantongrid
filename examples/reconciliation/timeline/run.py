#!/usr/bin/env python3
"""Test reconciliation over synthetic transaction boundaries with the CantonGrid CLI."""

import argparse
from copy import deepcopy
from dataclasses import dataclass
from itertools import product
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from fixture import EXAMPLES, evaluate

Values = tuple[str, str]
START = ("10.5000000000", "3.0000000000")
BOTH = ("10.5000000001", "3.0000000001")
ASK_DRIFT = (START[0], BOTH[1])
RESERVE_DRIFT = (BOTH[0], START[1])


@dataclass(frozen=True)
class Update:
    """Ordinal comes from the synthetic manifest. Offset models a sparse local cursor."""

    ordinal: int
    offset: int
    values: Values
    visible: bool = True


@dataclass(frozen=True)
class Window:
    outcome: str
    first_observed_violation: int | None = None


class FixtureEvaluator:
    """Use the existing grouped evaluator for every distinct state in this probe."""

    def __init__(self, cli, fixture_path):
        self.cli = cli
        self.fixture_path = fixture_path
        self.baseline = json.loads((EXAMPLES / "grouped-supply-fixture.json").read_text())
        self.cache = {}

    def evaluate(self, values):
        if values not in self.cache:
            fixture = deepcopy(self.baseline)
            reserve, ask = values
            fixture["inputs"]["reserves"][0]["completeSets"] = reserve
            fixture["inputs"]["asks"][0]["quantity"] = ask
            report = evaluate(self.cli, fixture["inputs"], self.fixture_path)
            self.cache[values] = report["comparison"]
        return self.cache[values]


def evaluate_window(evaluator, updates, expected, *, max_updates=8):
    """Model the proposed coverage gate. Only complete committed states reach the evaluator."""
    if len(updates) > max_updates:
        return Window("unavailable")
    accepted = {}
    for update in updates:
        previous = accepted.get(update.ordinal)
        if previous is not None and previous != update:
            return Window("unavailable")
        if previous is None and accepted:
            last = next(reversed(accepted.values()))
            if update.ordinal <= last.ordinal or update.offset <= last.offset:
                return Window("unavailable")
        accepted[update.ordinal] = update
    if tuple(accepted) != expected or any(not item.visible for item in accepted.values()):
        return Window("unavailable")
    for update in accepted.values():
        outcome = evaluator.evaluate(update.values)
        if outcome == "violated":
            return Window("violated", update.offset)
        if outcome != "satisfied":
            return Window("unavailable")
    return Window("satisfied")


def run(cli):
    first = Update(2, 31, ASK_DRIFT)
    repair = Update(3, 90, BOTH)
    atomic = Update(2, 31, BOTH)
    scenarios = (
        ("transient_breach", (first, repair), (2, 3), 8, Window("violated", 31)),
        ("atomic_update", (atomic,), (2,), 8, Window("satisfied")),
        ("omitted_update", (repair,), (2, 3), 8, Window("unavailable")),
        ("access_gap_then_restored", (Update(2, 31, ASK_DRIFT, False), repair),
         (2, 3), 8, Window("unavailable")),
        ("identical_retry", (first, first, repair), (2, 3), 8, Window("violated", 31)),
        ("conflicting_retry", (first, atomic, repair), (2, 3), 8, Window("unavailable")),
        ("out_of_order", (repair, first), (2, 3), 8, Window("unavailable")),
        ("same_offset_distinct_updates", (first, Update(3, 31, BOTH)),
         (2, 3), 8, Window("unavailable")),
        ("window_over_budget", (first, repair), (2, 3), 1, Window("unavailable")),
    )
    results = []
    with TemporaryDirectory(prefix="cantongrid-timeline-") as directory:
        evaluator = FixtureEvaluator(cli, Path(directory) / "fixture.json")
        assert evaluator.evaluate(START) == "satisfied"
        assert evaluator.evaluate(BOTH) == "satisfied"
        assert evaluator.evaluate(ASK_DRIFT) == "violated"
        assert evaluator.evaluate(RESERVE_DRIFT) == "violated"
        for name, updates, expected, limit, wanted in scenarios:
            window = evaluate_window(evaluator, updates, expected, max_updates=limit)
            assert window == wanted, (name, window, wanted)
            results.append({
                "case": name,
                "lastSuppliedSnapshot": evaluator.evaluate(updates[-1].values)
                if updates[-1].visible else "unavailable",
                "window": window.outcome,
                "firstObservedViolation": window.first_observed_violation,
            })

        # Check all length-three traces of valid two-sided and drifted states.
        # The expected result follows from which of the two fields changed.
        missed_by_endpoints = 0
        offsets = (31, 90, 117)
        for trace in product((START, BOTH, ASK_DRIFT, RESERVE_DRIFT), repeat=3):
            updates = tuple(Update(index, offset, values) for index, (offset, values)
                            in enumerate(zip(offsets, trace), 2))
            first_bad = next((update.offset for update in updates
                              if update.values in (ASK_DRIFT, RESERVE_DRIFT)), None)
            expected = Window("violated", first_bad) if first_bad else Window("satisfied")
            assert evaluate_window(evaluator, updates, (2, 3, 4)) == expected
            if first_bad is not None and evaluator.evaluate(trace[-1]) == "satisfied":
                missed_by_endpoints += 1
        assert missed_by_endpoints == 24

    return {
        "evidenceClass": "synthetic_fixture",
        "cases": results,
        "exhaustiveTraceCount": 64,
        "violatingTracesPassingAtBothEndpoints": missed_by_endpoints,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="cantongrid")
    print(json.dumps(run(parser.parse_args().cli), indent=2))
