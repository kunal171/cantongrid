# Architecture

- **Languages:** the indexer and APIs are written in Rust. Python under
  `scripts/devtools` only manages local infrastructure and checks.
- **Applications:** they supply template selections and model mappings. The
  engine has no application-specific branches.

```mermaid
flowchart LR
    L[Ledger user and current rights] --> W[Source authorization checks]
    P[Read-only PQS source] --> W
    W --> D[(Owned PostgreSQL)]
    C[Caller token and current grants] --> A[REST / GraphQL]
    D --> A
    M[Model definitions] --> T[Validation / compiler / evaluator]
    T --> D
```

| Crate | Responsibility |
| --- | --- |
| `core` | Exact values, source identity, lifecycle, visibility, leases, lineage proofs |
| `postgres` | Restricted connections, redacted errors |
| `pqs` | Version-checked read-only snapshot and update paging |
| `ledger` | Current source-user and grant checks, HTTPS |
| `storage` | Migrations, state, history, checkpoints, outbox, projections, relationships, joins, inspector, reconciliation |
| `runtime` | Worker, caller authentication, REST/GraphQL |
| `models` | Definitions, exact evaluation, schema and client generation |
| `metadata` | Offline DAR / LF 2.1 signature extraction |
| `sync` | DAR-driven schema sync and impact reports |
| `cli` | Commands |

## Source

**Access.**
- **PQS:** a SELECT-only PQS role that isn't the owner.
- **Ledger:** a separate Ledger credential with exactly the configured CanReadAs
  set.
- **No migrations:** the source is never migrated.

| Schema041 interface | Use |
| --- | --- |
| `active(qname, offset)` | Active snapshot at a retained boundary |
| `creates` / `archives(qname, from, to)` | Inclusive interval, resuming after the acknowledged event key |
| `oldest_offset`, `latest_offset`, `pruned_offset` | Bounds inside the same snapshot |

**Paging.**
- **Ordering:** repeatable-read pages ordered by offset and then the event key,
  so events at the same offset aren't skipped.
- **Archives:** schema041 omits archive witnesses, so an archive needs a create
  that was already observed. A missing row isn't an archive.
- **Bounds:** history starts at the snapshot and moves forward. Pruned or
  regressed bounds stop progress.

**Exercises (opt-in tree mode, migration 009).**
- **Receipts:** atomic forward transactions record exercise receipts.
- **Lineage:** typed creation metadata feeds direct lineage (migration 010).
  - **Proof:** an edge is proven only from a complete recorded subtree.
  - **Partial views:** they can show children without the factory, so a general
    immediate-parent proof isn't claimed.

**HTTPS.**
- **Endpoints:** Ledger and health endpoints may use certificate-verified HTTPS
  (`reqwest` with Rustls).
  - **Not allowed:** redirects, proxies and plaintext fallback.
  - **Identity:** the transport and identity provider are part of the source
    identity.
- **PostgreSQL:** stays numeric-loopback, so a tunnel is needed for remote PQS.
- **Identity provider:** the issuer and the returned identity provider must both
  match explicit settings.

## Destination

**Migrations.**
- **Applying:** `storage init` applies checksummed migrations 001–012.
- **Opening:** opening a store only verifies them.

**One transaction per page.**
- **What it contains:** canonical state, evidence, history, model changes, the
  checkpoint and the outbox.
- **Locking:** source-scoped advisory locks coordinate writers.
- **Stale workers:** expected-checkpoint checks reject them.
- **Duplicates:** an exact duplicate delivery has no effect.
- **Uncertain commits:** reconnect and inspect before retrying.

**Plans.**
- **Identity:** a plan binds the source, network, generation, templates, parties
  and endpoints.
- **Credential rotation:** it keeps the identity.
- **Changing source:** needs a reviewed generation.
- **Offsets:** they're source-local, not global heights.

**Fixture path.**
- **Journal limits:** 256 batches, with up to 1,000 events or 1 MiB per batch, and
  16 MiB per generation.
- **Live indexing:** writes rows directly.
- **Retention:** history grows, and there's no automatic retention.

## Models and queries

**Registry and install.**
- **Registry:** immutable definitions by namespace, name and revision.
- **Install:** compiles a private table and verifies columns, keys, indexes,
  ownership and grants.
- **Shared tables:** identical definitions share a table, and every row keeps its
  stream and contract.

**Binding.**
- **Locking:** binding and staged rebuilds take the ingestion lock.
- **Atomic updates:** create and archive updates join the canonical transaction.
- **Staged targets:** a staged target is filled in pages while ingestion queues
  changed IDs for catchup.
- **Activation:** checks the old binding and an empty queue, then switches.

