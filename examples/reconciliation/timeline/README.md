# Reconciliation timeline experiments

Run the fixture experiments with CantonGrid 0.5.0-alpha.5 or a build from `main`.

```sh
cargo build --locked -p cantongrid-cli
python3 examples/reconciliation/timeline/run.py --cli target/debug/cantongrid
python3 examples/reconciliation/timeline/changed_groups.py --cli target/debug/cantongrid
```

The first experiment calls the Rust evaluator on committed states in a
synthetic sequence. A one-unit drift at offset 31 is repaired at offset 90.
The endpoints pass and the full window has a violation. When both sides move
in one transaction, the single resulting snapshot passes. The script also
checks missing updates, an access gap, exact and conflicting retries, delivery
out of order, conflicting offsets and the window budget. Of 64 generated
traces, 24 contain a breach while both endpoints pass.

The synthetic manifest supplies expected sequence numbers. Production
coverage must come from verified retained journal intervals. Numeric gaps in
participant offsets occur normally and cannot identify missing updates.

The second experiment compares full evaluation against rechecking changed
groups across 72 updates and 64 synthetic markets. Every comparison and every
per-check counter match. Full evaluation sends 18,420 rows to the evaluator.
Rechecking affected groups sends 372 rows after a 256-row baseline. These are
input-work counts. They exclude database reads, journal proof, baseline cost
and process overhead. An escrow move touches both of its groups. The negative
control misses one violation when only the destination is rechecked.

## Owned PostgreSQL control

With a disposable PostgreSQL destination and `CANTONGRID_DESTINATION_URL` set,
run the integration experiment:

```sh
cargo test --locked -p cantongrid-cli --test runtime reconciliation_timeline -- --ignored --test-threads=1
```

The real historical REST API reads seven boundaries from owned storage. A
synthetic source authority supplies the grants. The test checks the drift,
repair and atomic update after restart, plus rejection beyond the indexed
head and after revocation. It passes the returned synthetic rows to the
offline grouped evaluator. It does not use a Canton participant or expose a
new indexed reconciliation endpoint.
