//! Boundary cases for organization tokens and local grant documents through the live HTTP router.
use super::fixture::Fixture;
use super::*;

#[test]
#[ignore = "requires owned PostgreSQL and mock source; no Canton writes"]
fn signed_tokens_require_current_lifetime_issuer_audience_and_an_enabled_subject() {
    let mut f = Fixture::new();
    f.commit(1, vec![f.create("private-a", "A", 1, true)]);
    let url = format!("{}/v1/contracts", f.base);
    assert_eq!(f.get("/v1/contracts", "a").0, 200);
    let now = clock();
    let claims = json!({"sub":"a","iss":"owned-tests","aud":"owned-api","iat":now,"exp":now+600});
    for (name, value) in [
        ("sub", json!("unknown")),
        ("iss", json!("another-organization")),
        ("aud", json!("another-api")),
        ("iat", json!(now + 600)),
        ("iat", json!(now - 3_600)),
        ("exp", json!(now - 1)),
        ("nbf", json!(now + 600)),
    ] {
        let mut denied = claims.clone();
        denied[name] = value;
        let token = f.sign_claims(&denied);
        let (status, body) = request(&f.rt, &url, Some(&token), None);
        assert_eq!(status, 401, "{name}");
        assert_eq!(body, json!({"error":"request unavailable"}), "{name}");
    }
}

#[test]
#[ignore = "requires owned PostgreSQL and mock source; no Canton writes"]
fn malformed_or_narrow_local_grant_updates_cannot_reuse_previously_permitted_reads() {
    let mut f = Fixture::new();
    f.commit(1, vec![f.create("private-a", "A", 1, true)]);
    let path = f.running.directory.join("grants.json");
    let original = std::fs::read_to_string(&path).unwrap();
    assert_eq!(f.get("/v1/contracts", "a").0, 200);
    for (enabled, parties) in [
        (false, json!(["A"])),
        (true, json!([])),
        (true, json!(["A", "A"])),
        (true, json!(["A", "C"])),
    ] {
        let grant =
            json!({"version":1,"epoch":2,"principals":{"a":{"enabled":enabled,"parties":parties}}});
        std::fs::write(&path, grant.to_string()).unwrap();
        assert_eq!(
            f.get("/v1/contracts", "a"),
            (401, json!({"error":"request unavailable"})),
            "malformed or disabled grant"
        );
    }
    std::fs::write(&path, &original).unwrap();
    assert_eq!(f.get("/v1/contracts", "a").0, 200);
}
