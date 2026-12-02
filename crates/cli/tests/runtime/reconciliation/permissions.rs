//! One caller's permissions change between two runs of a real service, with and without new state.
use super::*;
use std::path::Path;

/// The already running service and the synthetic authority this phase may change.
pub(super) struct Fixture<'a> {
    pub rt: &'a tokio::runtime::Runtime,
    pub base: &'a str,
    pub token: &'a str,
    pub root: &'a Path,
    pub grants: &'a Json,
    pub config: &'a Json,
    pub allowed: &'a AtomicBool,
    pub source_rights: &'a Mutex<Vec<&'static str>>,
    pub barrier: &'a Barrier,
}
impl Fixture<'_> {
    /// Read one alias over REST with the same bearer token throughout.
    fn rest(&self, name: &str) -> (u16, Json) {
        let url = format!("{}/v1/reconciliation/{name}/query", self.base);
        request(self.rt, &url, Some(self.token), Some(json!({})))
    }
    /// Read one alias over GraphQL with the same bearer token throughout.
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
    /// Both transports and discovery deny; return the bodies so separate denials can be compared.
    fn denied(&self, status: u16) -> Vec<Json> {
        let (metadata, metadata_body) = request(
            self.rt,
            &format!("{}/v1/reconciliation", self.base),
            Some(self.token),
            None,
        );
        let mut bodies = vec![metadata_body];
        assert_eq!(metadata, status);
        for name in ["backing", "private_missing"] {
            for (actual, body) in [self.rest(name), self.graphql(name)] {
                assert_eq!(actual, status);
                bodies.push(body);
            }
        }
        // A known alias, an unknown alias and discovery are indistinguishable while denied.
        assert!(bodies.iter().all(|body| *body == bodies[0]), "{bodies:?}");
        bodies
    }
    /// Both transports return the same complete report.
    fn report(&self) -> Json {
        let (status, report) = self.rest("backing");
        assert_eq!(status, 200, "{report}");
        let (status, graph) = self.graphql("backing");
        assert_eq!(status, 200);
        assert_eq!(graph["data"]["reconciliation"], report);
        report
    }
}

/// Leave grants, configuration and the checked outcome as they were found.
pub(super) fn exercise(f: &Fixture<'_>, violate: impl FnOnce(), archive: impl FnOnce()) {
    let before = f.report();
    assert_eq!(before["comparison"], "satisfied");
    // Same caller, same token: narrowed to either party, then restored.
    for (step, narrow) in [["A"], ["B"]].iter().enumerate() {
        let epoch = 2 + 2 * step as u32;
        f.grant(epoch, narrow);
        f.denied(403);
        f.grant(epoch + 1, &["A", "B"]);
        assert_eq!(f.report(), before);
    }
    // Narrowing after the arithmetic finished still discards the completed report.
    let path = f.root.join("grants.json");
    let late = f.granted(6, &["A"]);
    f.barrier
        .final_refresh(move || std::fs::write(path, late.to_string()).unwrap());
    let (status, body) = f.rest("backing");
    f.barrier.fired();
    assert_eq!(status, 403);
    assert!(body.get("comparison").is_none());
    // Full access under a newer grant epoch cannot finish a run admitted under an older one.
    f.grant(7, &["A", "B"]);
    let path = f.root.join("grants.json");
    let late = f.granted(8, &["A", "B"]);
    f.barrier
        .final_refresh(move || std::fs::write(path, late.to_string()).unwrap());
    assert_eq!(f.rest("backing").0, 503);
    f.barrier.fired();
    assert_eq!(f.report(), before);
    // The service's own source rights disappear between runs, then return.
    f.allowed.store(false, Ordering::Relaxed);
    f.denied(503);
    f.allowed.store(true, Ordering::Relaxed);
    assert_eq!(f.report(), before);
    // The service keeps source rights, but for a different party set: fewer, then more.
    for parties in [&["A"][..], &["A", "B", "C"][..]] {
        *f.source_rights.lock().unwrap() = parties.to_vec();
        f.denied(503);
    }
    *f.source_rights.lock().unwrap() = vec!["A", "B"];
    assert_eq!(f.report(), before);
    // A configured party set that no longer matches the source rights is refused before any lookup.
    let mut narrowed = f.config.clone();
    narrowed["authorization"]["parties"] = json!(["A"]);
    f.grant(9, &["A"]);
    std::fs::write(f.root.join("runtime.json"), narrowed.to_string()).unwrap();
    f.denied(503);
    std::fs::write(f.root.join("runtime.json"), f.config.to_string()).unwrap();
    // A violation lands while the caller is narrowed. The denial does not change because of it.
    let quiet = f.denied(403);
    violate();
    assert_eq!(f.denied(403), quiet);
    f.grant(10, &["A", "B"]);
    let after = f.report();
    assert_eq!(after["comparison"], "violated");
    assert_eq!(after["contracts"], "2");
    assert_eq!(after["checks"][0]["violated"], "1");
    // The same applies when it is the source rights that are missing.
    f.allowed.store(false, Ordering::Relaxed);
    let hidden = f.denied(503);
    archive();
    assert_eq!(f.denied(503), hidden);
    f.allowed.store(true, Ordering::Relaxed);
    assert_eq!(f.report(), before);
    std::fs::write(f.root.join("grants.json"), f.grants.to_string()).unwrap();
}
