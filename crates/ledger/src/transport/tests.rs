use super::*;
/// A remote URL never becomes a local fallback; credentials, queries and base paths are rejected.
#[test]
fn endpoint_policies_reject_plaintext_remote_and_credential_bearing_urls() {
    for value in [
        "http://node.example/",
        "https://user:secret@node.example/",
        "https://node.example/?token=x",
        "https://node.example/#fragment",
        "https://node.example/api/",
    ] {
        assert!(TransportPolicy::RemoteHttps.endpoint(value, "/").is_err());
    }
    assert!(
        TransportPolicy::RemoteHttps
            .endpoint("https://node.example/", "/")
            .is_ok()
    );
    assert!(
        TransportPolicy::RemoteHttps
            .endpoint("https://health.example/readyz", "/readyz")
            .is_ok()
    );
    assert!(
        TransportPolicy::LocalnetHttp
            .endpoint("https://node.example/", "/")
            .is_err()
    );
    assert!(
        TransportPolicy::LocalnetHttp
            .endpoint("http://localhost:5001/", "/")
            .is_err()
    );
    assert!(
        TransportPolicy::LocalnetHttp
            .endpoint("http://127.0.0.1:5001/", "/")
            .is_ok()
    );
}

#[test]
fn local_health_urls_require_an_explicit_port_and_the_configured_path() {
    for endpoint in [
        "http://127.0.0.1/readyz",
        "http://[::1]:5001/readyz",
        "http://127.0.0.1:5001/readyz/",
        "http://127.0.0.1:5001/%72eadyz",
        "http://127.0.0.1:5001/readyz?format=json",
        "http://127.0.0.1:5001/readyz#fragment",
    ] {
        assert!(
            TransportPolicy::LocalnetHttp
                .endpoint(endpoint, "/readyz")
                .is_err(),
            "{endpoint}"
        );
    }
    let ready = TransportPolicy::LocalnetHttp
        .endpoint("http://127.0.0.1:5001/readyz", "/readyz")
        .unwrap();
    assert_eq!(ready.path(), "/readyz");
    assert_eq!(ready.port(), Some(5001));
}
