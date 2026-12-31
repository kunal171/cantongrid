# CantonGrid roadmap: v0.6 to v1.0

**Status:** proposed for review (2026-11-27), reconciled with `main` at `2277c1c`.
The version numbers are planning labels; release gates decide maturity. v0.5 is
planned in [cross-contract reconciliation](design/cross-contract-reconciliation.md).

**Positioning.** CantonGrid is a privacy-aware application data and financial
reconciliation framework for Canton. Indexing is its foundation. What sets it apart
is exact financial correctness within an explicit coverage boundary, temporal state,
reliable authorized delivery, and reproducible audit evidence.

## Two tracks that run alongside every release

**R — Remote validation.** Start as soon as authorized access exists; don't wait
for v1.0.

- Today: the remote HTTPS and PQS tunnel preflight is implemented but has never been
  run against a real remote source (`guide/remote-source.md`). Live remote and
  TestNet sources are outside the supported profile.
- Next step: get an authorized DevNet or TestNet participant with a read-only Ledger
  user and a restricted PQS role. Run the existing preflight, then ingestion, and
  record the results as a separate evidence class.
- Dependency: the funding proposal's Milestone 1 ("runs against a real validator")
  is this track.

**L — Model language and catalog limits.** Found while building Outcomia.

- **Model paths can't enter lists or variant payloads.** That blocks multi-outcome
  positions (`MultiLot.counts`) and full-set legs.
- **A catalog holds at most 16 models.** The Outcomia indexer already uses 16.
- **Aggregates group by at most 4 fields.**
- **Proposed fix:**
  - bounded, typed list-element and variant-constructor paths, with explicit index or
    tag and existing depth and node budgets;
  - a configurable catalog cap with a documented hard ceiling;
  - an impact analysis for each change.
- **Target:** design in v0.6, implementation by v0.7, because DAR evolution (D3)
  touches the same compiler.

## Configurable query cache

