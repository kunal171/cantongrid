# Java and Python SDKs

Both clients query a running CantonGrid instance with the caller's scoped
bearer. Start with the [Java example](https://github.com/kunal171/cantongrid/tree/main/sdk/java) or
[Python example](https://github.com/kunal171/cantongrid/tree/main/sdk/python). For browsers and Node.js, see the
[TypeScript SDK](typescript-sdk.md).

The first Java and Python versions cover readiness, active contracts, lifecycle
history, model discovery and querying, configured reconciliation, and GraphQL.
Pages expose the server's opaque cursor. Exact financial values and counts
encoded as strings stay strings. These clients do not require a Canton Ledger
client, direct access to PostgreSQL, or an installed Rust toolchain.

## Publish a package

Publish from a reviewed commit on `main`. Each registry version is immutable.

- **PyPI** (`cantongrid`). Register a [pending Trusted Publisher](https://docs.pypi.org/trusted-publishers/creating-a-project-through-oidc/)
  for owner `kunal171`, repository `cantongrid`, workflow
  `publish-python-sdk.yml`, and environment `pypi`. Run the **Publish Python SDK**
  workflow on `main`. It builds both archives and tests the installed wheel.
- **Maven Central** (`io.github.kunal171:cantongrid-sdk`). Verify the
  `io.github.kunal171` namespace in the [Central Portal](https://central.sonatype.com/).
  Configure a Portal token under Maven server ID `central` and a signing key
  whose public key is available to Central. Run
  `mvn -B -f sdk/java/pom.xml -Pcentral clean deploy`, then review and publish
  the validated deployment in the Portal.
