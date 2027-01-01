"""Synchronous JSON client with a fresh bearer per request."""

import http.client
import json
import math
import re
from collections.abc import Callable, Mapping
from decimal import Decimal
from typing import Any, Literal
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

_MAX_RESPONSE_BYTES = 2 * 1024 * 1024
_TOKEN = re.compile(r"[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+){2}")
_GRAPHQL = {
    "contracts": "/graphql",
    "models": "/models/graphql",
    "reconciliation": "/reconciliation/graphql",
}


class CantonGridError(Exception):
    """Stable error fields that omit credentials, cursors and server error text."""

    def __init__(
        self, code: str, status: int | None = None, coverage: str | None = None
    ) -> None:
        self.code = code
        self.status = status
        self.coverage = coverage
        suffix = f" (HTTP {status})" if status is not None else ""
        super().__init__(f"CantonGrid {code}{suffix}")


class _RejectRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        # Returning None lets urllib raise HTTPError for the original response.
        return None


def _segment(value: str) -> str:
    if not value or value in (".", ".."):
        raise ValueError("Invalid CantonGrid path segment")
    return quote(value, safe="")


def _page(limit: int | None, cursor: str | None) -> dict[str, Any]:
    return {key: value for key, value in {"limit": limit, "cursor": cursor}.items()
            if value is not None}


def _reject_constant(_value: str) -> None:
    raise ValueError("Invalid JSON number")


class CantonGridClient:
    """Query CantonGrid with a scoped organization token or token provider."""

    def __init__(
        self,
        base_url: str,
        token: str | Callable[[], str],
        *,
        timeout: float = 30,
    ) -> None:
        base = urlsplit(base_url)
        loopback = base.hostname in ("127.0.0.1", "::1")
        if (
            not base.hostname or base.username is not None or base.password is not None
            or "?" in base_url or "#" in base_url
            or any(char.isspace() or ord(char) < 32 for char in base_url)
            or "\\" in base.netloc
            or not (base.scheme == "https" or (base.scheme == "http" and loopback))
        ):
            raise ValueError("CantonGrid requires HTTPS or a numeric loopback URL")
        # Validate a supplied port before doing any network I/O.
        if base.port == 0:
            raise ValueError("Invalid CantonGrid port")
        if not math.isfinite(timeout) or timeout <= 0:
            raise ValueError("CantonGrid timeout must be positive and finite")
        self._base_url = base.geturl().rstrip("/")
        self._token = token
        self._timeout = timeout
        self._opener = build_opener(_RejectRedirect())

    def _request(
        self, path: str, *, body: Mapping[str, Any] | None = None,
        params: Mapping[str, Any] | None = None,
    ) -> dict[str, Any]:
        try:
            token = self._token() if callable(self._token) else self._token
        except Exception:
            raise CantonGridError("authentication") from None
        if not isinstance(token, str) or not _TOKEN.fullmatch(token):
            raise CantonGridError("authentication")

        headers = {"Authorization": f"Bearer {token}", "Accept": "application/json"}
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(dict(body), allow_nan=False).encode("utf-8")
        url = self._base_url + path
        if params:
            url += "?" + urlencode(params)
        request = Request(url, data=data, headers=headers)
        try:
            with self._opener.open(request, timeout=self._timeout) as response:
                value = self._read_json(response)
                if value is None:
                    raise CantonGridError("invalid_response", response.status)
                return value
        except HTTPError as error:
            with error:
                details = self._read_json(error) if error.code >= 400 else None
                coverage = details.get("coverage") if details else None
                raise CantonGridError(
                    "http", error.code, coverage if coverage in ("gap", "unavailable") else None,
                ) from None
        except (URLError, OSError, http.client.HTTPException):
            raise CantonGridError("network") from None

    @staticmethod
    def _read_json(response) -> dict[str, Any] | None:
        # Preserve decimal values and arbitrary-size integers in generic GraphQL data.
        try:
            raw = response.read(_MAX_RESPONSE_BYTES + 1)
            if len(raw) > _MAX_RESPONSE_BYTES:
                return None
            value = json.loads(raw.decode("utf-8"), parse_float=Decimal,
                               parse_constant=_reject_constant)
        except (ValueError, RecursionError, OSError, http.client.HTTPException):
            return None
        return value if isinstance(value, dict) else None

    def health(self) -> dict[str, Any]:
        return self._request("/v1/health")

    def contracts(self, *, limit: int | None = None, cursor: str | None = None) -> dict[str, Any]:
        """List active contracts visible to the caller."""
        return self._request("/v1/contracts", params=_page(limit, cursor))

    def history(self, *, limit: int | None = None, cursor: str | None = None) -> dict[str, Any]:
        """Read retained create and archive events."""
        return self._request("/v1/events", params=_page(limit, cursor))

    def models(self) -> dict[str, Any]:
        return self._request("/v1/models")

    def query_model(
        self, namespace: str, name: str, *, limit: int | None = None,
        cursor: str | None = None, filters: Mapping[str, Any] | None = None,
        sort: dict[str, str] | list[dict[str, str]] | None = None,
        expected_fingerprint: str | None = None,
    ) -> dict[str, Any]:
        """Query model rows and optionally enforce the expected schema revision."""
        body = _page(limit, cursor)
        if filters is not None:
            body["filters"] = dict(filters)
        if sort is not None:
            body["sort"] = sort
        result = self._request(f"/v1/models/{_segment(namespace)}/{_segment(name)}/query", body=body)
        if expected_fingerprint is not None and result.get("fingerprint") != expected_fingerprint:
            raise CantonGridError("schema_mismatch")
        return result

    def reconciliation_policies(self) -> dict[str, Any]:
        return self._request("/v1/reconciliation")

    def reconciliation_report(self, name: str) -> dict[str, Any]:
        """Evaluate a configured policy using the server's authorized read scope."""
        return self._request(f"/v1/reconciliation/{_segment(name)}/query", body={})

    def graphql(
        self,
        query: str,
        *,
        schema: Literal["contracts", "models", "reconciliation"] = "contracts",
        variables: Mapping[str, Any] | None = None,
        operation_name: str | None = None,
    ) -> dict[str, Any]:
        """Return GraphQL data only when the entire operation succeeds."""
        body: dict[str, Any] = {"query": query}
        if variables is not None:
            body["variables"] = dict(variables)
        if operation_name is not None:
            body["operationName"] = operation_name
        result = self._request(_GRAPHQL[schema], body=body)
        errors = result.get("errors", [])
        if isinstance(errors, list) and errors:
            raise CantonGridError("graphql")
        if not isinstance(errors, list) or not isinstance(result.get("data"), dict):
            raise CantonGridError("invalid_response")
        return result["data"]
