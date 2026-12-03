//! What one caller sees over REST and GraphQL when permissions change between runs.
//!
//! The service is already running. The caller has access to parties A and B, and the
//! report passes. Each step changes one thing, checks the answer, then puts it back.
//!
//! Steps are printed. Cargo shows them when the test fails, or always with `-- --nocapture`.
use super::*;
use std::path::Path;

/// One line of the test's story, shown on failure or with `--nocapture`.
fn step(text: &str) {
    println!("  - {text}");
}

/// The running service, plus the switches this test may flip.
pub(super) struct Fixture<'a> {
    pub rt: &'a tokio::runtime::Runtime,
    pub base: &'a str,
    pub token: &'a str,
    pub root: &'a Path,
    pub grants: &'a Json,
    pub config: &'a Json,
    /// Off: the fake source refuses the service entirely.
    pub allowed: &'a AtomicBool,
    /// The parties the fake source grants the service.
    pub source_rights: &'a Mutex<Vec<&'static str>>,
    pub barrier: &'a Barrier,
}
impl Fixture<'_> {
    /// Ask for one report over REST, always with the same token.
    fn rest(&self, name: &str) -> (u16, Json) {
        let url = format!("{}/v1/reconciliation/{name}/query", self.base);
        request(self.rt, &url, Some(self.token), Some(json!({})))
    }
    /// Ask for one report over GraphQL, always with the same token.
    fn graphql(&self, name: &str) -> (u16, Json) {
        let query = include_str!("../../../assets/reconciliation/query.graphql");
        request(
            self.rt,
            &format!("{}/reconciliation", self.base),
            Some(self.token),
            Some(json!({"query":query,"variables":{"name":name}})),
        )
    }
    /// Give the caller exactly these parties, as an operator would, under a new grant epoch.
    fn grant(&self, epoch: u32, parties: &[&str]) {
        std::fs::write(
            self.root.join("grants.json"),
            self.granted(epoch, parties).to_string(),
        )
        .unwrap();
    }
    fn granted(&self, epoch: u32, parties: &[&str]) -> Json {
        let mut grants = self.grants.clone();
        grants["epoch"] = epoch.into();
        grants["principals"]["ab"]["parties"] = json!(parties);
        grants
    }
    /// Check that the list, a real report name and a made-up one are all refused with
    /// `status`, over REST and GraphQL, and that every refusal looks exactly the same.
    fn denied(&self, status: u16) -> Vec<Json> {
        let (metadata, metadata_body) = request(
            self.rt,
            &format!("{}/v1/reconciliation", self.base),
            Some(self.token),
            None,
        );
        let mut bodies = vec![metadata_body];
        assert_eq!(metadata, status, "the report list should return {status}");
        for name in ["backing", "private_missing"] {
            for (transport, (actual, body)) in
                [("REST", self.rest(name)), ("GraphQL", self.graphql(name))]
            {
                assert_eq!(
                    actual, status,
                    "{transport} for report '{name}' should return {status}"
                );
                bodies.push(body);
            }
        }
        assert!(
            bodies.iter().all(|body| *body == bodies[0]),
            "a refused caller must get the same answer for every name, so they can't tell \
             which reports exist: {bodies:?}"
        );
        bodies
    }
    /// Get the full report; REST and GraphQL must return the same one.
    fn report(&self) -> Json {
        let (status, report) = self.rest("backing");
        assert_eq!(status, 200, "REST should return the report: {report}");
        let (status, graph) = self.graphql("backing");
        assert_eq!(status, 200, "GraphQL should return the report");
        assert_eq!(
            graph["data"]["reconciliation"], report,
            "REST and GraphQL must return the same report"
        );
        report
    }
}

