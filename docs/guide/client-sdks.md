# Client SDKs

The SDKs query a running CantonGrid server over REST and GraphQL. Use one in
an application backend, worker, or notebook to read authorized Daml contracts,
projected model rows, and configured reconciliation reports.

| SDK | Good fit | Package |
| --- | --- | --- |
| [TypeScript](typescript-sdk.md) | Next.js servers and Node.js workers. Includes typed model queries and durable delivery. | [`@cantongrid/sdk` on npm](https://www.npmjs.com/package/@cantongrid/sdk) |
| [Python](python-sdk.md) | Scripts, notebooks, scheduled reports, and Python services. Uses the standard library. | [`cantongrid` on PyPI](https://pypi.org/project/cantongrid/) |
| [Java](java-sdk.md) | Java 17+ backends and other JVM applications. Responses use Jackson JSON nodes. | [`io.github.kunal171:cantongrid-sdk` on Maven Central](https://central.sonatype.com/artifact/io.github.kunal171/cantongrid-sdk) |

## Before connecting

1. Start the [CantonGrid API](api.md). Use HTTPS for deployments or numeric
   loopback HTTP for local development, such as `http://127.0.0.1:8080`.
2. Set `CANTONGRID_URL` to that URL and supply a scoped
   `CANTONGRID_CALLER_TOKEN` for the examples. The token comes from your
   application's backend. Its subject maps to configured CantonGrid party
   grants. For web apps, resolve the signed-in caller's token on the server.
3. Start with active contracts. For model queries, bind a model on the
   server and look up its namespace and name in model discovery. See
   [Models and aggregates](models.md).

All three SDKs work with the stable 0.4 API for contract and model queries.
Configured reconciliation requires a server on the 0.5 prerelease line with
report format 2 (alpha.3 or later) and an operator-configured policy. Indexed
reconciliation in this profile evaluates version 1 policies. See the
[reconciliation guide](reconciliation.md#api).

## Read results safely

- Keep a page cursor with the caller and the same query options. Use the next
  cursor until it is null. Active-state pages can observe newer ingestion.
- Amounts and counts encoded as strings stay exact. Use a decimal type or
  integer arithmetic with an explicit scale when calculating with them.
- Handle `satisfied`, `violated`, and `unavailable` separately. An HTTP
  error or denied request provides no reconciliation finding.

## Maintainer publishing

Publish from a reviewed commit on `main` with a new package version.

- **npm**. Use `sdk/typescript`. Run `npm ci`, `npm test`, and
  `npm pack --dry-run` before publishing with the project's npm access.
- **PyPI**. Keep the Trusted Publisher mapped to `kunal171/cantongrid`,
  `publish-python-sdk.yml`, and environment `pypi`. Dispatch **Publish Python
  SDK** on `main`. It builds both archives and tests the installed wheel.
  [PyPI Trusted Publishing](https://docs.pypi.org/trusted-publishers/using-a-publisher/)
- **Maven Central**. Use the verified namespace `io.github.kunal171`, Maven
  server ID `central`, and the release signing key. Run
  `mvn -B -f sdk/java/pom.xml -Pcentral clean deploy`, then review and publish
  the validated deployment. [Sonatype publishing guide](https://central.sonatype.org/publish/publish-portal-maven/)
