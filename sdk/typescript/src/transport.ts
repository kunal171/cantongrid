export type Fetch = (url: URL, init: RequestInit) => Promise<Response>;

export interface CantonGridOptions {
  baseUrl: string | URL;
  /** A caller's organization bearer, resolved for every request. */
  token: string | ((signal?: AbortSignal) => string | Promise<string>);
  fetch?: Fetch;
}

export interface RequestOptions {
  signal?: AbortSignal;
}

export type ErrorCode = "authentication" | "network" | "http" | "invalid_response" | "graphql" | "schema_mismatch";
export type UnavailableCoverage = "gap" | "unavailable";

/** Keep tokens, URLs, cursors and raw server errors out of application logs. */
export class CantonGridError extends Error {
  constructor(
    readonly code: ErrorCode,
    readonly status?: number,
    readonly coverage?: UnavailableCoverage,
  ) {
    super(`CantonGrid ${code}${status === undefined ? "" : ` (HTTP ${status})`}`);
    this.name = "CantonGridError";
  }
}

export interface PageOptions extends RequestOptions {
  limit?: number;
  cursor?: string | null;
}

/** Cursors and exact numeric values are sent unchanged. */
export function pageQuery({ limit, cursor }: PageOptions): URLSearchParams {
  const query = new URLSearchParams();
  if (limit !== undefined) query.set("limit", String(limit));
  if (cursor != null) query.set("cursor", cursor);
  return query;
}

// Encoded dot segments are normalized by URL, so reject them before building a route.
export function segment(value: string): string {
  if (!value || value === "." || value === "..") throw new TypeError("Invalid CantonGrid path segment");
  return encodeURIComponent(value);
}

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const MAX_RESPONSE_BYTES = 2 * 1024 * 1024;

/** Match the server's response limit even when the size is absent or compressed. */
async function readJson(response: Response): Promise<unknown> {
  const reader = response.body?.getReader();
  if (!reader) return undefined;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let bytes = 0;
  let text = "";
  let finished = false;
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) {
        finished = true;
        break;
      }
      bytes += chunk.value.byteLength;
      if (bytes > MAX_RESPONSE_BYTES) throw new CantonGridError("invalid_response", response.status);
      text += decoder.decode(chunk.value, { stream: true });
    }
    return JSON.parse(text + decoder.decode(), (_key, value: unknown) => {
      // Source generation is a JSON integer on the current API. Reject an
      // out-of-range value instead of presenting a rounded identity.
      if (typeof value === "number" &&
          (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value)))) {
        throw new CantonGridError("invalid_response", response.status);
      }
      return value;
    });
  } finally {
    if (!finished) void reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}

interface Request extends RequestOptions {
  query?: URLSearchParams;
  body?: object;
}

export type Transport = <T extends object>(path: string, options?: Request) => Promise<T>;

/** End the request even if the caller's asynchronous token provider ignores its signal. */
async function readToken(credential: CantonGridOptions["token"], signal?: AbortSignal): Promise<string> {
  if (typeof credential === "string") return credential;
  if (!signal) return credential();
  return new Promise((resolve, reject) => {
    const abort = () => reject(signal.reason);
    signal.addEventListener("abort", abort, { once: true });
    Promise.resolve().then(() => {
      signal.throwIfAborted();
      return credential(signal);
    }).then(
      token => {
        signal.removeEventListener("abort", abort);
        resolve(token);
      },
      error => {
        signal.removeEventListener("abort", abort);
        reject(error);
      },
    );
  });
}

/** Request only SDK-defined paths under the configured base URL. */
export function createTransport(options: CantonGridOptions): Transport {
  const base = new URL(options.baseUrl);
  const loopback = base.hostname === "127.0.0.1" || base.hostname === "[::1]";
  if (base.username || base.password || base.search || base.hash ||
      !(base.protocol === "https:" || (base.protocol === "http:" && loopback))) {
    throw new TypeError("CantonGrid requires HTTPS or a numeric loopback development URL");
  }
  const prefix = base.pathname.replace(/\/+$/, "");
  const fetchRequest = options.fetch ?? ((url, init) => globalThis.fetch(url, init));
  const credential = options.token;

  return async <T extends object>(path: string, { signal, query, body }: Request = {}): Promise<T> => {
    signal?.throwIfAborted();
    let token;
    try {
      token = await readToken(credential, signal);
    } catch {
      signal?.throwIfAborted();
      throw new CantonGridError("authentication");
    }
    signal?.throwIfAborted();
    if (typeof token !== "string" || !/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/.test(token)) {
      throw new CantonGridError("authentication");
    }

    const url = new URL(base);
    url.pathname = prefix + path;
    if (query) url.search = query.toString();

    let response;
    try {
      response = await fetchRequest(url, {
        method: body === undefined ? "GET" : "POST",
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/json",
          ...(body === undefined ? {} : { "content-type": "application/json" }),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
        signal,
        cache: "no-store",
        redirect: "error",
        credentials: "omit",
        referrerPolicy: "no-referrer",
      });
    } catch {
      signal?.throwIfAborted();
      throw new CantonGridError("network");
    }

    let value: unknown;
    try {
      value = await readJson(response);
    } catch {
      signal?.throwIfAborted();
      if (response.ok) throw new CantonGridError("invalid_response", response.status);
    }
    signal?.throwIfAborted();
    if (!response.ok) {
      const coverage = isObject(value) ? value.coverage : undefined;
      throw new CantonGridError("http", response.status,
        coverage === "gap" || coverage === "unavailable" ? coverage : undefined);
    }
    if (!isObject(value)) throw new CantonGridError("invalid_response", response.status);
    return value as T;
  };
}
