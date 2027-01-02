# Offline reconciliation fixtures

Start with the [Outcomia walkthrough](outcomia/README.md) for a runnable
example using synthetic binary market data and three expected outcomes.

Use the 0.5.0-alpha.5 checkout or CLI prerelease for the grouped example.

```bash
cargo build -p cantongrid-cli --locked
export PATH="$PWD/target/debug:$PATH"
cantongrid reconcile validate examples/reconciliation/backing-policy.json
cantongrid reconcile evaluate examples/reconciliation/backing-policy.json examples/reconciliation/backing-fixture.json
cantongrid reconcile evaluate examples/reconciliation/supply-policy.json examples/reconciliation/supply-fixture.json
cantongrid reconcile validate examples/reconciliation/grouped-supply-policy.json
cantongrid reconcile evaluate examples/reconciliation/grouped-supply-policy.json examples/reconciliation/grouped-supply-fixture.json
```

These are synthetic inputs, unrelated to deployed contract schemas or actual funds:

| Policy | Configured equation | Exact fixture |
| --- | --- | --- |
| [Collateral backing](backing-policy.json) | `free + locked >= payout × contracts` | `0.1 + 0.2 >= 0.1 × 3` |
| [Supply conservation](supply-policy.json) | `issued = circulating + redeemed` | `10^19 = 9×10^18 + 10^18` |
| [Grouped supply conservation (v2)](grouped-supply-policy.json) | `sum(yes) + sum(quantity) = sum(completeSets)` per group | `market_1: 7.5 + 3.0 = 10.5`, `market_2: 0 + 0 = 0` |

Amounts are Numeric(10) strings and contract count is an Int64 string.
Version-1 fixtures depend on the developer to check units. The grouped
evaluator checks that declared units match. Actual asset identity, source
rights, and ledger coverage require separate evidence.

Individual `fixtureComparison` values are `satisfied`, `violated` or `unavailable`.
The report always remains `status: unverified`, `coverage: supplied_fixture_only`,
with null source scope/offset and `completeWithinConfiguredScope: false`.
A missing input or overflow cannot count as a satisfied check. A successful CLI
exit means a diagnostic was produced, including for violated/unavailable fixtures.
It is not a financial all-clear or a deployment/CI approval signal.

Policy/check names and fingerprints are intentional report metadata. Payloads,
amounts, field paths and raw errors are not echoed. Keep sensitive data out of
policy/check names. Fixtures cannot add verified evidence by declaring `complete`
or `sourceScope` fields. Commands read only explicitly supplied local files; no
runtime config, credentials, database, HTTP service or ledger transaction is used.

The synthetic [model catalog](backing-model.json) projects nested input fields
into the backing policy's names. Check compatibility without installing it:

```bash
cantongrid reconcile preflight examples/reconciliation/backing-policy.json examples/reconciliation/backing-model.json example-org synthetic_backing
```

This returns `schema_compatible` with `activeBindingChecked: false`; it does not
check actual indexed contracts. The zero package ID is a placeholder, not a DAR.
For the grouped example, pass an alias-to-model map and a catalog containing all
three selections.

```sh
cantongrid reconcile preflight examples/reconciliation/grouped-supply-policy.json \
  examples/reconciliation/grouped-supply-models.json example-org \
  --bindings examples/reconciliation/grouped-supply-bindings.json
```

See the [preflight guide](../../docs/guide/reconciliation.md#multi-model-preflight).

The matching copies under crate `assets/reconciliation` keep registry-package
tests self-contained. `scripts/dev.py release check` checks them against these
canonical example files. See the [policy guide](../../docs/guide/reconciliation.md).

The [Rust storage interface](../../docs/guide/reconciliation.md#results)
also checks one exact active model against complete indexed inputs. Its database
tests use these synthetic declarations, explicit filters and mock source grants.
No DAR is deployed and no LocalNet/remote reconciliation claim is made.

Alpha.2 adds an optional authenticated API. [policies.json](policies.json)
pins this synthetic model/policy; replace its identities with your actual preflight
output. [query.graphql](query.graphql) is the complete typed request, exercised by
the HTTP regression test. See [API setup](../../docs/guide/reconciliation.md#api-050-alpha2).
