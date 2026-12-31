# Coverage-aware reconciliation research

Research dated 2026-12-31. The experiments use CantonGrid `0.5.0-alpha.5`,
synthetic fixtures and owned PostgreSQL. The proposed features are designs.

## What the experiment found

The grouped evaluator builds its group keys from the supplied rows. Removing an
entire zero-balance market returns `satisfied` for the rest. Replacing that market
with a different zero-balance market also returns `satisfied`, with the original
group count. The existing report correctly identifies its evidence as
`supplied_fixture_only`. Neither the arithmetic nor a count can establish which
markets were in scope.

The reproducible experiment under `examples/reconciliation/coverage`
ran six fixture cases. A separately declared set of market keys caught both
omissions. A second probe changed only a model revision and its filter. Both
versions passed schema preflight and had different fingerprints, but matched
two and one reserve payloads respectively. This suggests reviewing the
financial effect of a candidate model as part of promotion.

As a control, 14 existing v1 storage tests and one REST/GraphQL test passed
on isolated PostgreSQL 17.12. They exercised permission changes, pruning,
staleness, projection drift and concurrent changes. Those controls address
read and authorization integrity. The synthetic experiment tests a different
question about the business population the policy was expected to cover.

## Public prior art

| Tool or pattern | Public capability relevant to this work |
| --- | --- |
| [Canton Index v0.11.0](https://github.com/InfraDAO/canton-indexer-releases/releases/tag/v0.11.0) | PQS ingestion, TOML filters, document projections, indexed fields and filter lifecycle. The release repo documents the tools. The engine source is private. |
| [Noves Data App](https://github.com/Noves-Inc/canton-data-app) and [Blockdaemon Canton Data Services](https://www.blockdaemon.com/canton-data-services) | Authorized balances and activity, financial exports or normalized data for reconciliation, and historical or offset-stamped reads. |
| [OpenZeppelin Canton DEX](https://docs.openzeppelin.com/canton/guides/settle-a-trade) | Verify a particular swap using the settlement receipt and before/after reserves and balances. |
| [Great Expectations](https://docs.greatexpectations.io/docs/0.18/cloud/validations/manage_validations/), [OpenLineage](https://openlineage.io/docs/spec/facets/dataset-facets/data_quality_assertions/) and [dbt audit helper](https://github.com/dbt-labs/dbt-audit-helper) | Validation history and published test outcomes, plus exact row comparisons between old and new models. |
| [GAO Financial Audit Manual](https://www.gao.gov/assets/gao-24-107278.pdf) | Established completeness controls start with a defined population and examine the reliability of its source. |

I found no public implementation in this review that combines an independently
declared Canton application inventory, current party authorization, pinned
multi-model inputs at one boundary, exact reconciliation, and shareable
evidence that distinguishes an inaccessible population from a real violation.
These sources establish overlap and opportunity. They cannot establish
worldwide novelty or rule out unpublished implementations.

## Build first: reconcile against an expected inventory

1. **Start with one source and one business inventory.** Use an explicitly
   selected market or pool registry with separately reviewed provenance. Read
   it at the same source-local boundary as the grouped inputs. Require the
   inventory's existing authorization and the full input scope. An operator
   declaration can support a pilot and must be labelled as declared. Copying
   the observed groups into the inventory would make the check circular.
2. **Compare exact keys inside the authorized boundary.** Validate membership,
   uniqueness and active-group lifecycle with typed composite keys. Equal
   counts are insufficient. An absent or mismatched required inventory, unknown
   freshness, pruned history, or changed grants yields `unavailable` without
   partial totals. When coverage is available, treat a missing reserve for an
   observed group according to policy cardinality. A truly empty inventory
   also needs an explicit policy rather than an automatic pass.
3. **Report business coverage and read coverage separately.** A match means the
   expected group keys were represented. Contract completeness within a group
   still depends on the authorized source and input selection. Retain the
   inventory identity, boundary and model/policy revisions for reproducibility.
   Keep group keys and mismatch detail operator-private; share a date, method
   and counts only when disclosure is authorized. Recheck grants before
   delivering evidence.
4. **Prove failures before expanding scope.** Run S4 indexed reconciliation
   with the owned PostgreSQL fixture and an inventory at the same snapshot.
   Exercise an omitted group, a same-count substitution, an unexpected group,
   a stale inventory, an authorized missing reserve, a normal close, a
   concurrent change, and permission loss. Then use a LocalNet application
   example with a separately reviewed registry.

A successful result is scoped to the declared inventory and authorized input
contract set. A participant's projection cannot establish global ledger
completeness. [Canton privacy model](https://docs.canton.network/overview/reference/ledger-model/privacy)

## Follow-on experiments

- **Policy impact before DAR/model promotion.** Run the same policy on old and
  candidate projections over the same authorized input snapshot and compare
  group coverage and outcomes. Start with a report-only command. Fail the
  comparison on a missing baseline or incompatible model. A changed model
  fingerprint identifies a revision change. The dual run shows whether the
  policy's population or result changed. The fixture filter probe demonstrates
  the need, while the indexed dual run remains open.
- **Evidence for an expected period.** Extend the roadmap's run history with
  an explicit review schedule. Emit the same envelope for a completed pass,
  violation, and an unavailable run. Mark a scheduled check with no recorded
  run separately within the unavailable category. Export the sequence and
  the declared schedule so an assessor can ask about gaps. The app team still
  vouches for its declared scope, which the analyst can challenge. An app
  exporting its own history cannot establish the integrity of an external
  schedule. [Assessor discussion](https://forum.canton.network/t/9589/14)
- **Reassignment-aware financial boundaries.** Explore this after source
  support lands. Canton offsets are participant-local, and PQS documents that
  `active()` in commit order can be unsuitable for multi-synchronizer
  financial reporting. A future report should withhold results when a
  required transfer is in flight or the reporting boundary is unproven.
  Establish behavior with two synchronizers and independently observed
  assignments before designing cross-participant evidence.
  [PQS time model and activeness](https://docs.canton.network/appdev/reference/pqs-sql-reference)

The first two ideas can build on the existing policy engine, source admission
checks and staged model upgrades. The existing cache and remote-validation
tracks have their own acceptance gates.
