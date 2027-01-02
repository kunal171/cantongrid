# BitDynamics DEX pool reconciliation

This example runs an exact reserve check on synthetic rows shaped like the
BitDynamics Canton DEX contracts. The mapping follows [DEX revision
d7d512c](https://github.com/srikanth-bitdynamics/Canton-Dex-Reference-Implementation/tree/d7d512c528e9cd255578c002be5f2dfd9bfc52db).

## Reproduce

From the CantonGrid checkout root, use Python 3 and the published CLI.

```sh
cargo install cantongrid-cli --version 0.5.0-alpha.4 --locked
python3 examples/reconciliation/bitdynamics-dex/run.py
```

If using a source build, pass `--cli target/debug/cantongrid`. The runner
checks the expected results and prints JSON.

| Control | Expected result |
| --- | --- |
| Balanced base and quote reserves | Both legs satisfy the check |
| Remove `0.0000000001` from one base slice | Base violates the check and quote passes |
| Omit the base reserve amount | The projection rejects the incomplete input |
| Change the issuer while keeping the base instrument ID | The projection rejects the slice |

To evaluate another synthetic snapshot with the same shape, pass
`--snapshot path/to/snapshot.json`.

## Contract mapping

| Daml template | Used fields |
| --- | --- |
| `CantonDex.Dex.Pool:Pool` | Operator, pool ID, base and quote instrument IDs |
| `CantonDex.Dex.PoolState:PoolState` | Operator, pool ID, `reserves.baseAmount` and `reserves.quoteAmount` |
| `CantonDex.Dex.PoolSlice:PoolSlice` | Operator, pool ID, side, full instrument ID and amount |

The projection checks each slice against the pool's expected issuer and
instrument for that side. The policy groups by operator, pool, side and full
instrument identity, then compares the reserve with the sum of its slices
using exact Numeric(10) arithmetic. The balanced base example adds
`6 + 4.0000000001 = 10.0000000001`.

The DEX's `PoolRules_ReconcileState` choice checks the same reserve-to-slice
relationship on-ledger. This walkthrough exercises CantonGrid's offline
evaluator. Its reports are marked `unverified` and `supplied_fixture_only`.
A ledger-backed run would require the complete authorized set of active
contracts at one indexed boundary, including party coverage. Comparing a slice
with its underlying funded allocation is a separate check.

## Verify the compiled contract schema

In a checkout of the pinned DEX revision, build its trading package using DPM
with SDK 3.5.2. This step needs no participant.

```sh
cd trading
dpm build
cantongrid metadata inspect .daml/dist/canton-dex-trading-v2-1.4.0.dar
```

The manifest's main package contains `Pool`, `PoolState` and `PoolSlice`.
The extracted signatures show Numeric(10) for both reserve amounts and for
the slice amount.
