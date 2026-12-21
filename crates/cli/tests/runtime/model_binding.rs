//! CLI binding checks against owned storage and current mock source grants.
use super::*;

#[test]
#[ignore = "requires owned PostgreSQL; mock source authority; no Canton ledger writes"]
fn model_binding_cli_checks_source_authority_and_readiness_before_activation() {
    use cantongrid_models::Catalog;
    initialize_env("CANTONGRID_DESTINATION_URL").unwrap();
    let root = std::env::temp_dir().join(format!("cantongrid-bind-cli-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let allowed = Arc::new(AtomicBool::new(true));
    let healthy = Arc::new(AtomicBool::new(true));
    let (url, source_thread) = source(stop.clone(), allowed.clone(), healthy.clone());
    let mut running = Running {
        child: None,
        directory: root.clone(),
        stop,
        source: Some(source_thread),
    };
    let namespace = format!("bind_cli_{}", std::process::id());
    let mut definition: Json =
        serde_json::from_str(include_str!("../../assets/models/visibility.json")).unwrap();
    definition["models"][0]["name"] = namespace.clone().into();
    let catalog = Catalog::parse(&definition.to_string()).unwrap();
    let model = &catalog.models()[0];
    let template = &model.template;
    let context = SourceContext::new(namespace.clone(), "synthetic".into(), 1).unwrap();
    let source_database = "host=127.0.0.1 port=9 user=read_only dbname=synthetic";
    let plan = Plan::pqs(
        context.clone(),
        [party("A"), party("B")].into(),
        [template.clone()].into(),
    )
    .unwrap()
    .with_source_binding(cantongrid_runtime::config::source_binding(
        &url,
        "source-reader",
        &cantongrid_postgres::identity_local(source_database).unwrap(),
        &format!("{url}/readyz"),
    ));
    let config = json!({"version":1,"authorization":{"endpoint":url,"user":"source-reader","source":namespace,"network":"synthetic","generation":1,"parties":["A","B"],"credential_env":"CANTONGRID_TEST_SOURCE_TOKEN"},"source_database_env":"CANTONGRID_TEST_PQS_URL","destination_database_env":"CANTONGRID_DESTINATION_URL","source_health":format!("{url}/readyz"),"templates":[template],"history":"snapshot_forward_partial","archive_policy":"prior_create_current_grants","payload":"raw_json","retention":"retain_while_authorized","api":{"bind":"127.0.0.1:0","issuer":"owned-tests","audience":"owned-api","token_key_env":"CANTONGRID_TEST_API_KEY","cursor_key_env":"CANTONGRID_TEST_CURSOR_KEY","grants_file":"grants.json"}});
    let path = root.join("runtime.json");
    std::fs::write(&path, config.to_string()).unwrap();
    let key = "local-owned-fixture-organization-key-0001";
    let token = jwt("source-reader", key, clock() + 600);
    let command = |rest: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cantongrid"));
        cmd.args([
            "models",
            "bind",
            path.to_str().unwrap(),
            &namespace,
            &model.name,
            "1",
        ])
        .args(rest)
        .env("CANTONGRID_TEST_PQS_URL", source_database)
        .env("CANTONGRID_TEST_SOURCE_TOKEN", &token)
        .env_remove("CANTONGRID_TEST_API_KEY")
        .env_remove("CANTONGRID_TEST_CURSOR_KEY");
        cmd.output().unwrap()
    };
    let mut store = Store::open_env("CANTONGRID_DESTINATION_URL").unwrap();
    store.register_models(&namespace, &catalog).unwrap();
    store.install_model(&namespace, &model.name, 1).unwrap();
    let lease = SourceLease::from_verified(
        context.binding(),
        [party("A"), party("B")],
        Instant::now(),
        MAX_SOURCE_LEASE,
        Instant::now() + Duration::from_secs(60),
    )
    .unwrap();
    store
        .apply_authorized(
            &plan,
            &Batch {
                context,
                position: "snapshot".into(),
                events: vec![Event {
                    id: "created".into(),
                    contract: "first".into(),
                    template: template.clone(),
                    witnesses: [party("A")].into(),
                    observed_at_micros: 1,
                    ledger_at_micros: None,
                    origin: None,
                    action: Action::Create(Value::RawJson(
                        include_str!("../../assets/models/visibility-payload.json").into(),
                    )),
                }],
            },
            &lease,
        )
        .unwrap();
    let relation = format!("cantongrid_models.\"{}\"", model.sql_plan().unwrap().table);
    let count = || -> i64 {
        cantongrid_postgres::connect_env("CANTONGRID_DESTINATION_URL")
            .unwrap()
            .query_one(&format!("SELECT count(*) FROM {relation}"), &[])
            .unwrap()
            .get(0)
    };
    for (allow, health) in [(false, true), (true, false)] {
        allowed.store(allow, Ordering::Relaxed);
        healthy.store(health, Ordering::Relaxed);
        let output = command(&[]);
        assert!(!output.status.success());
        assert_eq!(count(), 0);
        assert!(!String::from_utf8_lossy(&output.stderr).contains(&token));
    }
    allowed.store(true, Ordering::Relaxed);
    healthy.store(true, Ordering::Relaxed);
    assert!(!command(&["--replace", "0"]).status.success());
    let output = command(&[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Json = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["result"]["changed"], true);
    assert_eq!(result["result"]["projected_rows"], 1);
    assert_eq!(count(), 1);
    let retry: Json = serde_json::from_slice(&command(&[]).stdout).unwrap();
    assert_eq!(retry["result"]["changed"], false);
    assert_eq!(
        store.checkpoint(&plan).unwrap().as_deref(),
        Some("snapshot")
    );
    // The same installed binding now supplies a typed schema; callers never supply party IDs.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let mut api_config = config.clone();
    api_config["api"]["bind"] = address.to_string().into();
    std::fs::write(&path, api_config.to_string()).unwrap();
    let grants = json!({"version":1,"epoch":1,"principals":{
        "a":{"enabled":true,"parties":["A"]},"b":{"enabled":true,"parties":["B"]}}});
    std::fs::write(root.join("grants.json"), grants.to_string()).unwrap();
    running.child = Some(
        Command::new(env!("CARGO_BIN_EXE_cantongrid"))
            .args(["serve", path.to_str().unwrap()])
            .env("CANTONGRID_TEST_PQS_URL", source_database)
            .env("CANTONGRID_TEST_SOURCE_TOKEN", &token)
            .env("CANTONGRID_TEST_API_KEY", key)
            .env(
                "CANTONGRID_TEST_CURSOR_KEY",
                "local-cursor-test-key-separated-00000001",
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect(address).is_err() {
        assert!(Instant::now() < deadline, "model API did not start");
        thread::sleep(Duration::from_millis(20));
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let base = format!("http://{address}/models");
    let field = model.api_name().unwrap();
    let selection = format!(
        "{field}(namespace:\"{namespace}\"){{visibleTotal fingerprint items{{contractId values{{amount sequence note}}}}}}"
    );
    let operation = json!({"query":format!("query($cursor:String,$limit:Int){{{selection}}}").replace("(namespace:","(cursor:$cursor,limit:$limit,namespace:"),"variables":{"cursor":null,"limit":null}});
    let a = jwt("a", key, clock() + 600);
    let b = jwt("b", key, clock() + 600);
    assert_eq!(request(&rt, &base, None, Some(operation.clone())).0, 401);
    let (status, result) = request(&rt, &base, Some(&a), Some(operation.clone()));
    assert_eq!(status, 200);
    assert!(result.get("errors").is_none(), "{result}");
    assert_eq!(result["data"][&field]["visibleTotal"], "1");
    assert_eq!(
        result["data"][&field]["items"][0]["values"]["amount"],
        "12345678901234567890.1234567891"
    );
    assert_eq!(
        result["data"][&field]["items"][0]["values"]["sequence"],
        "9223372036854775807"
    );
    assert!(result["data"][&field]["items"][0]["values"]["note"].is_null());
    let (_, hidden) = request(&rt, &base, Some(&b), Some(operation.clone()));
    assert_eq!(hidden["data"][&field]["visibleTotal"], "0");
    assert_eq!(hidden["data"][&field]["items"], json!([]));
    // Catalog metadata is scoped to active project bindings; it never serializes expressions.
    let rest_base = format!("http://{address}/v1/models");
    assert_eq!(request(&rt, &rest_base, None, None).0, 401);
    let (status, discovery) = request(&rt, &rest_base, Some(&a), None);
    assert_eq!(status, 200, "{discovery}");
    let discovery = discovery["models"].clone();
    assert_eq!(discovery[0]["queryField"], field);
    assert_eq!(discovery[0]["revision"], "1");
    assert!(discovery[0].get("model").is_none());
    assert!(discovery[0]["fields"][0].get("path").is_none());
    let (_, gql_discovery) = request(
        &rt,
        &base,
        Some(&a),
        Some(
            json!({"query":"{models{namespace name revision fingerprint queryField diagnosticQueryField fields{name kind nullable scale operators}}}"}),
        ),
    );
    assert_eq!(gql_discovery["data"]["models"], discovery);
    let endpoint = format!("{rest_base}/{namespace}/{}/query", model.name);
    let (_, described) = request(
        &rt,
        &format!("{rest_base}/{namespace}/{}", model.name),
        Some(&a),
        None,
    );
    assert_eq!(described, discovery[0]);
    // Add two visible values and a cheaper private B value. Filtering/counting must stay scoped.
    let lease = SourceLease::from_verified(
        plan.context().binding(),
        [party("A"), party("B")],
        Instant::now(),
        MAX_SOURCE_LEASE,
        Instant::now() + Duration::from_secs(60),
    )
    .unwrap();
    let events = [
        ("second", "2.0", "A"),
        ("third", "10.0", "A"),
        ("private", "1.0", "B"),
    ]
    .into_iter()
    .map(|(contract, amount, witness)| {
        let mut payload: Json =
            serde_json::from_str(include_str!("../../assets/models/visibility-payload.json"))
                .unwrap();
        payload["amount"] = amount.into();
        if contract == "second" {
            payload["note"] = "\"".repeat(1900).into();
        }
        Event {
            id: format!("created-{contract}"),
            contract: contract.into(),
            template: template.clone(),
            witnesses: [party(witness)].into(),
            observed_at_micros: 2,
            ledger_at_micros: None,
            origin: None,
            action: Action::Create(Value::RawJson(payload.to_string())),
        }
    })
    .collect();
    store
        .apply_authorized(
            &plan,
            &Batch {
                context: plan.context().clone(),
                position: "additional".into(),
                events,
            },
            &lease,
        )
        .unwrap();
    let input = json!({"limit":1,"filters":{"amount":{"gte":"0","lt":"20.0"}},"sort":{"field":"amount","direction":"asc"}});
    let (status, page) = request(&rt, &endpoint, Some(&a), Some(input.clone()));
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["visibleTotal"], "2");
    assert_eq!(page["items"][0]["contractId"], "second");
    let cursor = page["nextCursor"].as_str().unwrap();
    let mut next = input.clone();
    next["cursor"] = cursor.into();
    let (_, second) = request(&rt, &endpoint, Some(&a), Some(next.clone()));
    assert_eq!(second["items"][0]["contractId"], "third");
    assert!(second["nextCursor"].is_null());
    let gql_page = json!({"query":format!("query($cursor:String){{{field}(namespace:\"{namespace}\",limit:1,cursor:$cursor,filters:{{amount:{{gte:\"0.0\",lt:\"20\"}}}},sort:{{field:\"amount\",direction:asc}}){{visibleTotal nextCursor fingerprint items{{contractId values{{amount sequence note label owner state}}}}}}}}"), "variables":{"cursor":cursor}});
    let (_, gql_second) = request(&rt, &base, Some(&a), Some(gql_page));
    assert_eq!(
        gql_second["data"][&field]["items"][0]["contractId"], "third",
        "{gql_second}"
    );
    assert_eq!(gql_second["data"][&field]["visibleTotal"], "2");
    // REST array sorting and GraphQL orderBy share normalized semantics and signed cursors.
    let compound = json!({"limit":1,"filters":{"amount":{"gte":"0","lt":"20"}},"sort":[{"field":"amount"},{"field":"sequence","direction":"desc"}]});
    let (status, page) = request(&rt, &endpoint, Some(&a), Some(compound));
    assert_eq!(status, 200, "{page}");
    let compound_operation = json!({"query":format!("query($cursor:String){{{field}(namespace:\"{namespace}\",limit:1,cursor:$cursor,filters:{{amount:{{gte:\"0\",lt:\"20\"}}}},orderBy:[{{field:\"amount\"}},{{field:\"sequence\",direction:desc}}]){{items{{contractId}}}}}}"),"variables":{"cursor":page["nextCursor"]}});
    let (_, page) = request(&rt, &base, Some(&a), Some(compound_operation));
    assert_eq!(
        page["data"][&field]["items"][0]["contractId"], "third",
        "{page}"
    );
    assert_eq!(request(&rt, &endpoint, Some(&b), Some(next.clone())).0, 400);
    next["sort"]["direction"] = "desc".into();
    assert_eq!(request(&rt, &endpoint, Some(&a), Some(next)).0, 400);
    for invalid in [
        json!({"filters":{"amount":{"eq":1.2}}}),
        json!({"filters":{"amount":{"eq":"1.00000000001"}}}),
        json!({"sort":{"field":"unknown"}}),
        json!({"sort":{"field":"amount;DROP TABLE x"}}),
        json!({"filters":{"missing":{"eq":"x"}}}),
        json!({"filters":{"label":{"gt":"x"}}}),
        json!({"limit":26}),
        json!({"cursor":"bad-token"}),
    ] {
        assert_eq!(request(&rt, &endpoint, Some(&a), Some(invalid)).0, 400);
    }
    // Duplicate keys and floats must fail before conversion loses their original encoding.
    for body in [
        r#"{"filters":{"amount":{"eq":"1","eq":"2"}}}"#,
        r#"{"filters":{"amount":{"eq":1.2}}}"#,
    ] {
        rt.block_on(async {
            let response = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .post(&endpoint)
                .bearer_auth(&a)
                .header("content-type", "application/json")
                .body(body.to_owned())
                .send()
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), 400);
        });
    }
    // A valid projected string can expand beyond the signed-token cap after nested escaping.
    // Return no page instead of handing the client a cursor that cannot be resumed.
    assert_eq!(
        request(
            &rt,
            &endpoint,
            Some(&a),
            Some(json!({"limit":1,"sort":{"field":"note"}}))
        )
        .0,
        503
    );
    let (_, limited) = request(
        &rt,
        &base,
        Some(&a),
        Some(json!({"query":format!("{{a:{selection} b:{selection} c:{selection}}}")})),
    );
    assert!(limited.get("errors").is_some());
    let (_, unknown) = request(
        &rt,
        &base,
        Some(&a),
        Some(json!({"query":format!("{{{}(namespace:\"missing\"){{visibleTotal}}}}",field)})),
    );
    assert!(unknown.get("errors").is_some());
    // Every rebuild command is a fresh process: resume from persisted progress and renew source
    // authority each time. No organization API keys are needed by this destination operator.
    let mut revision = model.clone();
    revision.revision = 2;
    let revision_catalog =
        Catalog::parse(&json!({"version":1,"models":[revision]}).to_string()).unwrap();
    store
        .register_models(&namespace, &revision_catalog)
        .unwrap();
    store.install_model(&namespace, &model.name, 2).unwrap();
    let rebuild = |action: &str, job: &str, extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cantongrid"))
            .args(["models", "rebuild", action, path.to_str().unwrap(), job])
            .args(extra)
            .env("CANTONGRID_TEST_PQS_URL", source_database)
            .env("CANTONGRID_TEST_SOURCE_TOKEN", &token)
            .env_remove("CANTONGRID_TEST_API_KEY")
            .env_remove("CANTONGRID_TEST_CURSOR_KEY")
            .output()
            .unwrap()
    };
    let progress = |action: &str, job: &str, extra: &[&str]| {
        let result = rebuild(action, job, extra);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output: Json = serde_json::from_slice(&result.stdout).unwrap();
        assert!(!output.to_string().contains("scan_after"));
        output["result"].clone()
    };
    let finish = |job: &str, expected: &str| {
        for _ in 0..20 {
            let result = progress("step", job, &["--limit", "2"]);
            if result["phase"] == expected {
                return;
            }
        }
        panic!("CLI rebuild did not reach expected phase");
    };
    assert!(
        !rebuild("step", "missing", &["--limit", "0"])
            .status
            .success()
    );
    assert_eq!(
        progress(
            "start",
            "cli-v2",
            &[&namespace, &model.name, "2", "--replace", "1"]
        )["phase"],
        "cleaning"
    );
    progress("step", "cli-v2", &["--limit", "1"]);
    assert_eq!(
        progress("step", "cli-v2", &["--limit", "1"])["scanned"],
        "1"
    );
    healthy.store(false, Ordering::Relaxed);
    assert!(!rebuild("step", "cli-v2", &[]).status.success());
    healthy.store(true, Ordering::Relaxed);
    assert_eq!(progress("status", "cli-v2", &[])["scanned"], "1");
    let (_, discovered) = request(&rt, &rest_base, Some(&a), None);
    assert_eq!(discovered["models"][0]["revision"], "1");
    finish("cli-v2", "ready");
    allowed.store(false, Ordering::Relaxed);
    assert!(!rebuild("activate", "cli-v2", &[]).status.success());
    allowed.store(true, Ordering::Relaxed);
    assert_eq!(progress("activate", "cli-v2", &[])["phase"], "cleanup");
    assert_eq!(
        request(&rt, &endpoint, Some(&a), Some(input.clone())).1["visibleTotal"],
        "2"
    );
    assert_eq!(
        request(&rt, &endpoint, Some(&a), Some(json!({"cursor":cursor}))).0,
        400
    );
    assert_eq!(
        request(
            &rt,
            &endpoint,
            Some(&b),
            Some(json!({"filters":{"amount":{"eq":"1"}}}))
        )
        .1["visibleTotal"],
        "1"
    );
    finish("cli-v2", "complete");
    // A rollback also uses staging; it never runs an unbounded in-place copy or deletion.
    progress(
        "start",
        "cli-rollback",
        &[&namespace, &model.name, "1", "--replace", "2"],
    );
    finish("cli-rollback", "ready");
    progress("activate", "cli-rollback", &[]);
    finish("cli-rollback", "complete");
    assert_eq!(
        request(&rt, &rest_base, Some(&a), None).1["models"][0]["revision"],
        "1"
    );
    healthy.store(false, Ordering::Relaxed);
    assert_eq!(request(&rt, &rest_base, Some(&a), None).0, 503);
    assert_eq!(
        request(&rt, &endpoint, Some(&a), Some(input.clone())).0,
        503
    );
    assert_eq!(
        request(&rt, &base, Some(&a), Some(operation.clone())).0,
        503
    );
    healthy.store(true, Ordering::Relaxed);
    allowed.store(false, Ordering::Relaxed);
    assert_eq!(
        request(&rt, &base, Some(&a), Some(operation.clone())).0,
        503
    );
    allowed.store(true, Ordering::Relaxed);
    let mut revoked = grants;
    revoked["principals"]["a"]["enabled"] = false.into();
    std::fs::write(root.join("grants.json"), revoked.to_string()).unwrap();
    assert_eq!(request(&rt, &base, Some(&a), Some(operation)).0, 401);
    assert_eq!(request(&rt, &rest_base, Some(&a), None).0, 401);
    assert_eq!(request(&rt, &endpoint, Some(&a), Some(input)).0, 401);
    // Only test-owned destination rows/tables are removed; the fake authority is read-only.
    let mut client = cantongrid_postgres::connect_env("CANTONGRID_DESTINATION_URL").unwrap();
    let stream: String = client
        .query_one(
            "SELECT stream_key FROM cantongrid.model_bindings WHERE namespace=$1",
            &[&namespace],
        )
        .unwrap()
        .get(0);
    client
        .batch_execute(&format!("DROP TABLE {relation}"))
        .unwrap();
    for table in [
        "model_rebuild_dirty",
        "model_rebuilds",
        "model_bindings",
        "outbox",
        "events",
        "contracts",
        "batches",
        "streams",
    ] {
        client
            .execute(
                &format!("DELETE FROM cantongrid.{table} WHERE stream_key=$1"),
                &[&stream],
            )
            .unwrap();
    }
    client
        .execute(
            "DELETE FROM cantongrid.model_installations WHERE namespace=$1",
            &[&namespace],
        )
        .unwrap();
    client
        .execute(
            "DELETE FROM cantongrid.model_revisions WHERE namespace=$1",
            &[&namespace],
        )
        .unwrap();
    let revision_table = revision.sql_plan().unwrap().table;
    client
        .batch_execute(&format!(
            "DROP TABLE cantongrid_models.\"{revision_table}\""
        ))
        .unwrap();
    for fingerprint in [
        model.fingerprint().unwrap(),
        revision.fingerprint().unwrap(),
    ] {
        client
            .execute(
                "DELETE FROM cantongrid.model_tables WHERE fingerprint=$1",
                &[&fingerprint],
            )
            .unwrap();
    }
}