**Reads.**
- **Paging:** caller-scoped counts and keyset pagination in one snapshot.
- **Payloads:** payloads are encoded only for the page.

**Composition**, all in `storage::model_projection` and `storage::lineage`:
- **Relationships:** pin target revisions and resolve only visible endpoints.
- **Joins:** intersect visibility before fanout, and hash visible results for
  cursor invalidation.
- **Inspector:** reads committed provenance and compares SQL records natively.

**Upgrades.**
- **Manifest:** binds the old and new additive selection, the checkpoint, the DAR
  hash and the targets.
- **Migrations:** 007 keeps handoff evidence and 008 holds paged jobs.
- **Publication:** reads and ingestion are blocked until a complete prefix is
  ready. The final page switches the selection and the aliases.

**Metadata and sync.**
- **Metadata:** `cantongrid-metadata` reads DAR ZIP entries in memory, checks
  payload hashes and decodes a metadata-only protobuf projection of the official
  LF schema (vendored, Apache-2.0, see NOTICE).
- **Sync:** reuses it, together with the model compiler. Removals and type changes
  stop generation, and renames are never guessed.

## Planned query cache

Cache the first page and exact filtered count of current model queries in the
shared REST and GraphQL read path. Embedded memory runs inside `cantongrid serve`.
Operators can use a Redis or Valkey endpoint to share entries across replicas.
Rust hosts can register a provider compiled into their app.

### Configuration

This draft shows the `api.cache` section. The default is `off`. An exact
model-and-operation rule overrides a model-wide rule, then the default applies.
Validate policy references, duplicate rules and resource limits at startup.
Apply cache configuration changes on restart.

```yaml
api:
  cache:
    default_policy: "off"
    max_retained_payload_mib: 64
    max_concurrent_fills: 8
    policies:
      local:
        backend: memory
        ttl_seconds: 10
        max_weight_mib: 32
        max_entry_kib: 256
      shared:
        backend: redis
        endpoint_env: CANTONGRID_CACHE_URL
        key_prefix: outcomia:production
        ttl_seconds: 30
        max_entry_kib: 256
        timeout_ms: 25
        on_error: bypass
    rules:
      - model: outcomia.market_summary
        operation: query
        policy: local
      - model: outcomia.club_dashboard
        operation: query
        policy: shared
      - model: outcomia.positions
        policy: "off"
```

Set a process-wide limit on retained memory-cache payloads alongside per-policy
weights, per-entry limits and a separate budget for concurrent fills. Measure
process memory to account for keys, eviction overhead and responses in flight.
Configure shared-cache memory and eviction on the cache server. TTL limits
entry retention. PostgreSQL determines whether an entry is still current.
The shared backend gets its endpoint and credentials from the named environment
variable. Use verified TLS
for remote endpoints and restrict the cache account to its key prefix. With
`bypass`, a timeout or backend error runs the normal SQL query. Operators who
require the backend can choose `unavailable` to return HTTP 503 instead.
Rust hosts register their provider under a name and validate its settings.
Operators select that name in a policy and supply the provider's settings there.

### Read pipeline

```mermaid
flowchart LR
    A[Check caller grants, source health and query options] --> B{Eligible cache policy?}
    B -->|Off or ineligible| D[Read page and count in PostgreSQL]
    B -->|Enabled| V[Read current model version from PostgreSQL]
    V --> H{Usable cache entry?}
    H -->|Hit| E[Build response with a fresh cursor]
    H -->|Miss or backend bypass| M[Coalesce equivalent reads and cache eligible results]
    D --> E
    M --> E
    E --> F[Run final guards and enforce response limits]
```

Use the existing caller authorization binding and normalized query semantics.
Key each entry by deployment and destination identity, source generation,
caller binding, model revision, policy fingerprint, query options, page size
and data version.
Keep versions and cache status private. Store the successful page, count and
unsigned continuation position together as an immutable typed value. Preserve
exact numeric strings, row order, `visibleTotal` and model fingerprints across
hits and misses. Let each transport shape its response, issue a fresh cursor,
and apply its existing authorization and encoding guards. Keep
`Cache-Control: no-store` on the response.

A hit serves data as of its version check against the authoritative destination.
Read a miss's data version, page and exact count in one repeatable-read snapshot.
If ingestion advances between the lookup and the miss query, publish the page
under the version read with its rows. A late fill stays under its original
version. Test the existing stream revision and model binding activation as the
first version source. If a dedicated version is needed, update it in the same
transaction as the projection. Verify that cache reads preserve source-prefix,
schema and upgrade-gate checks. Cover ingestion, promotion, rollback, selection
handoff and database restore. Rotate the cache namespace on restore or
destination replacement to invalidate old shared entries.

