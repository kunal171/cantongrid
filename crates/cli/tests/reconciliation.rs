//! Offline CLI controls execute outside the checkout with unusable live credentials and local fixtures.
use serde_json::{Value as Json, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Separate test invocations may run concurrently inside one integration-test process.
static NEXT_SCRATCH: AtomicUsize = AtomicUsize::new(0);

/// Own a unique temporary directory; cleanup removes only this test's supplied local inputs.
struct Scratch(PathBuf);
impl Scratch {
    /// Copy packaged fixtures so the command cannot depend on the repository working directory.
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "cantongrid-reconciliation-{}-{}",
            std::process::id(),
            NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        fs::write(
            directory.join("policy.json"),
            include_str!("../assets/reconciliation/backing-policy.json"),
        )
        .unwrap();
        fs::write(
            directory.join("model.json"),
            include_str!("../assets/reconciliation/backing-model.json"),
        )
        .unwrap();
        fs::write(
            directory.join("private-fixture.json"),
            include_str!("../assets/reconciliation/backing-fixture.json"),
        )
        .unwrap();
        Self(directory)
    }
    /// Evaluation must not require or echo environmental source tokens or SQL connection strings.
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cantongrid"))
            .args(args)
            .current_dir(&self.0)
            .env("CANTONGRID_SOURCE_TOKEN", "private-credential-sentinel")
            .env(
                "CANTONGRID_DESTINATION_URL",
                "invalid private-database-sentinel",
            )
            .output()
            .unwrap()
    }
}