Compare the current model read path with bounded connection reuse first. Then
ship an embedded cache, an optional Redis or Valkey backend, and a provider
interface for Rust hosts. Operators select policies per model or operation.
Rollout requires output parity and measurable gains on the full API workload.
See the [cache pipeline and milestones](architecture.md#planned-query-cache).

## v0.6 — Historical state, explorer and inspection

**Builds on:**

- M7 bounded canonical as-of reads (`storage/src/temporal`): 4,096 pages,
  8,192 events, opaque cursors, explicit `unavailable`;
- the M5 inspector (`guide/inspector.md`);
- M2 direct lineage;
- the M9 owned-destination backup and restore (`guide/recovery.md`).

| Item | Remaining work | Notes |
| --- | --- | --- |
| D10 historical reconstruction | Harden coverage boundaries, stable pagination across restarts, explicit pruned/unknown. Replace caller-visible `asOfOffset` with opaque boundary references, as the brief requires. Today's query takes a source-local offset string. | A breaking API change: deprecate first and keep the old field one release. |
| Historical model semantics | **Decide** whether historical *model* projections are supported (they aren't today). If yes, version model revisions over time first. If no, document canonical-only history. | Decision gate. Historical reconciliation (v0.5 policies "as of" a boundary) depends on it. |
| D1 schema-aware explorer | A read-only CLI/API browser of authorized active and historical records: DAR signatures, model schema, filters, pagination. No new UI framework at first. | Reuses metadata, the model registry and scoped APIs. |
| D4 lifecycle visualization | Create/archive history and proven direct lineage. Inferred or application links are labelled separately; hidden parents are never reconstructed. | Reuses M2 lineage and M3 relationships. |
| D5 transaction inspector | Schema-aware event views, sanitized diagnostics, projection comparison. Committed records only, not a failed-transaction simulator. | Extends M5. Complements DPM Trace (#327) rather than competing. |
| D9 LocalNet snapshot workflows | Reproducible isolated *destination* snapshot and restore, fixture reset, identity and checkpoint checks. Never reset a shared validator or source PQS. | Extends recovery. A full ledger snapshot needs upstream support. |

**Gate:**

- an independent LocalNet inventory at an acknowledged boundary;
- create, archive, partial and pruned cases;
- pagination across restarts;
- revocation, with no interference from hidden events;
- exact rendering of nested types, within budgets;
- isolated restore with checksums and replay.

## v0.7 — DAR schema evolution and ecosystem tooling

**Builds on:**

- `metadata` (bounded LF 2.1 reader);
- `sync` (compare, plan, impact, evaluation);
- reviewed additive package handoffs (`guide/upgrades.md`);
- upgrade impact reports (M6).

| Item | Remaining work | Notes |
| --- | --- | --- |
| D3 upgrade validation | Classify every change as compatible, needs review, incompatible or unsupported. Cover fields added/removed/changed, numeric scale, choice and interface signatures where LF supports them, dependent models, relationships and policies, and generated schema diffs. Output CI-ready machine and human reports with artifact digests. Never guess a rename; never auto-approve. | Extends `sync/compare.rs` and `impact.rs`. Reconciliation policies join the impact set. |
| Track L implementation | List and variant paths and a configurable catalog cap. | Shares the compiler with D3. |
| D6 relationship graphs | Bounded graphs of package dependencies and model relationships. Static references, declared links and proven runtime lineage are labelled apart; runtime nodes need authorization. | Reuses qualified signatures and M3. |
| D7 Rust SDK (#407) | Not the same as CantonGrid's own client SDKs (Rust and JS/TS, in the funding proposal's M1–M3), which only call CantonGrid's API. D7 is about whether CantonGrid itself should use #407 to reach the Ledger API. Feasibility only: release, license, maintenance, API, and exact type and rights compatibility. Then a prototype behind a feature flag, if approved. The existing Ledger and PQS paths stay until parity tests pass. | New dependency, so it needs your approval. A "no-go" report is an acceptable result. |
| D8 DPM component | Feasibility: component contract, naming, manifest and distribution. Prefer a thin wrapper around the CLI. | Packaging in v0.8 if feasible. |

**Gate:**

- a fixture matrix of old and new DARs, including corrupt and unsupported artifacts
  and resource limits;
- deterministic graphs;
- no changes made during offline checks;
- activation and rollback regression tests;
- the SDK and DPM decisions recorded.

## v0.8 — Webhooks, model CDC and integrations

**Builds on:** M8 durable delivery (`storage/src/delivery`), which has:

- private subscriptions and receipts (migration 011);
- replay, monotonic ACK, and explicit retention gaps;
- atomic bootstrap (migration 012).

It is pull-based long-polling of canonical lifecycle events only.

| Item | Remaining work | Notes |
| --- | --- | --- |
| D2 webhooks | An outbound worker over existing subscription receipts, with: <ul><li>delivery attempts stored in owned storage (**new migration**);</li><li>at-least-once delivery with stable scoped idempotency keys;</li><li>bounded retries with backoff and jitter, and a dead-letter state;</li><li>operator-approved destinations, HTTPS only and no redirects;</li><li>SSRF protection, including DNS rebinding and private or metadata addresses;</li><li>signed requests with secret rotation.</li></ul> Re-authorize before every send and retry. Never log payloads or secrets. | New outbound HTTP client, so it needs dependency approval. No exactly-once promise. |
| Model CDC | First define the transaction's change identity, before/after visibility, and behaviour across revision activation and rebuilds, plus the baseline handoff. Build on the canonical outbox; don't poll mutable SQL. Version the stream schema and signal resets. | Depends on the v0.6 decision on historical model semantics. |
| Optional adapters (Kafka etc.) | Feature-flagged adapters, after approval. | Core delivery must not depend on them. |
| D8 packaging | If v0.7 feasibility passed. | |

**Gate:**

- crash after send but before ACK;
- receiver deduplication example;
- duplicate deliveries, timeouts, non-2xx responses, restarts, gaps and poison events;
- revocation, SSRF and signature tests;
- atomic create, archive and model-change delivery;
- bounded queue pressure.

## v0.9 — Audit evidence and financial policy library

**Builds on:** v0.5 reconciliation reports, fingerprints and manifest pins, plus
v0.6 historical boundaries.

### Reconciliation timeline

Evaluate a pinned financial policy at each relevant committed update in an
authorized, retained window. Report the first observed failure, recovery and
coverage for the expected business inventory. The first integration targets
one Outcomia supply policy, one market registry and one participant. It
depends on indexed grouped evaluation (S4) and verified historical boundaries.

1. Check the expected inventory and the retained interval. Return
   `unavailable` for gaps, stale evidence or invalid grants.
2. Replay complete transactions with the same model and policy revisions.
   Test a repaired breach, an atomic update, and access loss.
3. Compare affected-group evaluation with full replay, including changes to
   both sides of a group move. Benchmark journal reads and end-to-end latency.

Fixtures and owned PostgreSQL tests demonstrate the approach. The gate for
shipping is a LocalNet run with authorized application contracts and
reproducible evidence for a complete window. See the
[experiments and design](design/coverage-aware-reconciliation.md).

| Item | Remaining work | Notes |
| --- | --- | --- |
| Versioned evidence report | A canonical serialization and digest binding policy, model, source identity, boundary handle, coverage and results. Stored in owned storage (**new migration**) with retention and access rules. | A digest proves the report wasn't altered, not that the ledger data is true or that anyone is solvent or compliant. |
| Independent recomputation | Recompute from the same authorized inputs and pinned definitions while they are retained. Detect tampering. Clearly mark missing evidence. | Needs the v0.6 historical boundaries. |
| Operator-private findings | Which groups or contracts failed, visible only to the authorized operator, with redaction and revocation. | Deferred from v0.5 (question Q1). |
| Optional signing | A separate threat model and key-management approval. | |
| Policy library | Templates for exchange collateral and fees, custody, token supply, payments and lending, each with assumptions, units, coverage and counterexamples. Outcomia is a reference mapping only. | Grows from the v0.5 S6 examples. |

**Gate:**

- reproducible digests and independent recomputation;
- tamper, missing-evidence and unsupported-policy cases;
- retention and revocation;
- one end-to-end workflow with a deliberate mismatch and a restored pass.

## v1.0 — Remote acceptance, security review and adoption

- **Remote:** track R evidence on an authorized DevNet/TestNet profile, covering:
  - TLS;
  - restricted PQS;
  - credential rotation and grant revocation;
  - recovery and upgrades;
  - source identity.
- **Benchmarks:** documented workloads with hardware and configuration, coverage,
  throughput, p50/p95/p99, memory, storage and recovery. Compare with other tools only
  on equivalent workloads.
- **Security:** threat model, independent review and fixes for release blockers;
  backup, disaster recovery, upgrade and rollback runbooks; and monitoring with no
  private-data leaks.
- **Adoption:** at least two external pilot applications beyond Outcomia (needs
  partner agreement), plus a support policy, a compatibility matrix and incident
  response.

If remote access is still unavailable, report that as the blocker. Never claim
production acceptance without it.

## Conflicts to resolve before funding or scheduling

1. **The funding proposal's milestones don't match this roadmap.**
   `docs/proposal/2026-11-RFP-20-Individual-cantongrid.md` has four milestones:
   - "real validator";
   - "synchronizers and party migration";
   - "typed change feed and scale";
   - "adoption".

   This roadmap leads with reconciliation, history, upgrades, webhooks and audit
   evidence. Either rewrite the proposal around these versions, or map them
   explicitly. For example, track R corresponds to its Milestone 1, and v0.8 to its
   Milestone 3. Get Champion feedback first.
2. **Multiple synchronizers and party migration** are in the proposal but not in the
   brief. Interfaces and reassignments are unsupported today. Decide which release
   carries them, if any.
3. **Opaque boundaries** (brief) versus today's caller-supplied `asOfOffset`. This
   needs a deprecation path (v0.6).
4. **Avoid duplicating funded tooling.** Canton Index (#319) for general indexing,
   the Rust SDK (#407), the Deployment Toolkit (#322), the Package Analyzer (#130)
   and DPM Trace (#327) should be integrated or complemented, not rebuilt. D5 and D3
   in particular must be positioned against #327 and #130.

## Prerequisites outside this repository (needed for Outcomia, not for v0.5)

- **Outcomia multi-outcome invariants and per-party P&L** need:
  - track L;
  - Daml receipt templates in outcomia-canton for redemptions, splits and merges, and
    per-party full-set legs;
  - remote deployment.
- **Deploying the Outcomia DAR on LocalNet** for v0.5 S7 needs your authorization.