### Throughput design

- **Reuse database connections.** `Store::open_env` currently connects and
  verifies the destination on every open. Measure a bounded read pool with the
  current schema and ownership checks intact. Size the aggregate pool across
  API replicas so the indexer and maintenance retain capacity. Replace the pool
  when the destination settings or credentials change. Return the connection
  before a Redis call, a wait for another fill or response encoding.
- **Keep the hit path small.** Use a short validated metadata read and one
  backend lookup to skip the row and exact-count SQL. Cache an immutable value
  for memory hits so sharing it avoids cloning the full page. Reuse a compiled
  GraphQL schema only for the same freshly authorized set of active bindings.
  Measure connection and schema reuse independently of the result cache.
- **Bound work during misses.** Share one fill per authorized versioned key
  within a process. Give each waiter its own authorization and deadline. Keep
  the database permit until blocking work exits and apply PostgreSQL statement
  and lock timeouts. Bound cache calls, queued waiters and fallback queries so
  a cold cache or backend outage respects the same admission budget. After
  repeated backend failures, pause lookups and writes briefly and allow one
  recovery probe instead of paying a timeout on every request.
- **Keep uncached reads efficient.** Profile query plans for the first reference
  models under ingestion. Review indexes against actual visibility predicates,
  sort order and exact counts. Measure their write cost before adopting them.
  With caching off or the query ineligible, use the ordinary read path without
  a separate cache version lookup.

See [PostgreSQL snapshot isolation](https://www.postgresql.org/docs/17/transaction-iso.html#XACT-REPEATABLE-READ)
and the [Tokio blocking task behavior](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html).

### Implementation milestones

| Milestone | Deliverable and acceptance |
| --- | --- |
| Baseline and config | Measure authorization, database connection setup, schema construction and row/count SQL separately. Compare bounded connection and immutable schema reuse with the current path. Add config validation and check that existing configs still work with caching off. |
| Embedded cache | Prototype bounded memory with Moka for allowlisted first pages and full-source callers. Coalesce concurrent misses for the same authorized version. Verify count and cursor parity, expiry, oversize bypass, revocation, source outage and concurrent updates. |
| Shared cache | Add one optional Redis-compatible adapter with bounded operations. Verify Redis and Valkey compatibility and test two API replicas through cache outages, rolling restart, model changes and restore. |
| Party subsets and custom providers | Verify that a change visible only to another party leaves the caller's cache version unchanged. Give Rust hosts a typed provider contract for lookup and expiring writes. Keep policy, authorization, version checks and response encoding in the runtime. |

### Release benchmark

Measure the full REST and GraphQL request paths in a release build. Compare the
current baseline, cache-off with any connection or schema reuse, embedded memory,
and the shared backend with at least two replicas. Use identical data, grants,
query mix and database connection budgets. Run repeated first pages, diverse
filters, cold starts, active ingestion and shared-cache outages. Compare each
mode at the same load and find the sustained throughput at the same latency
and error targets.

Record requests per second, p50/p95/p99, pool wait, SQL calls per request,
hit rate, process and backend memory, and ingestion lag. Require matching row
order, values and counts at the same snapshot, equivalent cursor behavior, and
passing authorization and version tests. Ship a backend when it reduces API
latency or database work for its target workload. Check that cache-off and
fallback runs stay within the measured baseline variation at normal load and
that overload stays bounded. Review dependencies and owned-destination schema
changes before implementation.

## Delivery and history

- **Temporal reads:** rebuild membership at an acknowledged offset from immutable
  create and archive evidence. Incomplete or over-budget history is unavailable.
- **Delivery:** reuses the transactional outbox.
  - **Subscriptions (migration 011):** caller-bound, with random receipt cursors.
  - **Locking:** reads, ACKs and pruning serialize on the writer lock.
  - **Gaps:** pruning marks a gap only for unacknowledged visible events.
- **Bootstrap (migration 012):** captures the baseline and the feed anchor under
  the writer lock.
- **Health:** source health, worker freshness, public readiness and operator
  counters are kept separate.

## Dependencies

New third-party dependencies need review and approval. Recorded decisions:

| Component | Decision |
| --- | --- |
| `canton-lf` 0.3.2 | Not added: its ZIP 2.x fails RustSec policy |
| Official LF archive schema | Vendored metadata projection; paths and checksums in `crates/metadata/src/wire.rs` |
| `zip` 9.8.1 | Default features off, DEFLATE only, no disk extraction |
| `prost` 0.14.6 | Decodes only after SHA-256 matches |
| `reqwest` `rustls` feature | Approved 2026-11-21; adds ISC and CDLA-Permissive-2.0 to the license allowlist |