/// Select models explicitly and fail closed on ambiguous/unbounded documents without accessing sources.
#[test]
fn model_preflight_checks_the_selected_schema_without_installation_or_source_access() {
    let s = Scratch::new();
    let policy = fs::read(s.0.join("policy.json")).unwrap();
    let mut catalog: Json =
        serde_json::from_str(include_str!("../assets/reconciliation/backing-model.json")).unwrap();
    let mut incompatible = catalog["models"][0].clone();
    incompatible["name"] = "aaa_incompatible".into();
    incompatible["fields"]["free"]["as"]["scale"] = 9.into();
    catalog["models"].as_array_mut().unwrap().push(incompatible);
    let document = catalog.to_string();
    fs::write(s.0.join("model.json"), &document).unwrap();
    let arguments = [
        "reconcile",
        "preflight",
        "policy.json",
        "model.json",
        "example-org",
        "synthetic_backing",
    ];
    let result = s.run(&arguments);
    assert!(result.status.success());
    let diagnostic: Json = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(diagnostic["operation"], "reconciliation_model_preflight");
    assert_eq!(
        diagnostic["preflight"]["model"]["name"],
        "synthetic_backing"
    );
    assert_eq!(diagnostic["preflight"]["status"], "schema_compatible");
    assert_eq!(
        diagnostic["preflight"]["fingerprint"],
        "51170ae1b12f73f98e1df3b86e0ddd810adcc35d7fa0585901467ed58437cac8"
    );
    assert_eq!(diagnostic["preflight"]["activeBindingChecked"], false);
    assert_eq!(diagnostic["sourceAccess"], "not_performed");
    assert_eq!(diagnostic["ledgerExecution"], "not_performed");
    for selected in ["aaa_incompatible", "missing_private_model"] {
        let mut args = arguments;
        args[5] = selected;
        let failed = s.run(&args);
        assert!(!failed.status.success());
        assert!(failed.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&failed.stderr).contains(selected));
    }
    assert_eq!(fs::read(s.0.join("policy.json")).unwrap(), policy);
    assert_eq!(
        fs::read_to_string(s.0.join("model.json")).unwrap(),
        document
    );
    for output in [&result.stdout, &result.stderr] {
        let text = String::from_utf8_lossy(output);
        for secret in [
            "private_balances",
            "SyntheticReconciliation",
            "model.json",
            "private-credential-sentinel",
            "private-database-sentinel",
        ] {
            assert!(!text.contains(secret));
        }
    }
    let mut extra = arguments.to_vec();
    extra.push("--install");
    assert!(!s.run(&extra).status.success());
    for invalid in [
        br#"{"version":1,"version":1,"models":[]}"#.to_vec(),
        b"private-catalog-sentinel".to_vec(),
        vec![b' '; 65537],
        vec![0xff],
    ] {
        fs::write(s.0.join("model.json"), &invalid).unwrap();
        let failed = s.run(&arguments);
        assert!(!failed.status.success());
        assert!(failed.stdout.is_empty());
        let error = String::from_utf8_lossy(&failed.stderr);
        assert!(!error.contains("private-catalog-sentinel") && !error.contains("model.json"));
        assert_eq!(fs::read(s.0.join("model.json")).unwrap(), invalid);
    }
}
impl Drop for Scratch {
    /// Temporary input cleanup is confined to this process's dedicated test directory.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// CLI success is diagnostic-only, and unsupported modes cannot mutate data or obtain authority.
#[test]
fn offline_policy_commands_remain_unverified_redacted_and_do_not_mutate_inputs() {
    let s = Scratch::new();
    let before = fs::read(s.0.join("policy.json")).unwrap();
    let initial_files = fs::read_dir(&s.0).unwrap().count();
    let validation = s.run(&["reconcile", "validate", "policy.json"]);
    assert!(validation.status.success());
    let valid: Json = serde_json::from_slice(&validation.stdout).unwrap();
    assert_eq!(valid["operation"], "reconciliation_policy_validation");
    assert_eq!(valid["sourceAccess"], "not_performed");
    let fingerprint = valid["policy"]["fingerprint"].as_str().unwrap();
    assert_eq!(fingerprint.len(), 64);
    for (fixture, expected) in [
        (
            json!({"free":"0.1","locked":"0.2","payout":"0.1","contracts":"3"}),
            "satisfied",
        ),
        (
            json!({"free":"0.1","locked":"0.1","payout":"0.1","contracts":"3","complete":true}),
            "violated",
        ),
        (json!({"free":"private-value-sentinel"}), "unavailable"),
    ] {
        let input = fixture.to_string();
        fs::write(s.0.join("private-fixture.json"), &input).unwrap();
        let evaluated = s.run(&[
            "reconcile",
            "evaluate",
            "policy.json",
            "private-fixture.json",
        ]);
        assert!(evaluated.status.success());
        let report: Json = serde_json::from_slice(&evaluated.stdout).unwrap();
        assert_eq!(report["report"]["status"], "unverified");
        assert_eq!(report["report"]["coverage"], "supplied_fixture_only");
        assert_eq!(report["report"]["completeWithinConfiguredScope"], false);
        assert!(
            report["report"]["sourceScope"].is_null() && report["report"]["sourceOffset"].is_null()
        );
        assert_eq!(report["report"]["policy"]["fingerprint"], fingerprint);
        assert_eq!(report["report"]["checks"][0]["fixtureComparison"], expected);
        assert_eq!(report["sourceAccess"], "not_performed");
        assert_eq!(report["ledgerExecution"], "not_performed");
        for output in [&evaluated.stdout, &evaluated.stderr] {
            let text = String::from_utf8_lossy(output);
            for secret in [
                "private-value-sentinel",
                "private-fixture.json",
                "private-credential-sentinel",
                "private-database-sentinel",
            ] {
                assert!(!text.contains(secret));
            }
        }
        assert_eq!(
            fs::read_to_string(s.0.join("private-fixture.json")).unwrap(),
            input
        );
    }
    for args in [
        vec![
            "reconcile",
            "evaluate",
            "policy.json",
            "private-fixture.json",
            "--write",
        ],
        vec!["reconcile", "serve", "private-fixture.json"],
        vec![
            "reconcile",
            "validate",
            "policy.json",
            "--network",
            "mainnet",
        ],
    ] {
        assert!(!s.run(&args).status.success());
    }
    assert_eq!(fs::read(s.0.join("policy.json")).unwrap(), before);
    fs::write(
        s.0.join("policy.json"),
        "private-policy-sentinel-invalid-json",
    )
    .unwrap();
    let failure = s.run(&["reconcile", "validate", "policy.json"]);
    assert!(!failure.status.success());
    assert!(!String::from_utf8_lossy(&failure.stderr).contains("private-policy-sentinel"));
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), initial_files);
    assert!(!before.is_empty());
}

