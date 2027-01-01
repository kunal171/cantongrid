# CantonGrid Python SDK

Read authorized Daml contracts, projected model rows, and reconciliation reports
from a running CantonGrid service. Requires Python 3.10 or newer.

```sh
pip install cantongrid
```

```python
import os
from cantongrid import CantonGridClient

client = CantonGridClient(
    os.environ["CANTONGRID_URL"],
    lambda: os.environ["CANTONGRID_TOKEN"],
)

page = client.contracts(limit=25)
for contract in page["items"]:
    print(contract["contractId"])
if page["nextCursor"]:
    next_page = client.contracts(limit=25, cursor=page["nextCursor"])
```

Use `client.reconciliation_report(name)` with a policy configured on the server.
Compare the report's `comparison` against `satisfied`, `violated`, and
`unavailable`. Exact counts and financial amounts supplied as strings stay
strings. When you need arithmetic on a decimal string, use Python's `Decimal`.

Use an HTTPS URL or numeric loopback HTTP for development. Supply the current
caller's scoped bearer or a provider that can refresh it. The client provides
synchronous REST queries and GraphQL for contracts, models, and reconciliation.

[Source and license](https://github.com/kunal171/cantongrid)
