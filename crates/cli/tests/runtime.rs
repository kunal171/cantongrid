//! Owned-Postgres end-to-end privacy controls with a synthetic read-only source authority.
//! No Canton party, ledger transaction or upstream database mutation occurs in this test.
#[path = "runtime/access.rs"]
mod access;
#[path = "runtime/aggregates.rs"]
mod aggregates;
#[path = "runtime/authentication.rs"]
mod authentication;
#[path = "runtime/bootstrap.rs"]
mod bootstrap;
#[path = "runtime/delivery.rs"]
mod delivery;
#[path = "runtime/fixture.rs"]
mod fixture;
#[path = "runtime/health.rs"]
mod health;
#[path = "runtime/inspector.rs"]
mod inspector;
#[path = "runtime/joins.rs"]
mod joins;
#[path = "runtime/lineage.rs"]
mod lineage;
#[path = "runtime/model_binding.rs"]
mod model_binding;
#[path = "runtime/model_cleanup.rs"]
mod model_cleanup;
#[path = "runtime/projection_inspector.rs"]
mod projection_inspector;
#[path = "runtime/reconciliation.rs"]
mod reconciliation;
#[path = "runtime/reconciliation_timeline.rs"]
mod reconciliation_timeline;
#[path = "runtime/relationships.rs"]
mod relationships;
#[path = "runtime/temporal.rs"]
mod temporal;
#[path = "runtime/typescript_sdk.rs"]
mod typescript_sdk;
use cantongrid_core::{
    authorization::{MAX_SOURCE_LEASE, SourceLease},
    config::{Plan, SourceContext, TemplateId},
    lifecycle::{Action, Batch, Event},
    value::Value,
    visibility::PartyId,
};
use cantongrid_storage::{Store, initialize_env};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Running {
    child: Option<Child>,
    directory: PathBuf,
    stop: Arc<AtomicBool>,
    source: Option<thread::JoinHandle<()>>,
}
/// Let ordinary API fixture shutdown flush its coverage counters and close the listener.
fn stop_api(child: &mut Child) {
    #[cfg(unix)]
    if Command::new("kill")
        .args(["-s", "INT", &child.id().to_string()])
        .status()
        .is_ok_and(|status| status.success())
    {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            stop_api(child);
        }
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.source.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
fn party(s: &str) -> PartyId {
    PartyId::new(s).unwrap()
}
fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn sign_claims(claims: &Json, key: &str) -> String {
    encode(
        &Header::new(Algorithm::HS256),
        claims,
        &EncodingKey::from_secret(key.as_bytes()).unwrap(),
    )
    .unwrap()
}
fn jwt(subject: &str, key: &str, expires: u64) -> String {
    sign_claims(
        &json!({"sub":subject,"iss":"owned-tests","aud":"owned-api","exp":expires,"iat":clock().saturating_sub(10)}),
        key,
    )
}

/// A finite-memory fake source supports only authenticated GET user/rights and readiness.
/// Atomic switches simulate loss of permission/readiness without changing any Canton grants.
fn source(
    stop: Arc<AtomicBool>,
    allowed: Arc<AtomicBool>,
    healthy: Arc<AtomicBool>,
) -> (String, thread::JoinHandle<()>) {
    source_with_hook(stop, allowed, healthy, source_parties(&["A", "B"]), |_| {})
}

/// The parties the fake source grants `CanReadAs`; tests may replace them between requests.
fn source_parties(parties: &[&'static str]) -> Arc<Mutex<Vec<&'static str>>> {
    Arc::new(Mutex::new(parties.to_vec()))
}

/// A local test barrier changes mock policy during a current grant request; production has no hook.
fn source_with_hook(
    stop: Arc<AtomicBool>,
    allowed: Arc<AtomicBool>,
    healthy: Arc<AtomicBool>,
    parties: Arc<Mutex<Vec<&'static str>>>,
    on_request: impl Fn(&str) + Send + 'static,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut bytes = Vec::new();
            loop {
                let mut chunk = [0; 1024];
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..n]);
                if bytes.windows(4).any(|s| s == b"\r\n\r\n") || bytes.len() > 16384 {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&bytes);
            let head = request.lines().next().unwrap_or("");
            on_request(head);
            let (status, body) = if head.starts_with("GET /readyz ") {
                (
                    200,
                    json!({"status":"ok","grpc_up":healthy.load(Ordering::Relaxed),"jdbc_connection_pool_up":true,"stream_up":true}),
                )
            } else if !allowed.load(Ordering::Relaxed) {
                (403, json!({}))
            } else if head.starts_with("GET /v2/users/source-reader/rights ") {
                let rights: Vec<Json> = parties
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|party| json!({"kind":{"CanReadAs":{"value":{"party":party}}}}))
                    .collect();
                (200, json!({ "rights": rights }))
            } else if head.starts_with("GET /v2/users/source-reader ") {
                (
                    200,
                    json!({"user":{"id":"source-reader","isDeactivated":false,"identityProviderId":""}}),
                )
            } else {
                (404, json!({}))
            };
            let body = body.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, handle)
}

fn request(
    rt: &tokio::runtime::Runtime,
    address: &str,
    token: Option<&str>,
    query: Option<Json>,
) -> (u16, Json) {
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let mut request = if let Some(body) = query {
            client
                .post(
                    if address.ends_with("/query")
                        || address.ends_with("/aggregate")
                        || address.ends_with("/inspect")
                    {
                        address.to_owned()
                    } else {
                        format!("{address}/graphql")
                    },
                )
                .header("content-type", "application/json")
                .body(body.to_string())
        } else {
            client.get(address)
        };
        if let Some(token) = token {
            request = request.bearer_auth(token)
        }
        let mut response = request.send().await.unwrap();
        let status = response.status().as_u16();
        assert_eq!(response.headers().get("cache-control").unwrap(), "no-store");
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.unwrap() {
            bytes.extend_from_slice(&chunk)
        }
        (status, serde_json::from_slice(&bytes).unwrap())
    })
}
