# Java SDK

Use the synchronous Java client in a JVM backend. It requires Java 17 or
newer and returns Jackson `ObjectNode` responses. Start with the
[shared connection setup](client-sdks.md#before-connecting).

## Install

Add this dependency to the `dependencies` section of your Maven POM.

```xml
<dependency>
  <groupId>io.github.kunal171</groupId>
  <artifactId>cantongrid-sdk</artifactId>
  <version>0.1.0</version>
</dependency>
```

For Gradle, use Maven Central and add this to your dependencies.

```kotlin
implementation("io.github.kunal171:cantongrid-sdk:0.1.0")
```

[Maven Central package](https://central.sonatype.com/artifact/io.github.kunal171/cantongrid-sdk/0.1.0) ·
[Source and method reference](https://github.com/kunal171/cantongrid/tree/main/sdk/java)

## Read active contracts

Add this class to a Java application with the dependency above. The token
supplier runs on each request.

```java
import io.github.kunal171.cantongrid.CantonGridClient;
import java.net.URI;

public final class ListContracts {
    public static void main(String[] args) {
        var client = new CantonGridClient(
            URI.create(System.getenv("CANTONGRID_URL")),
            () -> System.getenv("CANTONGRID_CALLER_TOKEN")
        );

        String cursor = null;
        do {
            var page = client.contracts(25, cursor);
            for (var contract : page.path("items")) {
                System.out.println(contract.path("contractId").asText());
            }
            cursor = page.path("nextCursor").textValue();
        } while (cursor != null);
    }
}
```

Use `client.history(limit, cursor)` to read create and archive events.
Use `client.models()` for discovery and `client.queryModel()` to read bound
model rows. When calculating with a projected Numeric field, construct
`BigDecimal` from the value's JSON text.

## Run a configured reconciliation policy

Use the same client with your server's policy name.

```java
var report = client.reconciliationReport(System.getenv("CANTONGRID_POLICY"));
System.out.println(report.path("comparison").asText());
System.out.println(report.path("contracts").asText());
```

Use `client.reconciliationPolicies()` for policy discovery. For GraphQL, call
`client.graphql(schema, query, variables, operationName)` with the
`CONTRACTS`, `MODELS`, or `RECONCILIATION` schema. Pass `null` for variables
or operation name when the query does not use them.

Catch `CantonGridException` and check `code()`, `status()`, and
`coverage()` when handling an API failure. The error message excludes raw
server response details.
