"""Run CantonGrid against a synthetic projection of BitDynamics DEX pool contracts."""
import argparse
import copy
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


HERE = Path(__file__).resolve().parent
# Each side has its own instrument identity and reserve amount.
SIDES = {
    "BaseSide": ("baseInstrumentId", "baseAmount"),
    "QuoteSide": ("quoteInstrumentId", "quoteAmount"),
}


def pool_key(row):
    return row["operator"], row["poolId"]


def group(row, side, instrument):
    return {
        "operator": row["operator"], "poolId": row["poolId"], "side": side,
        "instrument": json.dumps([instrument["admin"], instrument["id"]], separators=(",", ":")),
    }


def project(snapshot):
    """Bind legs to the immutable Pool instruments before handing amounts to Rust."""
    pools = {}
    for row in snapshot["pools"]:
        key = pool_key(row)
        if key in pools:
            raise ValueError("multiple Pool records for one operator and pool ID")
        pools[key] = row

    states = []
    for row in snapshot["states"]:
        for side, (instrument_field, amount_field) in SIDES.items():
            instrument = pools[pool_key(row)][instrument_field]
            states.append({**group(row, side, instrument), "amount": row["reserves"][amount_field]})

    slices = []
    for row in snapshot["slices"]:
        side = row["side"]
        instrument = pools[pool_key(row)][SIDES[side][0]]
        actual = row["instrumentId"]
        if (actual["admin"], actual["id"]) != (instrument["admin"], instrument["id"]):
            raise ValueError("PoolSlice instrument does not match its Pool side")
        slices.append({**group(row, side, instrument), "amount": row["amount"]})

    return {"inputs": {"states": states, "slices": slices}}


def evaluate(cli, snapshot, path):
    path.write_text(json.dumps(project(snapshot)), encoding="utf-8")
    result = subprocess.run(
        [cli, "reconcile", "evaluate", str(HERE / "policy.json"), str(path)],
        check=True, capture_output=True, text=True, encoding="utf-8",
    )
    diagnostic = json.loads(result.stdout)
    report = diagnostic["report"]
    if (report["status"], report["coverage"], report["completeWithinConfiguredScope"]) != (
        "unverified", "supplied_fixture_only", False,
    ):
        raise ValueError("expected an unverified fixture report")
    return report


def walkthrough(cli, path):
    baseline = json.loads((HERE / "snapshot.json").read_text(encoding="utf-8"))
    shortfall = copy.deepcopy(baseline)
    # A one-atom difference at Numeric(10) scale must fail the base leg.
    shortfall["slices"][1]["amount"] = "4"
    missing = copy.deepcopy(baseline)
    missing["states"][0]["reserves"].pop("baseAmount")
    reports = {}
    for label, snapshot, outcome, counts in (
        ("balanced", baseline, "satisfied", ("2", "0")),
        ("one_atom_shortfall", shortfall, "violated", ("1", "1")),
    ):
        report = evaluate(cli, snapshot, path)
        check, = report["checks"]
        if report["comparison"] != outcome or (check["satisfied"], check["violated"]) != counts:
            raise ValueError(f"{label}: unexpected reconciliation result")
        reports[label] = report

    wrong_issuer = copy.deepcopy(baseline)
    wrong_issuer["slices"][0]["instrumentId"]["admin"] = "other_admin"
    for label, snapshot, message in (
        ("missing_reserve_amount", missing, "baseAmount"),
        ("wrong_issuer", wrong_issuer, "instrument does not match"),
    ):
        try:
            project(snapshot)
        except (KeyError, ValueError) as error:
            if message in str(error):
                reports[label] = {"status": "rejected_input", "reason": str(error)}
                continue
            raise
        raise ValueError(f"{label}: expected the projection to reject the input")
    return reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="cantongrid")
    parser.add_argument("--snapshot", type=Path, help="evaluate a JSON snapshot shaped like snapshot.json")
    args = parser.parse_args()
    try:
        with TemporaryDirectory(prefix="cantongrid-bitdynamics-") as directory:
            path = Path(directory) / "input.json"
            if args.snapshot:
                output = evaluate(args.cli, json.loads(args.snapshot.read_text(encoding="utf-8")), path)
            else:
                output = walkthrough(args.cli, path)
        print(json.dumps(output, indent=2))
    except subprocess.CalledProcessError as error:
        print(error.stderr.strip() or "CantonGrid evaluation failed", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"DEX example: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
