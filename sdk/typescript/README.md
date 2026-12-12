# CantonGrid TypeScript SDK

Fetch authorized CantonGrid data from a Next.js server, Node.js worker, or other
TypeScript application. The SDK uses native Fetch and ships JavaScript and type
declarations with zero runtime dependencies.

## Install from this checkout

The SDK can be installed from a local npm archive.

```bash
cd sdk/typescript
npm ci
npm pack
```

Run `npm install /path/to/cantongrid-sdk-0.1.0.tgz` in your app. The package uses
ES modules and supports Node.js 22.13+.

## Query contracts

```ts
import { createCantonGridClient } from "@cantongrid/sdk";

const client = createCantonGridClient({
  baseUrl: "http://127.0.0.1:8080",
  token: () => getAuthorizedCallerToken(),
});

const page = await client.contracts.list({ limit: 10, signal: AbortSignal.timeout(8_000) });
```

Supply your organization's CantonGrid caller bearer. In a Next.js application,
call the SDK from a server-only module and resolve the bearer from the current
app session.

| Client | Operations |
| --- | --- |
| `contracts` | Active contracts, lifecycle history, as-of reads, lineage and transaction inspection |
| `models` | Discovery, typed rows, aggregates, relationships, joins and projection diagnostics |
| `delivery` | Register, bootstrap, read the pinned baseline, poll, acknowledge and cancel |
| `reconciliation` | List and run configured per-contract policies on supported prerelease servers |
| `graphql` | Execute queries against the contracts, models or reconciliation schema |
| `health` | Authenticated readiness |

Model Int64 and Numeric fields, counts, offsets and cursors retain their wire
strings. Use the interfaces from `cantongrid models typescript` as the type
parameters to model queries. Model-specific types describe the server schema
selected by the app.

For setup, a Next.js example, and error handling, see the
[TypeScript SDK guide](https://github.com/kunal171/cantongrid/blob/main/docs/guide/typescript-sdk.md).
