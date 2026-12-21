# Contributing

Read [AGENTS.md](AGENTS.md), [architecture](docs/architecture.md),
[security](docs/security.md) and the [next steps](docs/README.md). The current work is
Phase 4 model integration; use [existing examples](docs/guide/models.md) rather
than adding application-specific branches.

## Setup and checks

Requirements: Rust/Cargo 1.100.0 with rustfmt/Clippy, Python 3.11+. Docker/Compose
with `up --wait` support is needed only for database/source-dependent checks.
`rust-toolchain.toml` pins the compiler and components for rustup users.

```bash
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.100.0 test --workspace --locked
python3 -m unittest discover -s scripts/tests -v
python3 -m unittest discover -s examples/poc -p 'test_*.py' -v
python3 scripts/dev.py release check
python3 scripts/dev.py check resources
```

After dependencies are fetched, add `--offline` to Cargo checks. Keep Cargo.lock
committed. Check free disk space and reuse one Cargo target before large builds.

For the separate owned PostgreSQL fixture:

```bash
python3 scripts/dev.py storage up
export CANTONGRID_DESTINATION_URL='host=127.0.0.1 port=5442 user=cantongrid_owner password=local-cantongrid-only dbname=cantongrid'
cargo +1.100.0 test -p cantongrid-storage --locked -- --ignored --test-threads=1
cargo +1.100.0 test -p cantongrid-models --locked -- --ignored
cargo +1.100.0 test -p cantongrid-cli --test workflow durable_cli --locked -- --ignored
cargo +1.100.0 test -p cantongrid-cli --test workflow model_registry --locked -- --ignored
cargo +1.100.0 test -p cantongrid-cli --test workflow model_installation --locked -- --ignored
cargo +1.100.0 test -p cantongrid-cli --test runtime --locked -- --ignored --test-threads=1
cargo +1.100.0 test -p cantongrid-pqs destination_owner_cannot_be_used_as_a_source_reader --locked -- --ignored
python3 scripts/dev.py storage stop
```

These are public disposable database defaults. Stop preserves data. Storage
schema tests run serially because upgrade controls temporarily change schema
state inside a rollback-only transaction. Runtime integration tests also run
serially because they share the destination's installation lock. LocalNet
checks need their own matching credentials and setup; see [tools](scripts/README.md).
An ignored test is not a passing test until executed.

## Rust coverage

From the workspace root, use Tarpaulin 0.39.0 with the pinned Rust toolchain.
[tarpaulin.toml](tarpaulin.toml) enables LLVM coverage for the crate code,
includes spawned CLI servers, and reuses its own build directory.

```bash
cargo install cargo-tarpaulin --version 0.39.0 --locked
cargo tarpaulin --workspace
```

The workspace command runs the default tests and writes
`target/tarpaulin/tarpaulin-report.json`. For database coverage, follow the
[PostgreSQL CI steps](.github/workflows/ci.yml) to load the disposable fixtures
and set their connection variables. For example, measure the synthetic PQS
reader tests after setting `CANTONGRID_TEST_PQS_FIXTURE_URL`:

```bash
cargo tarpaulin -p cantongrid-pqs --test source_paging \
  --output-dir target/tarpaulin/pqs-fixture -- --ignored
```

This targeted report covers the CantonGrid reader code exercised by that
suite. Compare line coverage only across runs with the same test selection
and fixtures, and review state invariants separately. See the
[coverage audit](docs/verification.md#rust-coverage-audit-2026-12-21) for the
measured workspace and PQS results.

## Change requirements

- Use small commits. Add regression tests for behavior, privacy, precision or
  recovery changes. Comment data structures, functions and non-obvious calculations.
- Keep unit tests in dedicated files such as `module/tests.rs` and public
  workflows under `crates/<crate>/tests/`. Reuse local fixtures across related
  scenarios.
- Keep source/caller permissions independent. Unknown rights fail closed; counts,
  cursors and errors must not reveal inaccessible records.
- Preserve exact values, source-local positions and atomic state/checkpoint/outbox.
  Do not infer missing history or archives.
- Applied migrations are immutable. New runtime dependencies need a purpose,
  compatibility/license review and maintainer approval.
- Keep secrets, local party IDs and private payloads out of git/logs/issues. Use
  synthetic fixtures and [private security reporting](SECURITY.md).
- Do not submit ledger transactions, upload DARs, change application parties/grants
  or modify another repository without authorization. Source readers stay read-only.

## Security and pull requests

On Linux x86_64, run the pinned security tooling:

```bash
python3 scripts/dev.py security install
python3 scripts/dev.py security check all
```

It checks RustSec, dependency licenses/sources, full-history and eligible-tree
secrets, and Actions syntax. No blanket advisory/scanner ignores. Other platforms
can run the same pinned upstream versions listed in `scripts/devtools/security.py`.

Target `main`. Explain the problem, changed behavior, validation and limits. Label
fixture, owned-Postgres and LocalNet evidence accurately. Follow the
[release checklist](docs/releases.md) before tagging. Contributions use Apache-2.0;
include provenance and required notices for third-party code.

Docs live under `docs/`; update `docs/SUMMARY.md` with navigation changes. Keep
commands executable, distinguish available/planned behavior, and fix links when
merging pages. [Publishing configuration](docs/README.md#publishing) uses the same
Markdown for GitBook.

## TypeScript SDK

`npm --prefix sdk/typescript ci` installs the development compiler.
Run `npm --prefix sdk/typescript test` for type and transport checks.
With the owned PostgreSQL fixture configured through
`CANTONGRID_DESTINATION_URL`, run `npm --prefix sdk/typescript run test:integration`.
It installs the npm archive in a temporary app and exercises the real Rust API
against synthetic source permissions and contracts.
