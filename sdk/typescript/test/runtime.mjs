// Executed with an installed npm archive by the Rust fixture. The network and tokens are synthetic.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { CantonGridError, createCantonGridClient } from "@cantongrid/sdk";

const {
  SDK_FIXTURE_URL: baseUrl,
  SDK_FIXTURE_DIR: directory,
  SDK_FIXTURE_NAMESPACE: namespace,
  SDK_FIXTURE_ROOT_MODEL: root,
  SDK_FIXTURE_RECORDS_MODEL: records,
  SDK_FIXTURE_TOKEN_A: tokenA,
  SDK_FIXTURE_TOKEN_B: tokenB,
  SDK_FIXTURE_TOKEN_AB: tokenAB,
} = process.env;
assert.equal(new URL(baseUrl).hostname, "127.0.0.1");
const a = createCantonGridClient({ baseUrl, token: () => tokenA });
const b = createCantonGridClient({ baseUrl, token: tokenB });
const ab = createCantonGridClient({ baseUrl, token: tokenAB });
const checkpoint = join(directory, "sdk-subscription.json");
const amount = "12345678901234567890.0000000001";

function failure(status, coverage) {
  return error => error instanceof CantonGridError &&
    error.code === "http" && error.status === status && error.coverage === coverage;
}

switch (process.argv[2]) {
  case "baseline": {
    assert.deepEqual(await a.health(), { status: "ready", formatVersion: 1 });
    const first = await a.contracts.list({ limit: 1 });
    assert.equal(first.visibleTotal, "2");
    assert.equal(first.items[0].contractId, "a");
    assert.ok(first.nextCursor);
    const rest = await a.contracts.list({ limit: 1, cursor: first.nextCursor });
    assert.deepEqual(rest.items.map(row => row.contractId), ["a-next"]);
    await assert.rejects(b.contracts.list({ cursor: first.nextCursor }), failure(400));
    assert.deepEqual((await b.contracts.list()).items.map(row => row.contractId), ["b"]);
    assert.equal(JSON.parse(first.items[0].payload.value).amount, amount);
    const history = await a.contracts.history();
    assert.equal(history.items.length, 2);
    assert.ok(history.items.every(event => event.kind === "create"));
    assert.equal((await a.contracts.asOf("10")).visibleTotal, "2");
    await assert.rejects(a.contracts.asOf("999"), failure(409, "unavailable"));

    const generic = await a.graphql({
      query: `query Contracts($limit: Int) {
        activeContracts(limit: $limit) { visibleTotal nextCursor items }
      }`,
      variables: { limit: 1 },
      operationName: "Contracts",
    });
    assert.deepEqual(generic.activeContracts.items, first.items);

    const listing = await a.models.list();
    const metadata = await a.models.describe(namespace, records);
    assert.ok(listing.models.some(model => model.fingerprint === metadata.fingerprint));
    const modelPage = await a.models.query(namespace, records, {
      filters: { amount: { gte: amount } },
      sort: { field: "amount", direction: "desc" },
      expectedFingerprint: metadata.fingerprint,
    });
    assert.deepEqual(modelPage.items.map(row => row.values.amount), [amount, amount]);
    const projected = await a.graphql({
      query: `query Model($namespace: String!) {
        result: ${metadata.queryField}(namespace: $namespace) {
          fingerprint visibleTotal items { contractId values { amount label } }
        }
      }`,
      variables: { namespace },
    }, { schema: "models" });
    assert.deepEqual(projected.result.items, modelPage.items);
    const aggregate = await ab.models.aggregate(namespace, records);
    assert.equal(aggregate.items[0].values.contracts, "3");
    assert.equal(aggregate.items[0].values.total, "37037036703703703670.0000000003");
    await assert.rejects(a.models.aggregate(namespace, records), failure(403));
    const relationships = await a.models.relationships(namespace, root, "sameLabel", "a");
    assert.deepEqual(relationships.items.map(row => row.targetContractId), ["a-next"]);
    const joined = await a.models.join(namespace, root, "sameLabel", "a");
    assert.deepEqual(joined.items.map(row => row.targetValues.amount), [amount]);
    assert.equal((await a.models.inspect(namespace, records, "a")).items[0].projection, "consistent");

    assert.equal((await ab.reconciliation.list()).policies[0].name, "positive");
    const report = await ab.reconciliation.query("positive");
    assert.equal(report.comparison, "satisfied");
    assert.equal(report.contracts, "3");
    const gqlReport = await ab.graphql({
      query: `{ reconciliation(name: "positive") { formatVersion contracts comparison inputFingerprint } }`,
    }, { schema: "reconciliation" });
    assert.equal(gqlReport.reconciliation.inputFingerprint, report.inputFingerprint);
    await assert.rejects(a.reconciliation.query("positive"), failure(403));

    const subscription = await a.delivery.subscribe("sdk-retained", "retained");
    assert.equal(subscription.formatVersion, 1);
    const delivery = await a.delivery.events(subscription.id, { cursor: subscription.cursor });
    assert.equal(delivery.events.length, 2);
    assert.equal(delivery.coverage, "retained_authorized_outbox");
    await a.delivery.acknowledge(subscription.id, delivery.nextCursor);
    assert.deepEqual((await a.delivery.events(subscription.id)).events, []);
    await a.delivery.cancel(subscription.id);
    await assert.rejects(a.delivery.events(subscription.id), failure(404));

    const baseline = await a.delivery.bootstrap("sdk-bootstrap");
    assert.equal(baseline.atomicHandoff, true);
    const snapshot = await a.delivery.snapshot(baseline.id, { limit: 1 });
    assert.equal(snapshot.visibleTotal, "2");
    assert.equal(snapshot.items[0].contractId, "a");
    assert.ok(snapshot.nextCursor);
    await assert.rejects(b.delivery.snapshot(baseline.id), failure(404));
    await writeFile(checkpoint, JSON.stringify({ id: baseline.id, cursor: snapshot.nextCursor }), { mode: 0o600 });
    break;
  }
  case "resume": {
    const { id, cursor } = JSON.parse(await readFile(checkpoint, "utf8"));
    const snapshot = await a.delivery.snapshot(id, { limit: 1, cursor });
    assert.deepEqual(snapshot.items.map(row => row.contractId), ["a-next"]);
    assert.equal(snapshot.nextCursor, null);
    const events = await a.delivery.events(id);
    assert.deepEqual(events.events.map(event => event.eventId), ["create-later"]);
    assert.ok(events.nextCursor);
    await a.delivery.acknowledge(id, events.nextCursor);
    assert.deepEqual((await a.delivery.events(id)).events, []);
    break;
  }
  case "gap": {
    const { id } = JSON.parse(await readFile(checkpoint, "utf8"));
    await assert.rejects(a.delivery.events(id), failure(409, "gap"));
    break;
  }
  case "revoked":
    await assert.rejects(a.contracts.list(), failure(401));
    assert.deepEqual((await b.contracts.list()).items.map(row => row.contractId), ["b"]);
    break;
  default:
    throw new Error("Unexpected SDK integration phase");
}
