# Predge settlement example (stand-in)

> **Stand-in, not Predge code.** Predge's Canton escrow is a design
> (Canton Dev Fund PR #1379); it is not built or deployed. The Daml here is
> CantonGrid's own mock, written to show typed, party-scoped reads over the
> fields agreed with Predge on 2026-12-24. It holds no real token, and its
> `canonical` and `signature` values are placeholders that no Predge key signed.

One settlement with a partial refund, read as four parties:

| Caller | `settlements` | `auditRecords` |
| --- | --- | --- |
| payer | its settlement | nothing |
| provider | its settlement | nothing |
| auditor | nothing | its record |
| outsider | nothing | nothing |

## Files

| File | Purpose |
| --- | --- |
| [`daml/PredgeSettlement.daml`](daml/PredgeSettlement.daml) | `SettlementRecord` (payer and provider observe) and `AuditorRecord` (auditor observes), LF 2.1 |
| [`tests/daml/PredgeSettlementTest.daml`](tests/daml/PredgeSettlementTest.daml) | IDE-ledger checks: four-party visibility and rejected amounts |
| [`models.json`](models.json) | The `settlements` and `auditRecords` typed models |
| [`split-policy.json`](split-policy.json) | Reconciliation check: `amountOwed + amountRefunded = amount`, exact |
| `*-payload.json`, `split-*fixture.json` | Offline preview and evaluation inputs; the LocalNet run creates its records from the payloads |
| [`localnet.py`](localnet.py), [`predge_ledger.py`](predge_ledger.py) | LocalNet runner: records, a separate PQS source, indexing, five-principal API checks |
| [`compose.yaml`](compose.yaml) | The example's own Scribe exporter on `127.0.0.1:18082` |
| [`test_localnet.py`](test_localnet.py) | Credential-free tests for the runner's helpers |

## Fields

`settlements`: `paymentId`, `payer`, `provider`, `auditor`, `verifier`, `asset`,
`amount`, `amountOwed`, `amountRefunded`, `outcome`, `criteriaHash`,
`deliveryDigest`, `issuedAt`, `attestationVersion`, `kid`, `canonical`,
`signature`, `paymentReference` (optional). Every row also carries `contractId`.

`auditRecords`: `paymentId`, `auditor`, `verifier`, `amountOwed`,
`amountRefunded`, `outcome`, `criteriaHash`, `deliveryDigest`, `issuedAt`,
`attestationVersion`, `kid`, `canonical`, `signature`. It shares `paymentId` with
`settlements`.

- **Amounts:** atomic-unit `Text` on the ledger, as in
  [predgeAI/x402-receipts](https://github.com/predgeAI/x402-receipts). CantonGrid
  serves them as exact `numeric` scale 0, up to 38 digits.
  - **Rejected, never rounded:** a fraction or a 39th digit fails projection.
  - **Ingestion stops:** a projection failure rolls back the whole page, so one
    oversized amount stops ingestion for the binding. The stand-in rejects such
    amounts at creation.
- **`verifier`:** a key id, not a Canton party.
- **`issuedAt`:** a Daml `Time`, served as ISO-8601 text.
- **`canonical`:** kept byte for byte. `predge-attest-v2` signs its SHA-256, so a
  reader needs the exact string to verify a signature.
- **`paymentId`:** the ledger does not enforce uniqueness. CantonGrid returns
  every matching record and hides none, so a reader can apply its own rule.

Not covered: the no-verdict withdrawal path (Predge hasn't decided whether it
gets a record), real tokens or Token Standard allocations, and signature
verification.

## Offline checks

From the repository root, with the CLI built (`cargo build -p cantongrid-cli --locked`):

```bash
cd examples/predge-settlement
CG=../../target/debug/cantongrid
$CG models validate models.json
$CG models preview models.json settlements settlement-payload.json
$CG models preview models.json auditRecords audit-payload.json
$CG reconcile validate split-policy.json
$CG reconcile evaluate split-policy.json split-fixture.json             # satisfied
$CG reconcile evaluate split-policy.json split-violation-fixture.json   # violated, off by one unit
$CG reconcile preflight split-policy.json models.json predge-example settlements
```

The fixture amounts are 25, 17.5 and 7.5 tokens at 18 decimals. They exceed
Int64, so any float or machine-integer conversion would show.

Daml checks need DPM with SDK 3.7.1 and, for `dpm test`, a working JDK 17+ in
`JAVA_HOME`:

```bash
dpm build                    # in examples/predge-settlement
(cd tests && dpm test)
```

On Apple silicon, DPM's `damlc` is an x86_64 binary and needs Rosetta.

## LocalNet run

This writes to the disposable LocalNet only: it uploads the DAR, allocates five
`cantongrid-predge-*` parties, and creates one settlement and one auditor record
in a single transaction. Reruns reuse them. From the repository root:

```bash
python3 scripts/dev.py localnet up
python3 scripts/dev.py pqs up
python3 scripts/dev.py storage up
(cd examples/predge-settlement && dpm build)
cd examples/predge-settlement
PYTHONPATH=../../scripts python3 -m unittest test_localnet
PYTHONPATH=../../scripts python3 localnet.py run --allow-ledger-writes
```

The runner starts `serve` and `index`, queries both models as each principal,
and checks:

- each principal sees exactly the rows in the table above, plus `operator`
  (signatory) seeing both;
- the three amounts come back as the same exact strings, and `canonical` is
  byte-identical to what was submitted;
- `settlement_split` is satisfied for `operator`, which covers all five parties;
  `payer`, `provider`, `auditor` and `outsider` each get 403, and an unknown
  policy name also gets 403, so a refusal doesn't reveal which names exist.

Party IDs, contract IDs, keys and tokens stay in the git-ignored `.local/predge/`.
[`localnet-evidence.json`](localnet-evidence.json) holds the result without them.

To save every principal's actual API responses (read-only, no ledger writes):

```bash
PYTHONPATH=../../scripts python3 localnet.py responses
```

[`localnet-responses.json`](localnet-responses.json) is the output from the
2026-12-25 run. Party IDs, contract IDs and the run's namespace are replaced
with labels such as `<payer party>`; everything else is the raw response body.

## Status

| Check | Result |
| --- | --- |
| Model validation, preview and reconciliation (offline) | Passed, CLI 0.5.0-alpha.4 source build |
| Daml build and IDE-ledger tests | Passed, SDK 3.7.1 (2 tests) |
| LocalNet run with four-party API queries | Passed 2026-12-25, Canton 3.5.7 / Splice 0.6.11 / Scribe 3.5.4; rerun also passed |

The tested LocalNet profile is Canton 3.5.7 with Scribe 3.5.4. Predge's own
tests ran on Canton 3.6.1, and CantonGrid doesn't support newer PQS versions
yet ([#70](https://github.com/kunal171/cantongrid/issues/70)).
