# CantonGrid

CantonGrid is an open-source application data layer for Canton.
Define which Daml contracts and fields your app needs. CantonGrid keeps
authorized state and lifecycle history in PostgreSQL and generates typed
models for REST, GraphQL and TypeScript. Read access follows each caller's
party grants.

Outcomia is the first application example; the engine is generic.

[Guide](https://kunal171.github.io/cantongrid/) · [GitBook](https://shady-3.gitbook.io/cantongrid/) · [Quickstart](docs/guide/quickstart.md) ·
[PoC](docs/guide/localnet.md#the-poc) · [TypeScript SDK](docs/guide/typescript-sdk.md) ·
[Java and Python SDKs](docs/guide/client-sdks.md) ·
[Architecture](docs/architecture.md) ·
[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

[Latest stable: 0.4.1](https://github.com/kunal171/cantongrid/releases/tag/v0.4.1)
· [Prerelease: 0.5.0-alpha.5](https://github.com/kunal171/cantongrid/releases/tag/v0.5.0-alpha.5) (offline grouped reconciliation preflight)

```bash
cargo install cantongrid-cli --version 0.4.1 --locked
cantongrid init ./my-demo
cantongrid fixture run ./my-demo/cantongrid.json --party A
```

## What it does

- **Ingestion:** reads from the snapshot forward, with atomic checkpoints and
  separate source and caller grants.
- **Models:** exact projections, generated TypeScript and GraphQL, filters,
  sorting, staged rebuilds and aggregates.
- **Composition:** direct lineage, declared relationships, typed joins and a
  developer inspector.
- **Delivery:** resumable contract lifecycle feeds with an atomic bootstrap
  and at-least-once delivery.
- **Reconciliation:** check indexed contracts against exact numeric policies
  and compare grouped totals in offline fixtures in the 0.5 prerelease.
- **Operations:** readiness checks, preflight, backup and restore checks, and
  reviewed package upgrades.

**Supported profile.**
- **Software:** node-local Canton 3.5.7, Scribe 3.5.4 (schema041) and PostgreSQL
  17.12.
- **Experimental:** temporal reads.
- **Not supported:** historical model bindings, model CDC, interfaces and
  reassignments, multi-tenancy and public Scan.
- **Unverified:** remote networks (TestNet and MainNet) and production use.

Evidence for each feature is in [verification](docs/verification.md), and upgrade
steps are in [releases](docs/releases.md#upgrading).

## Roadmap

**Reconciliation timeline.** Replay exact financial checks across a retained,
authorized transaction window. The goal is to show when a check first failed,
when it recovered, and whether the expected markets or pools were covered.
Fixture and owned PostgreSQL experiments reproduced failures that a closing
snapshot misses. The first planned integration uses one Outcomia policy and
one participant.

[Roadmap](docs/roadmap.md#reconciliation-timeline) ·
[Reproduce the experiments](examples/reconciliation/timeline/README.md)

## Notes

- **Language:** the runtime is Rust. The Python scripts are local development
  tools.
- **License:** [Apache-2.0](LICENSE).
