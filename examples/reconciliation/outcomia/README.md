# Outcomia binary market reconciliation walkthrough

Run CantonGrid on a synthetic Outcomia snapshot to see a balanced market, a
reserve shortfall and a missing amount. The walkthrough uses local files and
requires Python 3 and CantonGrid 0.5.0-alpha.4 or later. It runs without a
Canton participant, PQS, PostgreSQL or credentials.

## Run the walkthrough

From the CantonGrid checkout root, install the published CLI if needed and run
the three controls.

```bash
cargo install cantongrid-cli --version 0.5.0-alpha.5 --locked
python3 examples/reconciliation/outcomia/run.py
```

To use the CLI from this checkout, run
`cargo build --locked -p cantongrid-cli` and pass `--cli target/debug/cantongrid`.
The runner checks the expected outcome, group count and per-check totals, then
prints all three full JSON diagnostics.

| Case | Change | Expected outcome |
| --- | --- | --- |
| Balanced | The first reserve records 10 complete sets. YES has 7 held and 3 escrowed. NO has 8 held and 2 escrowed. | `satisfied`. Each outcome passes in both markets. |
| Shortfall | Change the first reserve from 10 complete sets to 9. Each outcome still has 10 outstanding. | `violated`. Both checks fail in the first market and pass in the second. |
| Missing reserve amount | Remove `completeSets` from the first reserve. | `unavailable` with `errorCode: missing`. The evaluator returns no group counts. |

To inspect the evaluator input and run a single case by hand:

```bash
(
  scratch=$(mktemp -d)
  trap 'rm -r -- "$scratch"' EXIT
  demo=examples/reconciliation/outcomia
  python3 "$demo/run.py" --emit-fixture shortfall > "$scratch/shortfall.json"
  cantongrid reconcile evaluate "$demo/policy.json" "$scratch/shortfall.json"
)
```

## What the policy checks

For each protocol-root binary market and each outcome, held positions plus
outcome contracts escrowed in open sell orders must equal the complete sets
recorded by the market reserve. The quantities are exact Int64 contract units.
Checking the reserve's collateral holding is a separate reconciliation.

[The sample](snapshot.json) uses the fields needed from the Outcomia Daml
templates. It includes two protocols with market number `1` to exercise the
full grouping key of operator, protocol name and market number.

| Outcomia template | Fields used |
| --- | --- |
| `Outcomia.Positions:MarketReserve` | `key` and `completeSets` |
| `Outcomia.Positions:PositionLot` | `key`, `yes` and `no` |
| `Outcomia.Orders:LimitOrder` | `key`, `side`, `outcome` and remaining `quantity` |

The first YES sell order was placed for 8 contracts and has 3 left. The
projection counts the 3 still escrowed. Buy orders escrow cash and contribute
zero outcome contracts. The second market has no sell orders, so its
order contribution is zero. The projection requires `key.scope` to be
`null` for protocol-root markets. Factory markets need the factory identity
in the grouping key.

## Share the complete synthetic run history

Use `--evidence` to export all three runs in order as one JSON document. The
runner uses the same schema for `satisfied`, `violated` and `unavailable`.

```bash
python3 examples/reconciliation/outcomia/run.py --evidence > outcomia-evidence.json
```

| Run | Outcome | Checked / declared |
| --- | --- | --- |
| 1 | Satisfied | 8 / 8 |
| 2 | Violated | 8 / 8 |
| 3 | Unavailable | 0 / 8 |

The denominator comes from the example author's inventory declaration in
[snapshot.json](snapshot.json). It covers two reserve contracts, three position
lots and three orders under the synthetic operator. The export records whether
the fixture matches that declaration and whether party permissions were
checked. In run 3 the inventory is present, but the missing amount stops
evaluation before any contracts are counted as checked.

Each entry has a synthetic snapshot ID and time, the policy path and revision,
and SHA-256 fingerprints of the projected fixture, evaluator report and run
summary. The format hashes JSON using sorted keys, compact separators and ASCII
escaping, with UTF-8 encoding. The run fingerprint covers the entry before
`runFingerprint` is added. These fields let a reviewer match a summary to the
supplied files and rerun the example.

The snapshot IDs and times are fixed scenario labels. The app team would need
to supply and vouch for the denominator of an actual snapshot, with authorized
source evidence for the party scope. The export demonstrates review of an
ordered series of outcomes. A live history would also need a retained run log
that lets an assessor check which runs were omitted.

## Check the evidence boundary

All three reports have `status: unverified`,
`coverage: supplied_fixture_only` and `completeWithinConfiguredScope: false`.
They identify the policy and revision with a policy fingerprint. Their source
scope and offset are null. A dated ledger snapshot and verified party scope
would require data from an authorized indexed run.

The separate authorization control uses the indexed per-contract API with
owned PostgreSQL and a mock source. It starts with access to two parties,
narrows the caller to one, and verifies that REST and GraphQL return HTTP 403
without a report. It then restores access and checks that a real violation
can be reported. To reproduce it with Docker and Rust:

```bash
(
  set -e
  python3 scripts/dev.py storage up
  trap 'python3 scripts/dev.py storage stop' EXIT
  export CANTONGRID_DESTINATION_URL='host=127.0.0.1 port=5442 user=cantongrid_owner password=local-cantongrid-only dbname=cantongrid'
  cargo test --locked -p cantongrid-cli --test runtime \
    reconciliation_transports_pin_policies_and_fail_closed_on_scope_or_state_changes \
    -- --ignored --test-threads=1 --nocapture
)
```

For another assessment, start with the app team's rule, a small synthetic
sample of the relevant contract fields and the expected outcome. Reuse the
walkthrough layout with a projection and policy that match those contracts.
See the [reconciliation guide](../../../docs/guide/reconciliation.md#results)
for how CantonGrid marks and checks coverage.
