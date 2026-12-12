import assert from "node:assert/strict";
import { createServer } from "node:http";
import { test } from "node:test";
import { CantonGridError, createCantonGridClient } from "@cantongrid/sdk";

const exact = "9007199254740993.1234567890";
const fixtureBearer = "synthetic.fixture.token";

function capture(payload = { ok: true }) {
  const calls = [];
  let credentials = 0;
  const client = createCantonGridClient({
    baseUrl: "https://grid.example/private/canton/",
    token: () => `fixture.caller${++credentials}.token`,
    fetch: async (url, init) => {
      assert.equal(url.origin, "https://grid.example");
      assert.ok(url.pathname.startsWith("/private/canton/"));
      assert.equal(init.redirect, "error");
      assert.equal(init.credentials, "omit");
      assert.equal(init.cache, "no-store");
      assert.equal(init.headers.authorization, `Bearer fixture.caller${credentials}.token`);
      calls.push([init.method, url.pathname.slice("/private/canton".length),
        Object.fromEntries(url.searchParams), init.body === undefined ? undefined : JSON.parse(init.body)]);
      return Response.json(payload);
    },
  });
  return { client, calls, credentials: () => credentials };
}

test("routes every published REST operation using its wire fields", async () => {
  const { client, calls, credentials } = capture();
  await client.health();
  await client.contracts.list({ limit: 10, cursor: "opaque +/=" });
  await client.contracts.history();
  await client.contracts.asOf("9223372036854775807");
  await client.contracts.lineage("root #1", "parents");
  await client.contracts.inspectTransaction("source:tx");
  await client.models.list();
  await client.models.describe("demo", "markets");
  await client.models.query("demo", "markets", {
    limit: 2, filters: { amount: { gte: exact } }, sort: [{ field: "amount", direction: "desc" }],
  });
  await client.models.aggregate("demo", "markets");
  await client.models.relationships("demo", "markets", "lots", "root", { cursor: "next" });
  await client.models.join("demo", "markets", "lots", "root");
  await client.models.inspect("demo", "markets", "root");
  await client.reconciliation.list();
  await client.reconciliation.query("supply");
  await client.delivery.subscribe("feed", "now");
  await client.delivery.bootstrap("baseline");
  await client.delivery.snapshot("sub-1");
  await client.delivery.events("sub-1", { waitSeconds: 10 });
  await client.delivery.acknowledge("sub-1", "receipt");
  await client.delivery.cancel("sub-1");

  assert.deepEqual(calls, [
    ["GET", "/v1/health", {}, undefined],
    ["GET", "/v1/contracts", { limit: "10", cursor: "opaque +/=" }, undefined],
    ["GET", "/v1/events", {}, undefined],
    ["GET", "/v1/contracts/as-of", { asOfOffset: "9223372036854775807" }, undefined],
    ["GET", "/v1/contracts/root%20%231/lineage", { direction: "parents" }, undefined],
    ["GET", "/v1/inspect/transactions/source%3Atx", {}, undefined],
    ["GET", "/v1/models", {}, undefined],
    ["GET", "/v1/models/demo/markets", {}, undefined],
    ["POST", "/v1/models/demo/markets/query", {}, {
      limit: 2, filters: { amount: { gte: exact } }, sort: [{ field: "amount", direction: "desc" }],
    }],
    ["POST", "/v1/models/demo/markets/aggregate", {}, {}],
    ["POST", "/v1/models/demo/markets/relationships/lots/query", {}, { contract_id: "root", cursor: "next" }],
    ["POST", "/v1/models/demo/markets/joins/lots/query", {}, { contract_id: "root" }],
    ["POST", "/v1/models/demo/markets/inspect", {}, { contract_id: "root" }],
    ["GET", "/v1/reconciliation", {}, undefined],
    ["POST", "/v1/reconciliation/supply/query", {}, {}],
    ["POST", "/v1/subscriptions", {}, { name: "feed", start: "now" }],
    ["POST", "/v1/subscriptions/bootstrap", {}, { name: "baseline" }],
    ["GET", "/v1/subscriptions/sub-1/snapshot", {}, undefined],
    ["GET", "/v1/subscriptions/sub-1/events", { waitSeconds: "10" }, undefined],
    ["POST", "/v1/subscriptions/sub-1/acknowledge", {}, { cursor: "receipt" }],
    ["POST", "/v1/subscriptions/sub-1/cancel", {}, {}],
  ]);
  assert.equal(credentials(), calls.length);
});

