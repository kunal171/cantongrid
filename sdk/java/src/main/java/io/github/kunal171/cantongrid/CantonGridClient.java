package io.github.kunal171.cantongrid;

import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.function.Supplier;
import java.util.regex.Pattern;

/** Synchronous, thread-safe query client. Supply a thread-safe token provider when sharing it. */
public final class CantonGridClient {
    private static final Pattern TOKEN = Pattern.compile("[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+){2}");
    private static final ObjectMapper JSON = new ObjectMapper()
        .enable(DeserializationFeature.USE_BIG_DECIMAL_FOR_FLOATS)
        .enable(DeserializationFeature.FAIL_ON_TRAILING_TOKENS);

    /** Named GraphQL endpoints exposed by the service. */
    public enum Schema {
        /** Contract and lifecycle data. */
        CONTRACTS("/graphql"),
        /** Projected model data. */
        MODELS("/models/graphql"),
        /** Configured reconciliation policies. */
        RECONCILIATION("/reconciliation/graphql");

        private final String path;

        Schema(String path) { this.path = path; }
    }

    private final String base;
    private final Supplier<String> credential;
    private final Duration timeout;
    private final HttpClient http;

    /**
     * Creates a client for HTTPS or numeric loopback HTTP with a 30-second timeout.
     * @param baseUrl CantonGrid base URL
     * @param credential caller-scoped token provider, invoked for each request
     */
    public CantonGridClient(URI baseUrl, Supplier<String> credential) {
        this(baseUrl, credential, Duration.ofSeconds(30));
    }

    /**
     * Creates a client with a per-request network timeout.
     * @param baseUrl CantonGrid base URL
     * @param credential caller-scoped token provider
     * @param timeout positive network timeout
     */
    public CantonGridClient(URI baseUrl, Supplier<String> credential, Duration timeout) {
        String host = baseUrl.getHost();
        boolean loopback = "127.0.0.1".equals(host) || "[::1]".equals(host);
        if (host == null || baseUrl.getRawUserInfo() != null || baseUrl.getRawQuery() != null
            || baseUrl.getRawFragment() != null || baseUrl.getPort() == 0 || baseUrl.getPort() > 65535
            || !("https".equalsIgnoreCase(baseUrl.getScheme())
                || ("http".equalsIgnoreCase(baseUrl.getScheme()) && loopback))) {
            throw new IllegalArgumentException("CantonGrid requires HTTPS or a numeric loopback URL");
        }
        if (timeout.isZero() || timeout.isNegative()) {
            throw new IllegalArgumentException("CantonGrid timeout must be positive");
        }
        this.base = baseUrl.toASCIIString().replaceFirst("/+$", "");
        this.credential = java.util.Objects.requireNonNull(credential);
        this.timeout = timeout;
        this.http = HttpClient.newBuilder()
            .connectTimeout(timeout)
            .followRedirects(HttpClient.Redirect.NEVER)
            .build();
    }

    /** @return service readiness */
    public ObjectNode health() { return request("/v1/health", null); }

    /**
     * @param limit page size, or null for the server default
     * @param cursor opaque cursor, or null for the first page
     * @return current authorized active contracts
     */
    public ObjectNode contracts(Integer limit, String cursor) {
        return request("/v1/contracts" + page(limit, cursor), null);
    }

    /**
     * @param limit page size, or null for the server default
     * @param cursor opaque cursor, or null for the first page
     * @return retained authorized create and archive events
     */
    public ObjectNode history(Integer limit, String cursor) {
        return request("/v1/events" + page(limit, cursor), null);
    }

    /** @return discoverable model metadata */
    public ObjectNode models() { return request("/v1/models", null); }

    /**
     * @param namespace server model namespace
     * @param name server model name
     * @param options model query options, or null for defaults
     * @param expectedFingerprint required schema fingerprint, or null
     * @return authorized model page
     */
    public ObjectNode queryModel(String namespace, String name, ObjectNode options, String expectedFingerprint) {
        String path = "/v1/models/" + segment(namespace) + "/" + segment(name) + "/query";
        ObjectNode result = request(path, options == null ? JSON.createObjectNode() : options);
        if (expectedFingerprint != null
            && !expectedFingerprint.equals(result.path("fingerprint").textValue())) {
            throw new CantonGridException("schema_mismatch");
        }
        return result;
    }

