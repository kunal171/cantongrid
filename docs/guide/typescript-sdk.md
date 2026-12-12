# TypeScript SDK

`@cantongrid/sdk` wraps the authorized REST and GraphQL APIs. It works with
Next.js server code, Node.js 22.13+ and runtimes that provide standard Fetch APIs.
The [SDK README](https://github.com/kunal171/cantongrid/tree/main/sdk/typescript)
shows the client methods.

## Install from source

Run this in the CantonGrid checkout.

```bash
cd sdk/typescript
npm ci
npm pack
```

Then run `npm install /path/to/cantongrid-sdk-0.1.0.tgz` in your app. The SDK uses
the endpoints supported by your server version. Core reads and delivery work
with the 0.4.0 API. Configured per-contract reconciliation uses the 0.5.0
prerelease API with report format 2 from alpha.3 onward.

## Next.js

Keep the client in a server-only module. Resolve the bearer for the signed-in
application user. The example's `getCantonGridBearer` is your server-side
authentication adapter. It should return a short-lived CantonGrid caller
token for that user, whose subject maps to your configured party grants.

```ts
// lib/cantongrid.ts
import "server-only";
import { createCantonGridClient } from "@cantongrid/sdk";
import { getCantonGridBearer } from "./auth";

export function cantonGridForRequest() {
  const baseUrl = process.env.CANTONGRID_URL;
  if (!baseUrl) throw new Error("CANTONGRID_URL is missing");
  return createCantonGridClient({ baseUrl, token: getCantonGridBearer });
}
```

```tsx
// app/markets/page.tsx
import { cantonGridForRequest } from "@/lib/cantongrid";
import {
  model_markets_130776906ab0e0e1 as model,
  type Model_130776906ab0e0e1Values as Market,
} from "@/generated/models";

export default async function Markets() {
  const { items } = await cantonGridForRequest().models.query<Market>("demo", "markets", {
    limit: 10,
    sort: { field: "question" },
    expectedFingerprint: model.fingerprint,
    signal: AbortSignal.timeout(8_000),
  });

  return <ul>{items.map(({ contractId, values }) => (
    <li key={contractId}>{values.question} · Tick {values.priceTick}</li>
  ))}</ul>;
}
```

Generate the PoC's model types with
`cantongrid models typescript examples/poc/models.json > models.ts`, then add
`models.ts` to your app's `generated/` folder. Use the namespace where you bound
the model. The generated fingerprint lets the app reject a page from a
different schema revision.

Use Next.js's [server-only marker](https://nextjs.org/docs/app/getting-started/server-and-client-components#preventing-environment-poisoning)
to catch accidental client imports. Requests use
[`cache: "no-store"`](https://nextjs.org/docs/app/api-reference/functions/fetch#optionscache).
Keep caller tokens and the organization signing key on the server. For browser
interactions, expose an authenticated route that returns the data your app needs.

## Node.js and TypeScript workers

```ts
import { createCantonGridClient } from "@cantongrid/sdk";

const baseUrl = process.env.CANTONGRID_URL;
const token = process.env.CANTONGRID_CALLER_TOKEN;
if (!baseUrl || !token) throw new Error("CantonGrid connection settings are missing");

const client = createCantonGridClient({ baseUrl, token });
const page = await client.contracts.list({ limit: 25, signal: AbortSignal.timeout(8_000) });
console.log(page.visibleTotal);
```

Pass an async token provider for long-running workers. Use HTTPS or a numeric
loopback URL for development. Page using `nextCursor` for the same caller and query.
Ordinary query pages can see newer ingestion. Use `delivery.bootstrap` and
`delivery.snapshot` when you need a pinned baseline paired with a feed.

## GraphQL and errors

```ts
const data = await client.graphql<{
  activeContracts: { visibleTotal: string; nextCursor: string | null };
}>({
  query: `
    query ActiveContracts {
      activeContracts(limit: 10) {
        visibleTotal
        nextCursor
      }
    }
  `,
});
```

Use `{ schema: "models" }` for generated model operations and
`{ schema: "reconciliation" }` for reconciliation. Exact amounts, offsets,
counts and cursor strings stay as received. Parse raw contract payloads only
with a decoder suitable for their Daml field types.

Use `CantonGridError.code` and `status` to handle failures. GraphQL errors reject
the operation even on HTTP 200. Delivery coverage errors expose `coverage` as
`gap` or `unavailable`. Commit effects before acknowledging a page, and handle
gaps with an explicit baseline recovery. The SDK leaves retry and recovery
decisions to the application. See [Delivery and bootstrap](delivery.md).
