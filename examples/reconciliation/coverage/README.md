# Missing-market and model-change experiments

Run with CantonGrid 0.5.0-alpha.5 or a build from `main`.

```sh
cargo build --locked -p cantongrid-cli
python3 examples/reconciliation/coverage/run.py --cli target/debug/cantongrid
```

The script uses the existing grouped supply fixture and calls the actual CLI.
Each case keeps the policy fixed. A separate, scripted inventory declares two
synthetic markets and compares their keys with the keys in the fixture.

| Fixture change | Current comparison | Groups observed | Comparison with declared inventory |
| --- | --- | ---: | --- |
| Baseline | satisfied | 2 | satisfied |
| Remove every row for the zero-balance market | satisfied | 1 | unavailable |
| Replace that market with an unrelated zero-balance market | satisfied | 2 | unavailable |
| Remove a reserve while its positions and orders remain | violated | 2 | violated |
| Increase an order by the smallest represented unit | violated | 2 | violated |
| Remove all inputs | unavailable | 0 | unavailable |

The final probe adds a filter to a candidate model revision. Both revisions
pass schema preflight, and their fingerprints differ. Previewing the same two
reserve payloads matches two under the original model and one under the
candidate. The script checks both facts.

All inputs and declarations are synthetic. The script compares group keys in
memory. An exact match says nothing about contract-level completeness within
those groups. There is no ledger connection, verified snapshot, or permission
check.
