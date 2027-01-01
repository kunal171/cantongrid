# CantonGrid Java SDK

Read authorized Daml contracts, projected model rows, and reconciliation reports
from a running CantonGrid service. Requires Java 17 or newer.

```xml
<dependency>
  <groupId>io.github.kunal171</groupId>
  <artifactId>cantongrid-sdk</artifactId>
  <version>0.1.0</version>
</dependency>
```

```java
import io.github.kunal171.cantongrid.CantonGridClient;
import java.net.URI;

var client = new CantonGridClient(
    URI.create(System.getenv("CANTONGRID_URL")),
    () -> System.getenv("CANTONGRID_TOKEN")
);
var page = client.contracts(25, null);
var cursor = page.get("nextCursor");
if (cursor.isTextual()) {
    var nextPage = client.contracts(25, cursor.textValue());
}
```

Call `reconciliationReport(name)` with a policy configured on the server. Handle
all three `comparison` values: `satisfied`, `violated`, and `unavailable`. Responses
are Jackson object nodes. Exact numeric strings stay strings. To calculate with a
decimal string, construct a `BigDecimal` from its text value.

Use HTTPS or numeric loopback HTTP for development. Provide a scoped bearer for
the current caller. The supplier is invoked for every request.

[Source and license](https://github.com/kunal171/cantongrid)