/// Version-2 grouped policies and multi-input fixtures evaluate offline without source access or leaks.
#[test]
fn grouped_v2_cli_commands_evaluate_multi_input_fixtures_safely() {
    let s = Scratch::new();
    let policy_text = include_str!("../assets/reconciliation/grouped-supply-policy.json");
    let fixture_text = include_str!("../assets/reconciliation/grouped-supply-fixture.json");
    fs::write(s.0.join("grouped-policy.json"), policy_text).unwrap();
    fs::write(s.0.join("grouped-fixture.json"), fixture_text).unwrap();

    let validation = s.run(&["reconcile", "validate", "grouped-policy.json"]);
    assert!(validation.status.success());
    let valid: Json = serde_json::from_slice(&validation.stdout).unwrap();
    assert_eq!(valid["operation"], "reconciliation_policy_validation");
    assert_eq!(valid["policy"]["version"], 2);
    assert_eq!(valid["sourceAccess"], "not_performed");
    let fingerprint = valid["policy"]["fingerprint"].as_str().unwrap().to_owned();

    let evaluated = s.run(&[
        "reconcile",
        "evaluate",
        "grouped-policy.json",
        "grouped-fixture.json",
    ]);
    assert!(evaluated.status.success());
    let report: Json = serde_json::from_slice(&evaluated.stdout).unwrap();
    assert_eq!(report["operation"], "reconciliation_fixture_evaluation");
    assert_eq!(report["report"]["formatVersion"], 2);
    assert_eq!(report["report"]["status"], "unverified");
    assert_eq!(report["report"]["comparison"], "satisfied");
    assert_eq!(report["report"]["coverage"], "supplied_fixture_only");
    assert_eq!(report["report"]["evidenceClass"], "fixture");
    assert_eq!(report["report"]["unitsDeclaredOnly"], true);
    assert_eq!(report["report"]["completeWithinConfiguredScope"], false);
    assert_eq!(report["report"]["groups"], "2");
    assert_eq!(report["report"]["contracts"]["reserves"], "2");
    assert_eq!(report["report"]["contracts"]["lots"], "2");
    assert_eq!(report["report"]["contracts"]["asks"], "1");
    assert_eq!(report["report"]["policy"]["fingerprint"], fingerprint);
    assert_eq!(report["report"]["checks"][0]["satisfied"], "2");
    assert_eq!(report["sourceAccess"], "not_performed");
    assert_eq!(report["ledgerExecution"], "not_performed");

    // Redaction: group keys, amounts and environment secrets never appear in CLI output.
    for output in [&evaluated.stdout, &evaluated.stderr] {
        let text = String::from_utf8_lossy(output);
        for secret in [
            "synthetic_operator",
            "market_1",
            "10.5000000000",
            "grouped-fixture.json",
            "private-credential-sentinel",
            "private-database-sentinel",
        ] {
            assert!(!text.contains(secret), "{secret}");
        }
    }
    assert_eq!(
        fs::read_to_string(s.0.join("grouped-policy.json")).unwrap(),
        policy_text
    );
    assert_eq!(
        fs::read_to_string(s.0.join("grouped-fixture.json")).unwrap(),
        fixture_text
    );
}

/// Grouped preflight reads explicit local bindings and rejects duplicate keys and unsupported shapes.
#[test]
fn grouped_preflight_uses_strict_bindings_and_keeps_v1_command_shape() {
    let s = Scratch::new();
    for (file, contents) in [
        (
            "grouped-policy.json",
            include_str!("../assets/reconciliation/grouped-supply-policy.json"),
        ),
        (
            "grouped-models.json",
            include_str!("../assets/reconciliation/grouped-supply-models.json"),
        ),
        (
            "bindings.json",
            include_str!("../assets/reconciliation/grouped-supply-bindings.json"),
        ),
    ] {
        fs::write(s.0.join(file), contents).unwrap();
    }
    let args = [
        "reconcile",
        "preflight",
        "grouped-policy.json",
        "grouped-models.json",
        "example-org",
        "--bindings",
        "bindings.json",
    ];
    let evaluated = s.run(&args);
    assert!(
        evaluated.status.success(),
        "{}",
        String::from_utf8_lossy(&evaluated.stderr)
    );
    let result: Json = serde_json::from_slice(&evaluated.stdout).unwrap();
    assert_eq!(
        result["operation"],
        "reconciliation_grouped_model_preflight"
    );
    assert_eq!(
        result["preflight"]["models"]["reserves"]["name"],
        "market_reserves"
    );
    assert_eq!(result["preflight"]["referencedFields"]["asks"], 3);
    assert_eq!(result["preflight"]["activeBindingChecked"], false);
    assert_eq!(result["sourceAccess"], "not_performed");
    assert_eq!(result["ledgerExecution"], "not_performed");

    let mut wrong_version = args;
    wrong_version[2] = "policy.json";
    assert!(!s.run(&wrong_version).status.success());
    let mut unexpected = args;
    unexpected[5] = "--other";
    assert!(!s.run(&unexpected).status.success());
    for malformed in [
        r#"{"lots":"private-selection","lots":"position_lots","reserves":"market_reserves","asks":"yes_sell_orders"}"#,
        r#"{"lots":"private-selection","reserves":"market_reserves","asks":"yes_sell_orders"}"#,
        r#"{"lots":1,"reserves":"market_reserves","asks":"yes_sell_orders"}"#,
        r#"["position_lots","market_reserves","yes_sell_orders"]"#,
    ] {
        fs::write(s.0.join("bindings.json"), malformed).unwrap();
        let rejected = s.run(&args);
        assert!(!rejected.status.success());
        assert!(rejected.stdout.is_empty());
        let failure = String::from_utf8_lossy(&rejected.stderr);
        for value in [
            "private-selection",
            "bindings.json",
            "private-credential-sentinel",
        ] {
            assert!(!failure.contains(value));
        }
    }
}
