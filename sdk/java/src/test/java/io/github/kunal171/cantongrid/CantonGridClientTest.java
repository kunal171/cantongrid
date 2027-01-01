package io.github.kunal171.cantongrid;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.math.BigDecimal;
import java.net.InetSocketAddress;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.*;

final class CantonGridClientTest {
    private record Request(String method, String path, String bearer, String body) {}
    private record Reply(int status, String body, String redirect) {}

    private HttpServer server;
    private URI base;
    private CantonGridClient client;
    private volatile Request lastRequest;
    private volatile Reply reply = new Reply(200, "{}", null);
    private final AtomicInteger requests = new AtomicInteger();

    @BeforeEach
    void serve() throws IOException {
        server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/", exchange -> {
            try (exchange) {
                requests.incrementAndGet();
                lastRequest = new Request(exchange.getRequestMethod(), exchange.getRequestURI().toString(),
                    exchange.getRequestHeaders().getFirst("Authorization"),
                    new String(exchange.getRequestBody().readAllBytes(), StandardCharsets.UTF_8));
                Reply selected = reply;
                if (selected.redirect() != null) exchange.getResponseHeaders().set("Location", selected.redirect());
                byte[] body = selected.body().getBytes(StandardCharsets.UTF_8);
                exchange.sendResponseHeaders(selected.status(), body.length);
                exchange.getResponseBody().write(body);
            }
        });
        server.start();
        base = URI.create("http://127.0.0.1:" + server.getAddress().getPort() + "/prefix/");
        client = new CantonGridClient(base, () -> "header.payload.signature");
    }

    @AfterEach
    void stop() {
        server.stop(0);
    }

    @Test
    void forwardsOpaqueCursorsAndRefreshesCredentials() {
        reply = new Reply(200, """
            {"nextCursor":"a+b/&","amount":"0.000000001","counter":9007199254740993}
            """, null);
        var sequence = new AtomicInteger();
        var rotating = new CantonGridClient(base, () -> "header." + sequence.incrementAndGet() + ".signature");
        var page = rotating.contracts(5, null);
        assertEquals("0.000000001", page.path("amount").textValue());
        assertEquals(9007199254740993L, page.path("counter").longValue());
        assertEquals(new Request("GET", "/prefix/v1/contracts?limit=5", "Bearer header.1.signature", ""), lastRequest);
        rotating.contracts(null, page.path("nextCursor").textValue());
        assertEquals(new Request("GET", "/prefix/v1/contracts?cursor=a%2Bb%2F%26", "Bearer header.2.signature", ""), lastRequest);
    }

    @Test
    void queriesModelsAndPreservesUnavailableReconciliation() {
        reply = new Reply(200, """
            {"fingerprint":"v1","comparison":"unavailable"}
            """, null);
        var options = new ObjectMapper().createObjectNode();
        options.putObject("filters").putObject("amount").put("gt", "2.00");
        assertEquals("schema_mismatch", assertThrows(CantonGridException.class,
            () -> client.queryModel("foo", "bar/baz", options, "v2")).code());
        assertEquals("/prefix/v1/models/foo/bar%2Fbaz/query", lastRequest.path());
        assertEquals(options.toString(), lastRequest.body());
        assertEquals("unavailable", client.reconciliationReport("reserves").get("comparison").asText());
        assertEquals(new Request("POST", "/prefix/v1/reconciliation/reserves/query",
            "Bearer header.payload.signature", "{}"), lastRequest);
        assertThrows(IllegalArgumentException.class, () -> client.reconciliationReport(".."));
    }

    @Test
    void rejectsGraphqlPartialDataAndKeepsExactDecimals() {
        reply = new Reply(200, "{\"data\":{\"amount\":0.123456789123456789}}", null);
        var result = client.graphql(CantonGridClient.Schema.MODELS, "{ amount }", null, null);
        assertEquals(new BigDecimal("0.123456789123456789"), result.get("amount").decimalValue());
        assertEquals("/prefix/models/graphql", lastRequest.path());
        reply = new Reply(200, """
            {"data":{"amount":0},"errors":[{"message":"private"}]}
            """, null);
        assertEquals("CantonGrid graphql", assertThrows(CantonGridException.class,
            () -> client.graphql(CantonGridClient.Schema.MODELS, "{ amount }", null, null)).getMessage());
    }

    @Test
    void rejectsRedirectsBadCredentialsAndInvalidResponses() {
        reply = new Reply(302, "", "/other");
        assertEquals(302, assertThrows(CantonGridException.class, client::health).status());
        var bad = new CantonGridClient(base, () -> "bad token");
        assertEquals("authentication", assertThrows(CantonGridException.class, bad::health).code());
        assertEquals(1, requests.get());
        for (String body : new String[] {"[]", "{\"x\": NaN}", "{} {}", " ".repeat(2 * 1024 * 1024 + 1)}) {
            reply = new Reply(200, body, null);
            assertEquals("invalid_response", assertThrows(CantonGridException.class, client::health).code());
        }
        reply = new Reply(403, "{\"coverage\":\"gap\",\"message\":\"private\"}", null);
        CantonGridException denied = assertThrows(CantonGridException.class, client::health);
        assertEquals("CantonGrid http (HTTP 403)", denied.getMessage());
        assertEquals("gap", denied.coverage());
    }
}