test("GraphQL routes all schemas and rejects partial data without exposing server errors", async () => {
  const response = { data: { result: { amount: exact } } };
  const { client, calls } = capture(response);
  const query = "query Report($id: String!) { result(id: $id) { amount } }";
  const input = { query, operationName: "Report", variables: { id: "order-id" } };
  assert.deepEqual(await client.graphql(input), response.data);
  assert.deepEqual(await client.graphql(input, { schema: "models" }), response.data);
  assert.deepEqual(await client.graphql(input, { schema: "reconciliation" }), response.data);
  assert.deepEqual(calls.map(([, path, , body]) => [path, body]),
    ["/graphql", "/models/graphql", "/reconciliation/graphql"].map(path => [path, input]));
  const failure = capture({ ...response, errors: [{ message: "private fixture value" }] }).client;
  await assert.rejects(failure.graphql(input), error =>
    error instanceof CantonGridError && error.code === "graphql" && !error.message.includes("private"));
  await assert.rejects(client.graphql(input, { schema: "__proto__" }), TypeError);
});

test("preserves exact typed fields and untouched raw contract text", async () => {
  const page = {
    items: [{ contractId: "id", values: { amount: exact } }],
    visibleTotal: "1",
    nextCursor: "opaque",
    fingerprint: "model-pin",
  };
  const { client, calls } = capture(page);
  const same = await client.models.query("demo", "markets", { expectedFingerprint: "model-pin" });
  assert.deepEqual(same, page);
  assert.deepEqual(calls[0][3], {});
  await assert.rejects(client.models.query("demo", "markets", { expectedFingerprint: "old-pin" }),
    { code: "schema_mismatch" });
  const raw = { type: "raw_json", value: '{"numericLiteral":9223372036854775807}' };
  assert.deepEqual((await capture({ items: [{ payload: raw }] }).client.contracts.list()).items[0].payload, raw);
  for (const generation of ["9223372036854775807", "1e999"]) {
    const unsafe = createCantonGridClient({
      baseUrl: "https://grid.example", token: fixtureBearer,
      fetch: async () => new Response(`{"generation":${generation}}`),
    });
    await assert.rejects(unsafe.contracts.list(), { code: "invalid_response" });
  }
});

test("invalid credentials, aborted requests and invalid paths stay local", async () => {
  let attempted = 0;
  const client = createCantonGridClient({
    baseUrl: "https://grid.example", token: () => { throw Error("private token"); },
    fetch: async () => { attempted++; return Response.json({}); },
  });
  await assert.rejects(client.health(), error =>
    error.code === "authentication" && !error.message.includes("private"));
  assert.throws(() => client.models.describe("demo", ".."), TypeError);
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(client.health({ signal: controller.signal }), { name: "AbortError" });
  assert.equal(attempted, 0);
  for (const baseUrl of ["http://grid.example", "https://a:b@grid.example", "https://grid.example/?token=x"]) {
    assert.throws(() => createCantonGridClient({ baseUrl, token: fixtureBearer }), TypeError);
  }
});

test("aborting during token refresh stops the request even if the provider hangs", async () => {
  const controller = new AbortController();
  let started;
  let resolveToken;
  const requested = new Promise(resolve => { started = resolve; });
  let sends = 0;
  const client = createCantonGridClient({
    baseUrl: "https://grid.example",
    token: signal => {
      assert.equal(signal, controller.signal);
      started();
      return new Promise(resolve => { resolveToken = resolve; });
    },
    fetch: async () => { sends++; return Response.json({}); },
  });
  const health = client.health({ signal: controller.signal });
  await requested;
  controller.abort();
  await assert.rejects(health, { name: "AbortError" });
  resolveToken(fixtureBearer);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(sends, 0);
});

test("coverage loss is explicit and malformed or oversized responses fail closed", async () => {
  const client = (fetch) => createCantonGridClient({ baseUrl: "https://grid.example", token: fixtureBearer, fetch });
  const gap = client(async () => Response.json({ coverage: "gap", message: "private value" }, { status: 409 }));
  await assert.rejects(gap.delivery.events("sub-1"), {
    code: "http", status: 409, coverage: "gap", message: "CantonGrid http (HTTP 409)",
  });
  await assert.rejects(client(async () => new Response("Unavailable", { status: 503 })).health(),
    { code: "http", status: 503 });
  await assert.rejects(client(async () => new Response("[]")).health(), { code: "invalid_response" });
  let cancelled = false;
  const oversized = client(async () => new Response(new ReadableStream({
    pull(controller) { controller.enqueue(new Uint8Array(1024 * 1024)); },
    cancel() { cancelled = true; },
  })));
  await assert.rejects(oversized.contracts.list(), { code: "invalid_response" });
  assert.equal(cancelled, true);
});

test("native fetch sends the bearer once and refuses a server redirect", async () => {
  const paths = [];
  const server = createServer((request, response) => {
    paths.push([request.url, request.headers.authorization]);
    response.writeHead(302, { location: "/other" });
    response.end();
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    const client = createCantonGridClient({ baseUrl: `http://127.0.0.1:${server.address().port}`, token: fixtureBearer });
    await assert.rejects(client.health(), { code: "network" });
    assert.deepEqual(paths, [["/v1/health", `Bearer ${fixtureBearer}`]]);
  } finally {
    server.closeAllConnections();
    await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  }
});
