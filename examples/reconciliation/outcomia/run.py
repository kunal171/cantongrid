"""Project synthetic Outcomia rows and exercise the real CantonGrid evaluator."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


HERE = Path(__file__).resolve().parent
# Each case specifies the result, group count, per-outcome tallies and input error.
# A malformed reserve stops evaluation before any groups are counted.
CASES = {
    "balanced": ("satisfied", "2", (2, 0, 0), None),
    "shortfall": ("violated", "2", (1, 1, 0), None),
    "missing-reserve-amount": ("unavailable", "0", (0, 0, 0), "missing"),
}


def market_key(row):
    """These fixtures cover protocol-root markets, where no factory scope exists."""
    key = row["key"]
    if key["scope"] is not None:
        raise ValueError("the example expects protocol-root markets")
    return {field: key[field] for field in ("operator", "protocolName", "marketId")}


def order_escrow(row):
    """A sell contributes only its unfilled quantity to its selected outcome."""
    side, outcome = row["side"], row["outcome"]
    if side not in ("Buy", "Sell") or outcome not in ("Yes", "No"):
        raise ValueError("unknown binary order side or outcome")
    return {
        **market_key(row),
        "yesEscrow": row["quantity"] if (side, outcome) == ("Sell", "Yes") else "0",
        "noEscrow": row["quantity"] if (side, outcome) == ("Sell", "No") else "0",
    }


def fixture(case):
    """Change only the first reserve. The second protocol is an unchanged control."""
    snapshot = json.loads((HERE / "snapshot.json").read_text(encoding="utf-8"))
    reserve = snapshot["marketReserves"][0]
    if case == "shortfall":
        reserve["completeSets"] = "9"
    elif case == "missing-reserve-amount":
        del reserve["completeSets"]

    reserves = []
    for row in snapshot["marketReserves"]:
        projected = market_key(row)
        if "completeSets" in row:
            projected["completeSets"] = row["completeSets"]
        reserves.append(projected)

    return {
        "inputs": {
            "reserves": reserves,
            "lots": [
                {**market_key(row), "yes": row["yes"], "no": row["no"]}
                for row in snapshot["positionLots"]
            ],
            "orders": [order_escrow(row) for row in snapshot["limitOrders"]],
        }
    }


def evaluate(cli, case, path):
    """Check the CLI summary and its evidence classification before showing it."""
    path.write_text(json.dumps(fixture(case)), encoding="utf-8")
    result = subprocess.run(
        [cli, "reconcile", "evaluate", str(HERE / "policy.json"), str(path)],
        check=True, capture_output=True, text=True, encoding="utf-8",
    )
    diagnostic = json.loads(result.stdout)
    report = diagnostic["report"]
    provenance = (
        diagnostic["sourceAccess"], diagnostic["ledgerExecution"], report["status"],
        report["coverage"], report["completeWithinConfiguredScope"],
        report["sourceOffset"], report["sourceScope"],
    )
    if provenance != ("not_performed", "not_performed", "unverified", "supplied_fixture_only", False, None, None):
        raise ValueError(f"{case}: unexpected fixture provenance")

    comparison, groups, counts, error = CASES[case]
    if report["groups"] != groups or report.get("errorCode") != error:
        raise ValueError(f"{case}: expected {groups} evaluated groups and error {error!r}")
    actual = {
        check["name"]: tuple(int(check[field]) for field in ("satisfied", "violated", "unavailable"))
        for check in report["checks"]
    }
    expected = {f"{side}_supply_matches_sets": counts for side in ("yes", "no")}
    if report["comparison"] != comparison or actual != expected:
        raise ValueError(
            f"{case}: expected {comparison} and {expected}, got {report['comparison']} and {actual}"
        )
    return diagnostic


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="cantongrid", help="path to the CantonGrid CLI")
    parser.add_argument("--emit-fixture", choices=CASES, help="print one evaluator input without running it")
    args = parser.parse_args()

    try:
        if args.emit_fixture:
            output = fixture(args.emit_fixture)
        else:
            with TemporaryDirectory(prefix="cantongrid-outcomia-") as directory:
                output = {
                    case: evaluate(args.cli, case, Path(directory) / f"{case}.json")
                    for case in CASES
                }
        print(json.dumps(output, indent=2))
    except subprocess.CalledProcessError as error:
        print(error.stderr.strip() or "CantonGrid evaluation failed", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError) as error:
        print(f"Outcomia example: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