    /** @return configured reconciliation policy pins */
    public ObjectNode reconciliationPolicies() { return request("/v1/reconciliation", null); }

    /**
     * @param name configured reconciliation policy name
     * @return reconciliation report with exact wire values
     */
    public ObjectNode reconciliationReport(String name) {
        return request("/v1/reconciliation/" + segment(name) + "/query", JSON.createObjectNode());
    }

    /**
     * @param schema GraphQL endpoint
     * @param query GraphQL document
     * @param variables operation variables, or null
     * @param operationName operation to execute, or null
     * @return data from a successful GraphQL operation
     */
    public ObjectNode graphql(Schema schema, String query, ObjectNode variables, String operationName) {
        ObjectNode body = JSON.createObjectNode().put("query", query);
        if (variables != null) body.set("variables", variables);
        if (operationName != null) body.put("operationName", operationName);
        ObjectNode result = request(schema.path, body);
        var errors = result.get("errors");
        if (errors != null && errors.isArray() && !errors.isEmpty()) {
            throw new CantonGridException("graphql");
        }
        if ((errors != null && !errors.isArray()) || !(result.get("data") instanceof ObjectNode data)) {
            throw new CantonGridException("invalid_response");
        }
        return data;
    }

    private ObjectNode request(String path, ObjectNode body) {
        String token;
        try {
            token = credential.get();
        } catch (RuntimeException ignored) {
            throw new CantonGridException("authentication");
        }
        if (token == null || !TOKEN.matcher(token).matches()) {
            throw new CantonGridException("authentication");
        }
        var builder = HttpRequest.newBuilder(URI.create(base + path))
            .timeout(timeout)
            .header("Authorization", "Bearer " + token)
            .header("Accept", "application/json");
        if (body != null) {
            builder.header("Content-Type", "application/json")
                .POST(HttpRequest.BodyPublishers.ofString(body.toString()));
        }
        var pending = http.sendAsync(builder.build(), info -> {
            if (info.statusCode() >= 300 && info.statusCode() < 400) {
                return HttpResponse.BodySubscribers.replacing(new byte[0]);
            }
            return new BoundedBody(info.statusCode());
        });
        HttpResponse<byte[]> response;
        try {
            // The future includes the entire response body, including for streaming HTTP responses.
            response = pending.get(Math.max(1, timeout.toMillis()), TimeUnit.MILLISECONDS);
        } catch (InterruptedException ignored) {
            pending.cancel(true);
            Thread.currentThread().interrupt();
            throw new CantonGridException("network");
        } catch (TimeoutException ignored) {
            pending.cancel(true);
            throw new CantonGridException("network");
        } catch (ExecutionException failure) {
            for (Throwable cause = failure.getCause(); cause != null; cause = cause.getCause()) {
                if (cause instanceof CantonGridException error) {
                    if (error.status() >= 400) throw new CantonGridException("http", error.status(), null);
                    throw error;
                }
            }
            throw new CantonGridException("network");
        }
        int status = response.statusCode();
        var value = readObject(response.body());
        if (status < 200 || status >= 300) {
            String coverage = value == null ? null : value.path("coverage").textValue();
            if (!"gap".equals(coverage) && !"unavailable".equals(coverage)) coverage = null;
            throw new CantonGridException("http", status, coverage);
        }
        if (value == null) throw new CantonGridException("invalid_response", status, null);
        return value;
    }

    private static ObjectNode readObject(byte[] bytes) {
        try {
            return JSON.readTree(bytes) instanceof ObjectNode object ? object : null;
        } catch (IOException ignored) {
            return null;
        }
    }

    private static String page(Integer limit, String cursor) {
        if (limit == null && cursor == null) return "";
        if (cursor == null) return "?limit=" + limit;
        return "?" + (limit == null ? "" : "limit=" + limit + "&") + "cursor=" + encode(cursor);
    }

    private static String segment(String value) {
        if (value.isEmpty() || value.equals(".") || value.equals("..")) {
            throw new IllegalArgumentException("Invalid CantonGrid path segment");
        }
        return encode(value);
    }

    private static String encode(String value) {
        return URLEncoder.encode(value, StandardCharsets.UTF_8).replace("+", "%20");
    }
}
