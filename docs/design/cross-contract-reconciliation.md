# v0.5 plan: cross-contract financial reconciliation

**Status:** S1–S3 complete. S2 shipped in `0.5.0-alpha.4`. S3 adds offline multi-model preflight. S4 indexed multi-input reads are next.
**Baseline:** `main` at `b9be309` (PR #43, report format v2 fingerprints), crates at `0.5.0-alpha.2`, migrations 001–012.
**Input:** the CantonGrid roadmap brief of 26 November 2026. Where the brief and the
repository disagree, this plan follows the repository and says so.

## 1. Where v0.5 stands

The brief's v0.5 goal is "financial reconciliation and cross-contract invariants".
The alpha releases cover indexed per-contract checks and offline grouped evaluation.

| Capability | State | Evidence | Code |
| --- | --- | --- | --- |
| Strict version-1 policy grammar (1–32 expressions, 1–16 checks, eq/ne/lt/lte/gt/gte, same type and scale) | Done | Offline tests | `models/src/reconciliation/definition.rs` |
| Canonical policy fingerprint (domain-separated SHA-256, order-insensitive) | Done | Offline tests | `definition.rs` |
| Exact fixture evaluator (no floats, missing input fails every check) | Done | Offline tests | `reconciliation/evaluate.rs`, `models/src/arithmetic.rs` |
| Model-schema preflight that binds policy, model and namespace identity | Done | Offline tests | `reconciliation/preflight.rs` |
| Indexed **per-contract** checks: one repeatable-read snapshot, full source and caller scope, retained-prefix coverage, projection drift detection, 128 contracts / 8 MiB | Done | Owned PostgreSQL with mock source, including concurrency | `storage/src/model_projection/reconciliation/` |
| Operator-pinned manifest (1–16 bindings), authenticated REST and GraphQL with admission and final delivery guards | Done | Owned SQL/mock; 7 retained LocalNet PoC contracts | `runtime/src/reconciliation/`, `runtime/src/api/reconciliation/` |
| Grouped count/sum over **one** model, with full-scope authorization | Done (0.4.0-alpha.1), but not connected to reconciliation | Owned SQL; LocalNet | `models/src/aggregation.rs` |
| Cross-contract grouping, sums and comparisons | Done for v2 fixture evaluation | Offline | `models/src/reconciliation/group.rs` |
| Grouping across **several models** | Schema preflight done; indexed reads planned | Offline | `models/src/reconciliation/preflight.rs` |
| Declared units and distinct input templates | Unit checks and template-overlap rejection implemented offline | Offline | `grouped.rs`, `preflight.rs` |
| Distinguishing zero from a missing group, and cardinality rules | Done for v2 fixture evaluation | Offline | `group.rs` |
| Reusable policy library (backing, free/locked, supply, settlement, fees) | Two synthetic arithmetic fixtures only | – | `examples/reconciliation/` |
| Outcomia mapping to real deployed contracts | **Not started** | – | – |
| Report evidence class (fixture / owned SQL / LocalNet / remote) | Partly: fixture vs `retained_indexed_prefix` coverage | – | `reconciliation/report.rs` (both crates) |

**What remains for v0.5:** cross-contract and cross-model grouped invariants, through
the same compiler, storage snapshot, manifest and API, plus a real policy library and
LocalNet acceptance on real application contracts.

## 2. Design principles carried over (not renegotiated)

- **One policy engine.** Extend `models::reconciliation`. Do not add a second
  compiler, evaluator, registry or SQL policy store.
- **One evaluation path.** Offline fixtures and indexed reads run the same Rust
  grouping and arithmetic code. SQL selects and verifies inputs; it does not compute
  the totals that decide a check. This avoids divergence between PostgreSQL `sum`
  and the exact evaluator, and keeps fixture/storage parity testable.
- **Full scope or nothing.** Keep the existing rule: the caller and source must
  cover every configured source party before any read or count. Partial visibility
  is never turned into a partial total.
- **Fail closed.** Empty, stale, pruned, over-budget or drifted inputs give
  `unavailable` with no partial counts. A satisfied report is not a solvency
  certificate.
- **No new dependency, migration, ledger write or grant change** in v0.5, unless a
  slice below says so and you approve it.
- **Version 1 policies keep working unchanged**, with the same fingerprints.

## 3. Proposed policy grammar: version 2

Version 2 is a new document version alongside version 1. A version 2 policy
declares **inputs**, a **group key**, **measures**, derived **fields** and
**checks**:

```json
{
  "version": 2,
  "policy": {
    "name": "binary_supply_conservation",
    "revision": 1,
    "inputs": {
      "reserves": {"model": "market_reserves", "cardinality": "exactly_one"},
      "lots":     {"model": "position_lots",   "cardinality": "any"},
      "asks":     {"model": "yes_sell_orders", "cardinality": "any"}
    },
    "group": {
      "fields": ["operator", "protocolName", "marketId"],
      "map": {
        "reserves": ["operator", "protocolName", "marketId"],
        "lots":     ["operator", "protocolName", "marketId"],
        "asks":     ["operator", "protocolName", "marketId"]
      }
    },
    "measures": {
      "sets":       {"input": "reserves", "op": "sum", "field": "completeSets", "unit": "contracts"},
      "yes_held":   {"input": "lots",     "op": "sum", "field": "yes",          "unit": "contracts", "empty": "zero"},
      "yes_escrow": {"input": "asks",     "op": "sum", "field": "quantity",     "unit": "contracts", "empty": "zero"}
    },
    "fields": {
      "yes_outstanding": {"op": "add", "left": "yes_held", "right": "yes_escrow"}
    },
    "checks": [
      {"name": "yes_supply_matches_sets", "left": "yes_outstanding", "operator": "eq", "right": "sets"}
    ]
  }
}
```

**Semantics.** Each rule is enforced at compile time where possible.

1. **Inputs (1–4).** Each alias names a model. Pins (namespace, revision,
   fingerprint) live in the operator manifest, as they do today; a policy cannot pin
   or select its own data.
   - Two inputs may not select the **same template** in v0.5. This removes the most
     common source of double counting. Overlap can be supported later, behind an
     explicit disjointness proof.
2. **Group key (1–4 fields).** Every input maps the same number of projected
   fields, in order, with **identical types and scales**, using the
   `aggregation.rs` rules: no optional fields; Text and Party compared with `C`
   collation.
   - One empty key (`"fields": []`) means "one global group". It is allowed only
     with full scope, which is already required.
3. **Measures (1–16).** `count`, or `sum` of a required Int64/Numeric projected
   field.
   - An Int64 sum widens to Numeric(38,0), as aggregates do today.
   - A Numeric sum keeps its scale, within 38 digits; overflow is `unavailable`.
4. **Missing versus zero.** A measure whose input has no contracts in a group is
   **absent**, never 0. The policy must say `"empty": "zero"` to opt in to zero.
   Otherwise any check that reads an absent measure is `unavailable` for that group.
5. **Cardinality per input** (`any`, `at_least_one` or `exactly_one`): a group
   breaking it is reported as **violated** with code `cardinality`, not as
   `unavailable`. Example: lots exist for a market with no reserve.
   - This is a real finding only because the coverage checks already prove the input
     set is complete at the boundary.
6. **Units.** Every measure declares a `unit` label. Checks and arithmetic may only
   combine measures with the same unit, and multiplying by a constant keeps the
   unit.
   - A unit may instead come from a **group field** (`"unit": {"group": "instrumentId"}`),
     so one policy can reconcile several assets without ever adding two of them.
   - Units are operator declarations. CantonGrid cannot authenticate that a field is
     really "USD"; the report says so.
7. **Fields and checks** reuse the existing expression compiler and comparison
   operators. Operands may be measures, derived fields or typed constants. Scale
   rules are unchanged: no implicit rescaling and no rounding.
   - **Directional checks** (`ge`, `le`) state coverage directly, for example
     backing ≥ liabilities.
   - **Ratios** are written as cross-multiplication by typed constants
     (`collateral × 100 ≥ debt × 150`). There is no division operator, and
     overflow is `unavailable`.
   - **Declared tolerance** (proposed, see Q5): optional per check, default 0.
     It is an exact non-negative constant in the check's unit and scale, at most
     a fixed maximum, and it is part of the fingerprint. The report counts groups
     that pass exactly separately from groups that pass only within the
     tolerance.
8. **Budgets** (proposed; confirm in slice S2):
   - per input: 1,024 contracts;
   - all inputs together: 4,096 contracts and 16 MiB;
   - groups: 1,024;
   - expression nodes: the existing 256 for the whole policy.

   Going over any budget makes the whole report `unavailable`. Results are never
   truncated.

**Report.**

- `checks[*]` gives satisfied, violated and unavailable **group** counts, plus
  `groups`, `contracts` per input, `comparison` and `coverage`.
- A new `evidenceClass` field reports the operator-declared source profile from the
  runtime configuration (`fixture`, `owned_sql`, `localnet` or `remote`). It is
  labelled as declared, not proven.
- No group keys, contract IDs, payload values or offsets are included. Which groups
  failed is a v0.9 audit-evidence feature with its own access rules.

**Open design questions.** These need your decision.

- **Q1. Group detail.** Should an operator see which markets violated a check? I
  recommend no for v0.5: counts only, with operator-private detail deferred to v0.9.
- **Q2. Same-template inputs.** Is it acceptable to forbid two inputs on the same
  template in v0.5? I recommend yes.
- **Q3. Budgets.** I recommend the sizes above, confirmed by measured query times
  under the existing 5 s statement timeout.
- **Q4. Release naming.** Should these slices ship as `0.5.0-alpha.3…`, with
  `0.5.0` only after the S7 gate? I recommend yes.
- **Q5. Tolerance.** Should v0.5 include declared tolerance? It is needed for
  pro-rata fee splits and is in the funding proposal's M1. I recommend yes, with
  a hard maximum and a separate "within tolerance" count.

**SDKs (funding proposal M1–M3, not part of the v0.5 gate).** A Rust SDK crate
that reuses the models compiler, and one npm package written in TypeScript
(JavaScript and type definitions). Both are clients for the reconciliation API
only, with no ledger or wallet access. They use exact decimal strings and
scaled `bigint`, never a JavaScript `number`, and they share conformance
vectors with the server. The npm package adds a JavaScript toolchain to the
repository's CI, so it needs your approval before work starts.

## 4. Implementation slices

Each slice is one reviewable PR, approved before work starts. Every slice:

- states its objective, files, invariants and tests before editing;
- reports the tests actually run;
- updates `docs/verification.md` with dated evidence.

### S1 — Design review (this document)

Agree the grammar, semantics, budgets and Q1–Q4.

- **Output:** an approved version of this file.
- **Code:** none.

### S2 — Offline grouped evaluator (models crate)

- **Files:**
  - `models/src/reconciliation/definition.rs`: version 2 document, inputs, group,
    measures, units, cardinality, "empty" handling, compile-time checks;
  - new `reconciliation/group.rs`: exact grouping, sums and cardinality, reusing
    `arithmetic.rs` and `aggregation.rs` type rules;
  - `evaluate.rs` and `report.rs`: grouped report;
  - `cli/src/commands/reconciliation.rs`: `reconcile validate` and `reconcile evaluate`
    accept version 2 and a multi-input fixture (`{"inputs":{"alias":[rows…]}}`);
  - new `examples/reconciliation/` fixtures.
- **Invariants:**
  - version 1 behaviour and fingerprints are byte-identical;
  - no floats;
  - an absent measure is never 0 unless the policy declares it;
  - mixed units are rejected at compile time;
  - over budget gives `unavailable`;
  - reports stay redacted.
- **Tests:**
  - values above 2^53 and last-digit differences;
  - Int64 → Numeric widening, and overflow of a 38-digit sum;
  - scale mismatch;
  - empty, zero and absent groups, and every cardinality case;
  - unit mismatch, including a group-derived unit;
  - same-template rejection;
  - budget edges, at the limit and one over;
  - duplicate JSON keys and unknown fields;
  - fingerprint stability under reordering;
  - a version 1 regression suite.
- **No:** database, network, dependency or migration.

### S3 — Multi-model preflight

- **Files:** `reconciliation/preflight.rs` and the `reconcile preflight` CLI. Take a
  catalog plus an alias → model map.
- **Checks:** every referenced field is projected with the same type and scale, and
  group mappings agree across inputs. Bind all model identities into the preflight
  fingerprint. The catalog and alias map must select exactly the inputs declared
  in the policy. Two selected models cannot use the same package/module/entity
  template. Schema results do not verify installation or source grants.
- **Tests:** a missing or optional field; type or scale mismatch between inputs;
  catalog reordering; and confirmation that changing any model filter changes the
  fingerprint.

### S4 — Indexed multi-input read (storage crate)

- **Files:**
  - `storage/src/model_projection/reconciliation/mod.rs`: generalize `evaluate()` to N
    inputs in the **same** repeatable-read transaction and the same live
    prefix/coverage/freshness checks;
  - new `group_read.rs`.
- **Reuse:** the existing per-input steps:
  - bound the canonical template set before filtering;
  - reevaluate canonical payloads with the installed model;
  - compare each projection row natively;
  - require the native count to match.

  Then feed the verified rows to the S2 grouping code.
- **Invariants:**
  - every input comes from one snapshot, one source plan and stream, and an exact
    active model revision;
  - one contract may contribute to only one input; a repeat gives `unavailable`;
  - leases are rechecked before and after commit;
  - errors are collapsed to `ReconciliationUnavailable` / `Authorization`.
- **Tests (owned PostgreSQL, mock source):**
  - equal, mismatched and cardinality-violating groups;
  - missing, extra, archived and filtered contracts;
  - multi-asset isolation;
  - exact overflow;
  - concurrent ingestion and model promotion between reading the inputs, which must
    give a coherent result or `unavailable`;
  - pruned or partial coverage;
  - lease expiry and revocation mid-read;
  - narrow-scope denial that is the same with or without hidden data;
  - budget edges.
- **No:** migration. Per-input reads stay within the existing 5 s timeout.

### S5 — Manifest and API

- **Files:** `runtime/src/reconciliation/mod.rs` (manifest entries gain `inputs`
  alias → pin; version 1 entries stay valid) and `api/reconciliation/{rest,graphql}.rs`.
- **API changes:** additive only — `groups`, per-input `contracts` and `evidenceClass`.
  GraphQL types grow by addition only.
- **Unchanged:** every existing guard (authentication before lookup, a full-scope
  check before resolving names, final delivery guards, the two-root GraphQL limit,
  and status codes).
- **Tests:**
  - REST and GraphQL return the same results;
  - pin drift on any input makes the catalog unavailable;
  - a model revision promotes mid-request;
  - source or caller access is revoked;
  - an older version 1 manifest still works;
  - output stays redacted.

### S6 — Policy library

These examples have documented assumptions, required fields, units and
counterexamples:

- **Synthetic, general:**
  - backing ≥ liabilities per asset (group-derived unit);
  - free + locked = total;
  - supply conservation (mint − burn = outstanding);
  - settlement (buy notional = sell notional + fees);
  - fee allocation (protocol + club share = fee pool).
- **Outcomia reference: binary supply conservation**, checked against actual
  `outcomia-canton` code:
  - for each binary market and outcome, `MarketReserve.completeSets` must equal
    Σ `PositionLot.yes` plus Σ `LimitOrder.quantity`, over open YES sell orders with
    `OutcomeEscrow` backing;
  - the NO side is the same.

  Sources: `Positions.daml` (`MarketReserve`, `PositionLot`) and `Orders.daml`
  (`LimitOrder`, `OrderBacking`). The rule applies before settlement only; a settled
  market has a `SettledReserve` instead.
- **Not in v0.5:**
  - multi-outcome conservation, because `MultiLot.counts` is a list and models cannot
    project list elements (see the roadmap's model-language track);
  - cash backing, because the backing amount is in a Token Standard holding from
    another package.

  Both are documented as known gaps.

### S7 — LocalNet acceptance and the 0.5.0 gate

- **Source:** the existing read-only operations runner, against an isolated
  destination namespace.
- **Prerequisite (your authorization):** the Outcomia binary-market DAR, with a few
  real markets, lots and sell orders, deployed on the developer LocalNet.
  - Today's LocalNet evidence uses the PoC DAR, which has no Outcomia contracts.
  - If deployment isn't authorized, run S7 against the PoC with a synthetic
    multi-model policy, and label the Outcomia example "fixture and owned SQL only".
- **Independent oracle:** recompute the same group sums from an authorized Ledger
  snapshot at the same completed boundary, in exact integers.
- **Controls:**
  - a deliberate mismatch, then restoration, using only state changes already
    authorized;
  - narrow-scope denial;
  - caller revocation;
  - restart.
- **Gate:** CI green; offline, owned-SQL and LocalNet evidence recorded separately;
  clean crate archives; release notes saying what a satisfied report does and does
  not mean.
- **Not part of S7:** publishing, crates.io upload or GitBook sync. Each needs its
  own instruction.

## 5. v0.5 acceptance criteria

- Version 1 policies, fingerprints, manifests and API responses are unchanged.
- Version 2 offline and indexed reports agree exactly on the same inputs, because
  they share one code path.
- Every negative case in S2–S5 fails closed with a finite sanitized code.
- Zero and absent stay distinct, and mixed units cannot be combined.
- At least one multi-model invariant passes on real LocalNet data, and its
  deliberate violation is detected.
- Docs state the limits:
  - current active state at a retained boundary, not history;
  - no cross-stream inputs;
  - no list or variant fields;
  - declared units are not authenticated;
  - remote/TestNet unverified.

## 6. Risks and dependencies

- **Query cost.** Several inputs at the v0.5 budgets could approach the 5 s statement
  timeout. S4 must measure it and record the numbers. Lower the budgets rather than
  raise the timeout.
- **Model language limits.** The list, variant and 16-model catalog limits block the
  Outcomia multi-outcome and P&L invariants. This doesn't block v0.5. It is tracked as
  a separate roadmap track.
- **Positioning.** Canton Index v0.10 has typed fields and plans aggregation. v0.5's
  distinct value is the coverage and authorization contract (complete scope, a
  coherent snapshot, drift detection, absent ≠ 0) rather than sums.
- **Stale `AGENTS.md`.** Its "Active task" line still describes the alpha.2
  publication. Update it when S2 is approved.
