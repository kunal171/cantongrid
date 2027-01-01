# Python SDK

Use the synchronous Python client in a notebook, script, or backend worker.
It requires Python 3.10 or newer and has no runtime dependencies. Start with
the [shared connection setup](client-sdks.md#before-connecting).

## Install

```sh
python -m pip install cantongrid==0.1.0
```

[PyPI package](https://pypi.org/project/cantongrid/0.1.0/) ·
[Source and method reference](https://github.com/kunal171/cantongrid/tree/main/sdk/python)

## Read active contracts

Save this as `list_contracts.py`, then run `python list_contracts.py`.

```python
import os

from cantongrid import CantonGridClient

client = CantonGridClient(
    os.environ["CANTONGRID_URL"],
    lambda: os.environ["CANTONGRID_CALLER_TOKEN"],
    timeout=10,
)

cursor = None
while True:
    page = client.contracts(limit=25, cursor=cursor)
    for contract in page["items"]:
        print(contract["contractId"])
    cursor = page["nextCursor"]
    if cursor is None:
        break
```

Call `client.history()` for retained create and archive events. Call
`client.models()` to discover model names, then pass the namespace and name
to `client.query_model()`. For a projected Numeric field, construct
`Decimal(row["values"]["amount"])` from the original string.

## Run a configured reconciliation policy

Use the same client with your server's policy name. This example reads it from
`CANTONGRID_POLICY`.

```python
report = client.reconciliation_report(os.environ["CANTONGRID_POLICY"])
print(report["comparison"], report["contracts"])
```

The contract count in the report is a string. Use
`client.reconciliation_policies()` to see the configured policy pins. For
GraphQL, pass the query to `client.graphql()`. Set `schema="models"` or
`schema="reconciliation"` for those endpoints.

Catch `CantonGridError` and inspect its `code`, `status`, or `coverage` when
handling an API failure. A GraphQL operation with errors raises even when
the HTTP status is 200.
