package io.github.kunal171.cantongrid;

/** An SDK failure with no token, cursor, or response details in its message. */
public final class CantonGridException extends RuntimeException {
    private final String code;
    private final Integer status;
    private final String coverage;

    CantonGridException(String code) {
        this(code, null, null);
    }

    CantonGridException(String code, Integer status, String coverage) {
        super("CantonGrid " + code + (status == null ? "" : " (HTTP " + status + ")"));
        this.code = code;
        this.status = status;
        this.coverage = coverage;
    }

    /** @return stable machine-readable error code */
    public String code() { return code; }

    /** @return HTTP status when a response supplied one, otherwise null */
    public Integer status() { return status; }

    /** @return gap or unavailable coverage when supplied, otherwise null */
    public String coverage() { return coverage; }
}
