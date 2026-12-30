"""Transport checks over real loopback HTTP."""

import json
import threading
import unittest
from decimal import Decimal
from http.server import BaseHTTPRequestHandler, HTTPServer

from cantongrid import CantonGridClient, CantonGridError


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.respond()

    def do_POST(self):
        self.respond()

    def log_message(self, *args):
        pass

    def respond(self):
        request = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"null")
        self.server.requests.append((self.command, self.path, self.headers["Authorization"], request))
        status, headers, body = self.server.reply
        self.send_response(status)
        for key, value in headers.items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(body)


class CantonGridClientTest(unittest.TestCase):
    def setUp(self):
        server = HTTPServer(("127.0.0.1", 0), Handler)
        server.requests = []
        server.reply = (200, {}, b"{}")
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        self.server = server
        self.base = f"http://127.0.0.1:{server.server_port}/prefix/"
        self.client = CantonGridClient(self.base, "header.payload.signature")

    def test_cursors_tokens_and_exact_values(self):
        self.server.reply = (
            200, {}, b'{"nextCursor":"a+b/&","amount":"0.000000001","counter":9007199254740993}',
        )
        tokens = iter(["header.one.signature", "header.two.signature"])
        client = CantonGridClient(self.base, lambda: next(tokens))
        page = client.contracts(limit=5)
        self.assertEqual(page["amount"], "0.000000001")
        self.assertEqual(page["counter"], 9007199254740993)
        client.contracts(cursor=page["nextCursor"])
        self.assertEqual(self.server.requests, [
            ("GET", "/prefix/v1/contracts?limit=5", "Bearer header.one.signature", None),
            ("GET", "/prefix/v1/contracts?cursor=a%2Bb%2F%26", "Bearer header.two.signature", None),
        ])

    def test_model_and_reconciliation_requests(self):
        self.server.reply = (200, {}, b'{"fingerprint":"v1","comparison":"unavailable"}')
        with self.assertRaisesRegex(CantonGridError, "schema_mismatch"):
            self.client.query_model("foo", "bar/baz", filters={"amount": {"gt": "2.00"}},
                                    expected_fingerprint="v2")
        self.assertEqual(self.server.requests[-1][1], "/prefix/v1/models/foo/bar%2Fbaz/query")
        self.assertEqual(self.server.requests[-1][3], {"filters": {"amount": {"gt": "2.00"}}})
        result = self.client.reconciliation_report("reserves")
        self.assertEqual(result["comparison"], "unavailable")
        self.assertEqual(self.server.requests[-1][3], {})
        with self.assertRaises(ValueError):
            self.client.reconciliation_report("..")

    def test_graphql_and_sanitized_http_errors(self):
        self.server.reply = (200, {}, b'{"data":{"amount":0.123456789123456789}}')
        result = self.client.graphql("{ amount }", schema="models")
        self.assertEqual(result["amount"], Decimal("0.123456789123456789"))
        self.assertEqual(self.server.requests[-1][1], "/prefix/models/graphql")
        self.server.reply = (200, {}, b'{"data":{"amount":0},"errors":[{"message":"private"}]}')
        with self.assertRaisesRegex(CantonGridError, "^CantonGrid graphql$"):
            self.client.graphql("{ amount }")
        self.server.reply = (403, {}, b'{"coverage":"unavailable","message":"private"}')
        with self.assertRaisesRegex(CantonGridError, r"^CantonGrid http \(HTTP 403\)$") as caught:
            self.client.health()
        self.assertEqual(caught.exception.coverage, "unavailable")

    def test_rejects_redirects_bad_tokens_and_invalid_responses(self):
        self.server.reply = (302, {"Location": "/other"}, b"")
        with self.assertRaises(CantonGridError) as redirect:
            self.client.health()
        self.assertEqual(redirect.exception.status, 302)
        with self.assertRaisesRegex(CantonGridError, "authentication"):
            CantonGridClient(self.base, "bad token").health()
        self.assertEqual(len(self.server.requests), 1)
        for raw in (b"[]", b'{"x": NaN}', b'{} {}', b'\xff', b" " * (2 * 1024 * 1024 + 1)):
            with self.subTest(length=len(raw)):
                self.server.reply = (200, {}, raw)
                with self.assertRaisesRegex(CantonGridError, "invalid_response"):
                    self.client.health()

    def test_requires_safe_base_url(self):
        for base in ("http://example.test", "http://localhost", "https://name@example.test",
                     "https://example.test?", "https://example.test#"):
            with self.subTest(base=base), self.assertRaises(ValueError):
                CantonGridClient(base, "header.payload.signature")