/// Run every permission change in order. Grants, configuration and data end as they started.
pub(super) fn exercise(f: &Fixture<'_>, violate: impl FnOnce(), archive: impl FnOnce()) {
    println!("\n  Permission changes over REST and GraphQL");
    step("start: full access to A and B, the report passes");
    let before = f.report();
    assert_eq!(
        before["comparison"], "satisfied",
        "at the start, the report should pass"
    );
    for field in ["scopeFingerprint", "inputFingerprint"] {
        let value = before[field].as_str().unwrap_or_default();
        assert!(
            value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "{field} should be a 64-character hex SHA-256, got {value:?}"
        );
    }

    for (i, narrow) in [["A"], ["B"]].iter().enumerate() {
        step(&format!("caller reduced to {narrow:?}: 403"));
        let epoch = 2 + 2 * i as u32;
        f.grant(epoch, narrow);
        f.denied(403);
        step("full access again: same report as before");
        f.grant(epoch + 1, &["A", "B"]);
        assert_eq!(
            f.report(),
            before,
            "after access comes back, the report must not change"
        );
    }

    step("caller reduced after the numbers were worked out: 403, result thrown away");
    let path = f.root.join("grants.json");
    let late = f.granted(6, &["A"]);
    f.barrier
        .final_refresh(move || std::fs::write(path, late.to_string()).unwrap());
    let (status, body) = f.rest("backing");
    f.barrier.fired();
    assert_eq!(
        status, 403,
        "losing access during the run must still refuse it"
    );
    assert!(
        body.get("comparison").is_none(),
        "a refused run must not include any result"
    );

    step("a run started under an older grant can't finish under a newer one: 503");
    f.grant(7, &["A", "B"]);
    let path = f.root.join("grants.json");
    let late = f.granted(8, &["A", "B"]);
    f.barrier
        .final_refresh(move || std::fs::write(path, late.to_string()).unwrap());
    assert_eq!(
        f.rest("backing").0,
        503,
        "a grant change during the run must stop it"
    );
    f.barrier.fired();
    assert_eq!(f.report(), before, "the next run must give the same report");

    step("the service loses its own access to the source: 503");
    f.allowed.store(false, Ordering::Relaxed);
    f.denied(503);
    f.allowed.store(true, Ordering::Relaxed);
    assert_eq!(
        f.report(),
        before,
        "once source access is back, the report must not change"
    );

    for parties in [&["A"][..], &["A", "B", "C"][..]] {
        step(&format!(
            "the service's source access covers {parties:?} instead of A and B: 503"
        ));
        *f.source_rights.lock().unwrap() = parties.to_vec();
        f.denied(503);
    }
    *f.source_rights.lock().unwrap() = vec!["A", "B"];
    assert_eq!(
        f.report(),
        before,
        "once source access is right again, the report must not change"
    );

    step("configured parties changed to A only, so they no longer match source access: 503");
    let mut narrowed = f.config.clone();
    narrowed["authorization"]["parties"] = json!(["A"]);
    f.grant(9, &["A"]);
    std::fs::write(f.root.join("runtime.json"), narrowed.to_string()).unwrap();
    f.denied(503);
    std::fs::write(f.root.join("runtime.json"), f.config.to_string()).unwrap();

    step("caller reduced to A, then B's failing contract arrives: the 403 doesn't change");
    let quiet = f.denied(403);
    violate();
    assert_eq!(
        f.denied(403),
        quiet,
        "a hidden failing contract must not change the refusal"
    );
    step("full access again: the failing contract is reported");
    f.grant(10, &["A", "B"]);
    let after = f.report();
    assert_eq!(
        after["comparison"], "violated",
        "once access is back, the new failing contract must be reported"
    );
    assert_eq!(after["contracts"], "2", "both contracts must be counted");
    assert_eq!(
        after["checks"][0]["violated"], "1",
        "exactly one contract should fail"
    );

    step("source access lost, then the failing contract is archived: the 503 doesn't change");
    f.allowed.store(false, Ordering::Relaxed);
    let hidden = f.denied(503);
    archive();
    assert_eq!(
        f.denied(503),
        hidden,
        "a hidden change must not change the refusal"
    );
    step("source access back: the report passes again");
    f.allowed.store(true, Ordering::Relaxed);
    assert_eq!(
        f.report(),
        before,
        "with the failing contract archived, the report should pass as at the start"
    );
    std::fs::write(f.root.join("grants.json"), f.grants.to_string()).unwrap();
}
