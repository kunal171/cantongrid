"""Shared access to the exact grouped reconciliation fixture evaluator."""

import json
from pathlib import Path
import subprocess

EXAMPLES = Path(__file__).resolve().parent.parent


def evaluate(cli, inputs, path):
    """Write synthetic inputs, then run the existing CLI on the supplied file."""
    path.write_text(json.dumps({"inputs": inputs}))
    result = subprocess.run(
        [cli, "reconcile", "evaluate", EXAMPLES / "grouped-supply-policy.json", path],
        check=True, capture_output=True, text=True,
    )
    report = json.loads(result.stdout)["report"]
    assert report["coverage"] == "supplied_fixture_only"
    return report
