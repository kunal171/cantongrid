# Reconciliation

Prerelease 0.5 checks exact per-contract invariants against indexed contracts
and supports grouped reconciliation over offline fixtures.
- **0.5.0-alpha.1:** offline policies, schema preflight and storage-level indexed
  checks.
- **0.5.0-alpha.2:** authenticated REST and GraphQL.
- **0.5.0-alpha.3:** report format 2 adds scope and input fingerprints.
- **0.5.0-alpha.4:** grouped policy version 2 checks totals across multiple
  synthetic inputs. Indexed queries still use per-contract version 1 policies.

```bash
cargo install cantongrid-cli --version 0.5.0-alpha.5 --locked
cantongrid reconcile validate  examples/reconciliation/backing-policy.json
cantongrid reconcile evaluate  examples/reconciliation/backing-policy.json examples/reconciliation/backing-fixture.json
cantongrid reconcile preflight examples/reconciliation/backing-policy.json \
  examples/reconciliation/backing-model.json example-org synthetic_backing
```

The fixtures use synthetic collateral and supply data. The runnable
[Outcomia walkthrough](https://github.com/kunal171/cantongrid/blob/main/examples/reconciliation/outcomia/README.md) uses
Outcomia's binary market fields to reproduce a balanced snapshot, a reserve
shortfall and a missing amount. It also shows how to run the API's party-scope
denial control separately.

## Grouped fixture evaluation

Use version 2 for comparisons across input groups. The grouped supply
example sums position and sell-order quantities by market and checks them
against the corresponding reserve's complete-set quantity. Give the
evaluator a JSON fixture with rows keyed by input alias.

```bash
cantongrid reconcile validate examples/reconciliation/grouped-supply-policy.json
cantongrid reconcile evaluate examples/reconciliation/grouped-supply-policy.json \
  examples/reconciliation/grouped-supply-fixture.json
```

The evaluator uses exact arithmetic, checks units and per-input
cardinality, and reports absent inputs as unavailable unless the policy
explicitly treats an empty group as zero. Fixture reports use
`status: unverified` and `coverage: supplied_fixture_only`, regardless
of the comparison result.

[Grouped example policy](https://github.com/kunal171/cantongrid/blob/main/examples/reconciliation/grouped-supply-policy.json) ·
[Grouped example fixture](https://github.com/kunal171/cantongrid/blob/main/examples/reconciliation/grouped-supply-fixture.json)

## Multi-model preflight

Available in `0.5.0-alpha.5`. Supply a model catalog and an
alias-to-model JSON object with one selection per policy input. The
[grouped example bindings](https://github.com/kunal171/cantongrid/blob/main/examples/reconciliation/grouped-supply-bindings.json)
select a reserve, a position lot and a sell order model.

```bash
cantongrid reconcile preflight examples/reconciliation/grouped-supply-policy.json \
  examples/reconciliation/grouped-supply-models.json example-org \
  --bindings examples/reconciliation/grouped-supply-bindings.json
```

Each mapped group position must have the same required projected type and
scale across inputs. Sum fields must match their declared Int64 or Numeric
type and scale. Group-derived units require Text or Party keys. Two inputs
cannot select the same template.

The diagnostic records each model's namespace, revision and fingerprint.
Changing a selected model's filter changes the diagnostic fingerprint.
Reordering the catalog or changing an unrelated model has no effect.
The command reads local files and reports `sourceAccess: not_performed`.
Indexed reads across these models are planned for S4.

## Policies

A strict version-1 document has one `policy` with `name`, `revision`, `fields`
and `checks`.
- **Fields:** they reuse [model expressions](models.md) and must produce required
  Int64 or Numeric values.
- **Checks:** they compare two fields:

```json
{ "name": "collateral_backing", "left": "collateral", "operator": "gte", "right": "liability" }
```

**Rules.**
- **Operators:** `eq`, `ne`, `lt`, `lte`, `gt` and `gte`.
- **Types:** both sides must be the same type and scale.
- **Not supported:** mixing Int64 and Numeric, defaults, floats, approximate
  equality and SQL.
- **Units:** matching scales don't prove that the assets or units match; that's
  your assumption.

**Limits.**
- **Size:** at most 64 KiB per policy or fixture.
- **Shape:** 1–32 fields and 1–16 checks.
- **Expressions:** depth 16, with 256 nodes in total.
- **Numbers:** scale 0–37, with at most 38 digits.

**Fingerprint.**
- **Coverage:** it covers the revision and the full definition, but not formatting
  or order.
- **Changes:** change a policy by bumping its revision.

## Results

**Offline (`evaluate`).**
- **Per check:** each check reports `satisfied`, `violated` or `unavailable`.
- **Bad input:** a missing value, wrong type or overflow makes **every** check
  `unavailable`. Inputs never default to zero.
- **Report header:** every report is `status: unverified` with
  `coverage: supplied_fixture_only`.
- **Exit code:** a successful exit means a diagnostic was produced, not that the
  checks passed.

**Preflight.**
- **Fields:** every policy field must name exactly one projected model field of
  the same type and scale (use `free`, not `private_balances.free`).
- **Passing result:** `status: schema_compatible` with `sourceAccess: not_performed`.
  It's an offline schema check only.
- **Fingerprint:** `preflight.fingerprint` ties the policy, the model and the
  namespace together.

**Indexed (`Store::read_reconciliation`, and the API).**
- **Access:** requires **every configured source party**, for both the source and
  the caller. Narrower callers are denied.
- **One snapshot:** a single repeatable-read transaction covers the completed
  prefix, the active model, the canonical inputs and the projection rows, so a
  promotion can't mix revisions.
- **What it detects:** re-evaluating the canonical inputs catches missing,
  different or extra projection rows.
- **Limits:** 128 active contracts before model filtering, 8 MiB of input, a 5 s
  statement timeout, and the historical-state budget.
- **When it's unavailable:** over budget, empty or fully filtered, partial or
  stale, or a changed binding. There are no partial counts in that case.

```json
{ "formatVersion": 2, "status": "evaluated", "comparison": "satisfied",
  "coverage": "retained_indexed_prefix", "completeWithinConfiguredScope": true,
  "scopeFingerprint": "9f6a…fcdb", "inputFingerprint": "41cf…156f", "contracts": "2",
  "checks": [{ "name": "collateral_backing", "satisfied": "2", "violated": "0", "unavailable": "0" }] }
```

- **Comparison:** `comparison` is unavailable if any calculation failed.
  Otherwise any violation wins.
- **What's left out:** reports never include offsets, contract IDs, payloads or
  values, so keep configured names free of secrets.
- **Fingerprints (format version 2):** both are SHA-256 in lowercase hex.
  - `scopeFingerprint` covers the source, network, generation and party set.
  - `inputFingerprint` covers the evaluated contract IDs and their expected rows.
    No ledger position is hashed, and contract IDs make it infeasible to reverse.

**Comparing two reports.**

| Scope fingerprint | Input fingerprint | Meaning |
| --- | --- | --- |
| same | same | Same parties, same data |
| same | different | Same parties, the data changed |
| different | any | Different parties or generation; compare with care |

So a fixed violation and a narrowed scope that hides it no longer look the same.

## API

Add `"reconciliation_file": "reconciliation/policies.json"` to `runtime.json`.
- **Bindings:** the manifest holds 1–16 named bindings, each pinning `namespace`,
  `model`, `model_revision`, `model_fingerprint`, `policy_file` and
  `policy_fingerprint`.
- **Where pins come from:** preflight. Update them when you promote a model or
  policy.
- **Bad or stale manifest:** an invalid manifest or a stale pin makes
  reconciliation unavailable.

| Request | Purpose |
| --- | --- |
| `GET /v1/reconciliation` | The configured identities |
| `POST /v1/reconciliation/{name}/query` with `{}` | Evaluate one binding |
| `POST /reconciliation/graphql` | `reconciliationPolicies`, `reconciliation(name)` |

**Request rules.**
- **Inputs:** requests can't supply formulas, paths, models or party claims.
- **Order of checks:** authorization comes before any lookup.
- **Limits:** responses are `no-store` and at most 2 MiB. GraphQL allows at most
  2 roots.

**Status codes.**
- **401:** an invalid caller.
- **403:** an incomplete scope.
- **400:** bad input.
- **404:** an unknown name (only after the scope check).
- **503:** something is unavailable.

An arithmetic `unavailable` is still an HTTP 200 diagnostic.

**LocalNet check:**
`python3 examples/operations/localnet.py --allow-owned-writes --reconciliation`.
- **Method:** it compares the Ledger and PQS inventories at one boundary, checks
  both APIs, a deliberate violation, a narrow-scope denial, a revocation and a
  restart.
- **Writes:** it makes no ledger writes.
- **Result:** 7 retained PoC contracts passed. These were unfunded term checks,
  not collateral.

## Permission changes between runs

Every read checks the caller's grant and the service's source rights again.
Nothing from an earlier run is reused.

| Change | Result |
| --- | --- |
| Caller narrowed to fewer parties | **403**, no report, no counts |
| Caller narrowed after the arithmetic finished | **403**, the finished report is dropped |
| A run started under an older grant epoch | **503** |
| The service loses its source rights | **503** |
| The service's source rights name a different party set | **503** |
| Configured parties no longer match the source rights | **503**, before any lookup |
| Party set changed inside one source generation | Stored progress for the old set is refused |
| Violation arrives while the caller is narrowed | Same denial body as before it; the violation shows once access returns |
| Access restored, ledger state unchanged | The same report, byte for byte |

A known alias, an unknown alias and `GET /v1/reconciliation` return the same
body while denied, so a denied caller can't probe what exists.

An archived violation and a narrowed scope that hides it give different reports:
`reports_distinguish_a_state_change_from_a_scope_change` checks this.

**Run the tests.**
```bash
python3 scripts/dev.py storage up
export CANTONGRID_DESTINATION_URL='host=127.0.0.1 port=5442 user=cantongrid_owner password=local-cantongrid-only dbname=cantongrid'
cargo +1.100.0 test -p cantongrid-storage --locked permissions -- --ignored --test-threads=1
cargo +1.100.0 test -p cantongrid-cli --test runtime --locked reconciliation -- --ignored --test-threads=1
python3 scripts/dev.py storage stop
```
The first command checks storage directly; the second runs the same changes
over REST and GraphQL against a running service. Each test prints its steps
when it fails; add `--nocapture` after `--ignored` to see them every time.
