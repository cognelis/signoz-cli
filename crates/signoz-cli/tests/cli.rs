use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::json;
use signoz_cli::output::{Meta, SuccessEnvelope};
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CANONICAL_SKILL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/signoz-cli/skills/signoz-cli/SKILL.md"
));
const CANONICAL_OPENAI_METADATA: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/signoz-cli/skills/signoz-cli/agents/openai.yaml"
));

#[test]
fn blank_query_filters_do_not_add_empty_conditions() {
    for (signal, extra, expected) in [
        (
            "logs",
            vec!["--search", "timeout"],
            "body CONTAINS 'timeout'",
        ),
        ("traces", vec![], ""),
    ] {
        let result = Command::cargo_bin("signoz-cli")
            .unwrap()
            .args([
                "--raw", "query", "build", "--signal", signal, "--since", "30m", "--filter", " \t ",
            ])
            .args(extra)
            .assert()
            .success();
        let body: serde_json::Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert_eq!(
            body["compositeQuery"]["queries"][0]["spec"]["filter"]["expression"],
            expected
        );
    }
}

fn skill_command(home: &Path, claude_config: &Path) -> Command {
    let config = home.join("broken.toml");
    std::fs::write(&config, "not valid = [").unwrap();

    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .env("HOME", home)
        .env("CLAUDE_CONFIG_DIR", claude_config)
        .env("SIGNOZ_CONFIG", config)
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY");
    command
}

fn run_skill_install(home: &Path, claude_config: &Path, target: Option<&str>) -> serde_json::Value {
    let mut command = skill_command(home, claude_config);
    command.args(["--output", "json", "skills", "install"]);
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    let output = command.output().unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn skill_install_default_installs_codex_then_claude() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    let codex_target = home.path().join(".agents/skills/signoz-cli");
    let claude_target = claude_config.path().join("skills/signoz-cli");

    let envelope = run_skill_install(home.path(), claude_config.path(), None);

    assert_eq!(envelope["schemaVersion"], "1");
    assert_eq!(envelope["command"], "skills.install");
    assert_eq!(
        envelope["data"],
        json!([
            {
                "agent": "codex",
                "path": codex_target.display().to_string(),
                "bundledVersion":env!("CARGO_PKG_VERSION"), "installedVersion":env!("CARGO_PKG_VERSION"), "skill":"signoz-cli", "status": "installed"
            },
            {
                "agent": "claude",
                "path": claude_target.display().to_string(),
                "bundledVersion":env!("CARGO_PKG_VERSION"), "installedVersion":env!("CARGO_PKG_VERSION"), "skill":"signoz-cli", "status": "installed"
            }
        ])
    );
    assert_eq!(
        std::fs::read(codex_target.join("SKILL.md")).unwrap(),
        CANONICAL_SKILL
    );
    assert_eq!(
        std::fs::read(codex_target.join("agents/openai.yaml")).unwrap(),
        CANONICAL_OPENAI_METADATA
    );
    assert_eq!(
        std::fs::read(claude_target.join("SKILL.md")).unwrap(),
        CANONICAL_SKILL
    );
    assert!(!claude_target.join("agents/openai.yaml").exists());
}

#[test]
fn skill_install_codex_target_installs_only_codex() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    let codex_target = home.path().join(".agents/skills/signoz-cli");
    let claude_target = claude_config.path().join("skills/signoz-cli");

    let envelope = run_skill_install(home.path(), claude_config.path(), Some("codex"));

    assert_eq!(
        envelope["data"],
        json!([{
            "agent": "codex",
            "path": codex_target.display().to_string(),
            "bundledVersion":env!("CARGO_PKG_VERSION"), "installedVersion":env!("CARGO_PKG_VERSION"), "skill":"signoz-cli", "status": "installed"
        }])
    );
    assert_eq!(
        std::fs::read(codex_target.join("SKILL.md")).unwrap(),
        CANONICAL_SKILL
    );
    assert!(!claude_target.exists());
}

#[test]
fn skill_install_claude_target_installs_only_claude() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    let codex_target = home.path().join(".agents/skills/signoz-cli");
    let claude_target = claude_config.path().join("skills/signoz-cli");

    let envelope = run_skill_install(home.path(), claude_config.path(), Some("claude"));

    assert_eq!(
        envelope["data"],
        json!([{
            "agent": "claude",
            "path": claude_target.display().to_string(),
            "bundledVersion":env!("CARGO_PKG_VERSION"), "installedVersion":env!("CARGO_PKG_VERSION"), "skill":"signoz-cli", "status": "installed"
        }])
    );
    assert_eq!(
        std::fs::read(claude_target.join("SKILL.md")).unwrap(),
        CANONICAL_SKILL
    );
    assert!(!codex_target.exists());
}

#[test]
fn skill_install_codex_reports_updated_then_unchanged() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    let codex_target = home.path().join(".agents/skills/signoz-cli");
    std::fs::create_dir_all(&codex_target).unwrap();
    std::fs::write(codex_target.join("SKILL.md"), "stale Skill").unwrap();

    let updated = run_skill_install(home.path(), claude_config.path(), Some("codex"));

    assert_eq!(updated["data"][0]["status"], "updated");
    assert_eq!(
        std::fs::read(codex_target.join("SKILL.md")).unwrap(),
        CANONICAL_SKILL
    );

    let unchanged = run_skill_install(home.path(), claude_config.path(), Some("codex"));

    assert_eq!(unchanged["data"][0]["status"], "unchanged");
}

#[test]
fn skill_install_filesystem_failure_is_a_structured_config_error() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".agents"), "not a directory").unwrap();

    let output = skill_command(home.path(), claude_config.path())
        .args(["--output", "json", "skills", "install", "--target", "codex"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("panicked"));
    let envelope: serde_json::Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(envelope["schemaVersion"], "1");
    assert_eq!(envelope["error"]["code"], "config");
    assert!(
        envelope["error"]["message"].as_str().unwrap().contains(
            &home
                .path()
                .join(".agents/skills/signoz-cli")
                .display()
                .to_string()
        )
    );
}

#[test]
fn skill_install_rejects_an_unknown_target() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();

    skill_command(home.path(), claude_config.path())
        .args(["skills", "install", "--target", "unknown"])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("all"))
        .stderr(predicate::str::contains("codex"))
        .stderr(predicate::str::contains("claude"));
}

#[test]
fn success_envelope_is_versioned() {
    let value = SuccessEnvelope::new("metrics.list", json!([]), Meta::default());
    let serialized = serde_json::to_value(value).unwrap();
    assert_eq!(serialized["schemaVersion"], "1");
    assert_eq!(serialized["command"], "metrics.list");
}

#[test]
fn version_is_independent_of_connection_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("broken.toml");
    std::fs::write(&config, "not valid = [").unwrap();
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--output", "json", "version"])
        .env("SIGNOZ_CONFIG", config)
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"version\""));
}

#[test]
fn verbose_diagnostics_use_the_executable_name() {
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--verbose", "--output", "json", "version"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"version\""))
        .stderr(predicate::str::contains("signoz-cli: command=version"))
        .stderr(predicate::str::contains("signoz: command=version").not());
}

#[test]
fn client_error_codes_have_stable_process_exit_codes() {
    use signoz_client::ErrorCode;
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::Validation), 2);
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::Unauthorized), 3);
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::Network), 4);
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::NotFound), 5);
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::RequestRejected), 5);
    assert_eq!(signoz_cli::output::exit_code(ErrorCode::Upstream), 6);
    assert_eq!(
        signoz_cli::output::exit_code(ErrorCode::FeatureUnsupported),
        7
    );
    assert_eq!(
        signoz_cli::output::exit_code(ErrorCode::IncompatibleResponse),
        7
    );
}

#[test]
fn config_path_does_not_require_a_readable_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("broken.toml");
    std::fs::write(&config, "not valid = [").unwrap();

    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args(["--output", "json", "config", "path"])
        .env("SIGNOZ_CONFIG", &config)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["command"], "config.path");
    assert_eq!(envelope["data"]["path"], config.display().to_string());
}

#[test]
fn init_refuses_non_interactive_input_without_writing_partial_state() {
    let home = tempfile::tempdir().unwrap();
    let claude_config = tempfile::tempdir().unwrap();
    let config = home.path().join("config.toml");

    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args(["--output", "json", "init"])
        .env("HOME", home.path())
        .env("CLAUDE_CONFIG_DIR", claude_config.path())
        .env("SIGNOZ_CONFIG", &config)
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(envelope["error"]["code"], "validation");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .unwrap()
            .contains("interactive terminal")
    );
    assert!(
        envelope["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--api-key-stdin")
    );
    assert!(!config.exists());
    assert!(!home.path().join(".agents/skills/signoz-cli").exists());
    assert!(!claude_config.path().join("skills/signoz-cli").exists());
}

#[tokio::test]
async fn doctor_reports_ordered_healthy_checks_without_exposing_identity_secrets() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-request-id", "never-print-this")
                .set_body_json(json!({
                    "data": {
                        "id": "account-id",
                        "name": "automation",
                        "orgId": "org-id",
                        "apiKey": "must-not-be-emitted"
                    }
                })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "never-print-this")
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("never-print-this"));
    assert!(!stdout.contains("must-not-be-emitted"));
    let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(envelope["schemaVersion"], "1");
    assert_eq!(envelope["command"], "doctor");
    assert_eq!(envelope["meta"]["requestId"], "[REDACTED]");
    let checks = envelope["data"].as_array().unwrap();
    assert_eq!(
        checks
            .iter()
            .map(|check| check["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "version",
            "configuration",
            "credentials",
            "api",
            "authentication",
            "package",
            "skill"
        ]
    );
    assert!(checks[..5].iter().all(|check| check["status"] == "pass"));
    assert_eq!(checks[5]["status"], "skipped");
    assert_eq!(checks[6]["name"], "skill");
    assert_eq!(envelope["meta"]["status"], 200);
}

#[test]
fn doctor_reports_missing_connection_on_stdout_and_exits_with_config_code() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args(["--output", "json", "doctor", "--no-update-check"])
        .env("SIGNOZ_CONFIG", directory.path().join("config.toml"))
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["command"], "doctor");
    let checks = envelope["data"].as_array().unwrap();
    assert_eq!(checks[0]["status"], "pass");
    assert_eq!(checks[1]["status"], "fail");
    assert_eq!(checks[2]["status"], "skipped");
    assert_eq!(checks[3]["status"], "skipped");
    assert_eq!(checks[4]["status"], "skipped");
}

#[test]
fn doctor_verbose_keeps_the_report_on_stdout_and_adds_requested_diagnostics() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--verbose",
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_CONFIG", directory.path().join("config.toml"))
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["command"], "doctor");
    assert!(String::from_utf8_lossy(&output.stderr).contains("signoz-cli: command=doctor"));
}

#[test]
fn doctor_distinguishes_missing_credentials_from_valid_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            "https://unused.example.com",
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_CONFIG", directory.path().join("config.toml"))
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["data"][1]["status"], "pass");
    assert_eq!(envelope["data"][2]["status"], "fail");
    assert_eq!(envelope["data"][3]["status"], "skipped");
    assert_eq!(envelope["data"][4]["status"], "skipped");
}

#[test]
fn doctor_does_not_echo_invalid_configuration_contents() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.toml");
    std::fs::write(&config, "never-echo-this = [").unwrap();
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args(["--output", "json", "doctor", "--no-update-check"])
        .env("SIGNOZ_CONFIG", config)
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("never-echo-this"));
    let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(envelope["data"][1]["name"], "configuration");
    assert_eq!(envelope["data"][1]["status"], "fail");
}

#[tokio::test]
async fn doctor_reports_reachable_but_unauthorized_without_leaking_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(401).set_body_string("denied: echoed-secret"))
        .expect(1)
        .mount(&server)
        .await;
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "echoed-secret")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("echoed-secret"));
    let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(envelope["meta"]["status"], 401);
    assert_eq!(envelope["data"][3]["status"], "pass");
    assert_eq!(envelope["data"][4]["status"], "fail");
}

#[tokio::test]
async fn doctor_reports_upstream_failure_and_skips_authentication() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(500).set_body_string("unavailable"))
        .expect(1)
        .mount(&server)
        .await;
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(6));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["meta"]["status"], 500);
    assert_eq!(envelope["data"][3]["status"], "fail");
    assert_eq!(envelope["data"][4]["status"], "skipped");
}

#[tokio::test]
async fn doctor_reports_malformed_identity_as_incompatible_authentication() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .expect(1)
        .mount(&server)
        .await;
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(7));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["meta"]["status"], 200);
    assert_eq!(envelope["data"][3]["status"], "pass");
    assert_eq!(envelope["data"][4]["status"], "fail");
}

#[tokio::test]
async fn doctor_rejects_an_identity_without_a_non_empty_id() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"id": "   ", "name": 42}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(7));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["meta"]["status"], 200);
    assert_eq!(envelope["data"][3]["status"], "pass");
    assert_eq!(envelope["data"][4]["status"], "fail");
}

#[tokio::test]
async fn doctor_treats_non_json_success_as_reachable_but_incompatible_authentication() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .expect(1)
        .mount(&server)
        .await;
    let output = Command::cargo_bin("signoz-cli")
        .unwrap()
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "doctor",
            "--no-update-check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(7));
    assert!(output.stderr.is_empty());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["meta"]["status"], 200);
    assert_eq!(envelope["data"][3]["status"], "pass");
    assert_eq!(envelope["data"][4]["status"], "fail");
}

#[tokio::test]
async fn metrics_list_emits_the_versioned_json_envelope() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"metrics": ["requests"]}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "metrics",
            "list",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"schemaVersion\": \"1\""))
        .stdout(predicate::str::contains("\"command\": \"metrics.list\""));
}

#[tokio::test]
async fn metrics_list_reports_upstream_limit_as_potentially_incomplete() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics"))
        .and(query_param("limit", "3"))
        .and(query_param("searchText", "http"))
        .and(query_param("source", "meter"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"metrics": ["first", "second", "third"]}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "metrics",
            "list",
            "--limit",
            "3",
            "--search",
            "http",
            "--source",
            "meter",
            "--since",
            "1h",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"second\""))
        .stdout(predicate::str::contains("\"third\""))
        .stdout(predicate::str::contains("\"first\""))
        .stdout(predicate::str::contains("\"hasMore\": true"))
        .stdout(predicate::str::contains("has no offset pagination"))
        .stdout(predicate::str::contains("\"nextOffset\"").not())
        .stdout(predicate::str::contains("\"total\":").not());
}

#[tokio::test]
async fn field_values_expose_public_discovery_filters_and_completeness() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/fields/values"))
        .and(query_param("signal", "metrics"))
        .and(query_param("name", "service.name"))
        .and(query_param("source", "meter"))
        .and(query_param("limit", "25"))
        .and(query_param("fieldContext", "resource"))
        .and(query_param("fieldDataType", "string"))
        .and(query_param("metricName", "requests"))
        .and(query_param("metricNamespace", "production"))
        .and(query_param("searchText", "checkout"))
        .and(query_param("existingQuery", "env = 'prod'"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"complete": false, "values": []}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "fields",
            "values",
            "--signal",
            "metrics",
            "service.name",
            "--source",
            "meter",
            "--limit",
            "25",
            "--context",
            "resource",
            "--type",
            "string",
            "--metric-name",
            "requests",
            "--metric-namespace",
            "production",
            "--search",
            "checkout",
            "--existing-query",
            "env = 'prod'",
            "--since",
            "1h",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"fields.values\""))
        .stdout(predicate::str::contains("\"hasMore\": true"))
        .stdout(predicate::str::contains(
            "field discovery reached the server limit",
        ));
}

#[tokio::test]
async fn public_dashboard_list_uses_server_side_search_sort_and_pagination() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/dashboards"))
        .and(query_param("query", "name = 'prod'"))
        .and(query_param("sort", "name"))
        .and(query_param("order", "asc"))
        .and(query_param("limit", "2"))
        .and(query_param("offset", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
              "dashboards": [
                {"id": "second"},
                {"id": "third"}
              ],
              "total": 3,
              "tags": [],
              "reservedKeywords": []
            }
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "dashboards",
            "list",
            "--limit",
            "2",
            "--offset",
            "1",
            "--query",
            "name = 'prod'",
            "--sort",
            "name",
            "--order",
            "asc",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"id\": \"second\""))
        .stdout(predicate::str::contains("\"id\": \"third\""))
        .stdout(predicate::str::contains("\"total\": 3"))
        .stdout(predicate::str::contains("\"hasMore\": false"));
}

#[tokio::test]
async fn legacy_list_shape_errors_are_reported_without_echoing_the_payload() {
    for (group, route) in [
        ("views", "/api/v1/explorer/views"),
        ("channels", "/api/v1/channels"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"data": {"secret": "TOP_SECRET"}})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let mut command = Command::cargo_bin("signoz-cli").unwrap();
        command
            .args(["--url", &server.uri(), "--output", "json", group, "list"])
            .env("SIGNOZ_API_KEY", "test-secret");
        if group == "views" {
            command.args(["--source-page", "logs"]);
        }
        command
            .assert()
            .code(7)
            .stdout("")
            .stderr(predicate::str::contains("incompatible_response"))
            .stderr(predicate::str::contains("TOP_SECRET").not());
    }
}

#[tokio::test]
async fn empty_and_incompatible_list_shapes_are_distinguished() {
    let empty_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/dashboards"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "data": {
                "dashboards": [],
                "total": 0,
                "tags": [],
                "reservedKeywords": []
            }
        })))
        .mount(&empty_server)
        .await;
    let mut empty = Command::cargo_bin("signoz-cli").unwrap();
    empty
        .args([
            "--url",
            &empty_server.uri(),
            "--output",
            "json",
            "dashboards",
            "list",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"total\": 0"));

    let view_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/explorer/views"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success"
        })))
        .mount(&view_server)
        .await;
    let mut views = Command::cargo_bin("signoz-cli").unwrap();
    views
        .args([
            "--url",
            &view_server.uri(),
            "--output",
            "json",
            "views",
            "list",
            "--source-page",
            "logs",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"total\": 0"));

    let metrics_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "data": {"metrics": null}
        })))
        .mount(&metrics_server)
        .await;
    let mut metrics = Command::cargo_bin("signoz-cli").unwrap();
    metrics
        .args([
            "--url",
            &metrics_server.uri(),
            "--output",
            "json",
            "metrics",
            "list",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"total\": 0"));

    let drift_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/alerts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "data": {"unexpected": true}
        })))
        .mount(&drift_server)
        .await;
    let mut drift = Command::cargo_bin("signoz-cli").unwrap();
    drift
        .args([
            "--url",
            &drift_server.uri(),
            "--output",
            "json",
            "alerts",
            "list",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .code(7)
        .stdout("")
        .stderr(predicate::str::contains(
            "\"code\": \"incompatible_response\"",
        ));
}

#[tokio::test]
async fn metrics_query_resolves_aggregation_from_catalog_metadata() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics"))
        .and(query_param("searchText", "http.requests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"metrics": [{
                "metricName": "http.requests",
                "type": "sum",
                "temporality": "cumulative",
                "isMonotonic": true
            }]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range"))
        .and(body_partial_json(json!({
            "compositeQuery": {"queries": [{"spec": {"aggregations": [{
                "metricName": "http.requests",
                "temporality": "cumulative",
                "timeAggregation": "rate",
                "spaceAggregation": "sum"
            }],
            "filter": {"expression": "service.name = 'api'"},
            "groupBy": [{"name": "service.name"}],
            "stepInterval": 300
            }}]}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"data": {"results": [{"rows": []}]}}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "metrics",
            "query",
            "http.requests",
            "--since",
            "1h",
            "--filter",
            "service.name = 'api'",
            "--group-by",
            "service.name",
            "--step",
            "300",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"metrics.query\""));
}

#[tokio::test]
async fn metrics_top_exact_cap_reports_no_offset_pagination() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/metrics/treemap"))
        .and(body_partial_json(json!({"limit": 2})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "data": {"samples": [
                {"metricName": "first"},
                {"metricName": "second"}
            ]}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "metrics",
            "top",
            "--since",
            "1h",
            "--limit",
            "2",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"hasMore\": true"))
        .stdout(predicate::str::contains("has no offset pagination"))
        .stdout(predicate::str::contains("\"nextOffset\"").not());
}

#[tokio::test]
async fn rule_history_uses_only_the_upstream_cursor_for_completeness() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/rules/rule-id/history/timeline"))
        .and(query_param("limit", "20"))
        .and(query_param("order", "desc"))
        .and(query_param("cursor", "current-cursor"))
        .and(query_param("state", "firing"))
        .and(query_param("filterExpression", "severity = 'critical'"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "items": [{"state": "firing"}],
                "nextCursor": "next-cursor"
            }
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "rules",
            "history",
            "rule-id",
            "--since",
            "1h",
            "--cursor",
            "current-cursor",
            "--order",
            "desc",
            "--state",
            "firing",
            "--filter",
            "severity = 'critical'",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"hasMore\": true"))
        .stdout(predicate::str::contains("\"cursor\": \"current-cursor\""))
        .stdout(predicate::str::contains("\"nextCursor\": \"next-cursor\""))
        .stdout(predicate::str::contains("\"nextOffset\"").not());

    let complete_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/rules/rule-id/history/timeline"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"items": vec![json!({"state": "inactive"}); 20]}
        })))
        .mount(&complete_server)
        .await;
    let mut complete = Command::cargo_bin("signoz-cli").unwrap();
    complete
        .args([
            "--url",
            &complete_server.uri(),
            "--output",
            "json",
            "rules",
            "history",
            "rule-id",
            "--since",
            "1h",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"hasMore\": false"))
        .stdout(predicate::str::contains("\"nextCursor\"").not());
}

#[tokio::test]
async fn unauthorized_is_json_on_stderr_and_never_leaks_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(401).set_body_string("denied"))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--url", &server.uri(), "--output", "json", "auth", "check"])
        .env("SIGNOZ_API_KEY", "never-print-this")
        .assert()
        .code(3)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"unauthorized\""))
        .stderr(predicate::str::contains("\"status\": 401"))
        .stderr(predicate::str::contains("never-print-this").not());
}

#[tokio::test]
async fn auth_check_success_uses_the_service_account_route() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "id": "account-id",
                "name": "automation",
                "orgId": "org-id",
                "apiKey": "must-not-be-emitted"
            }
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--url", &server.uri(), "--output", "json", "auth", "check"])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"auth.check\""))
        .stdout(predicate::str::contains("\"authenticated\": true"))
        .stdout(predicate::str::contains("must-not-be-emitted").not());
}

#[tokio::test]
async fn channel_list_projects_safe_summaries_without_provider_credentials() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "success",
            "data": [{
                "id": "channel-id",
                "type": "slack",
                "createdAt": "2026-07-22T00:00:00Z",
                "updatedAt": "2026-07-22T00:00:00Z",
                "data": "{\"name\":\"on-call\",\"webhookUrl\":\"https://secret.invalid/hook\",\"apiKey\":\"provider-secret\"}"
            }]
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "channels",
            "list",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"name\": \"on-call\""))
        .stdout(predicate::str::contains("provider-secret").not())
        .stdout(predicate::str::contains("secret.invalid").not())
        .stdout(predicate::str::contains("webhookUrl").not());
}

#[tokio::test]
async fn metrics_usage_combines_both_reference_endpoints_at_the_cli_boundary() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics/dashboards"))
        .and(query_param("metricName", "http.requests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/metrics/alerts"))
        .and(query_param("metricName", "http.requests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "metrics",
            "usage",
            "http.requests",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"metrics.usage\""))
        .stdout(predicate::str::contains("\"dashboards\""))
        .stdout(predicate::str::contains("\"alerts\""));
}

#[tokio::test]
async fn cli_timeout_oversize_and_reflected_secret_errors_are_structured() {
    let timeout_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_secs(2))
                .set_body_json(json!({"data": {}})),
        )
        .mount(&timeout_server)
        .await;
    let mut timeout = Command::cargo_bin("signoz-cli").unwrap();
    timeout
        .args([
            "--url",
            &timeout_server.uri(),
            "--output",
            "json",
            "--timeout",
            "1",
            "auth",
            "check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .code(4)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"timeout\""));

    let oversize_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'x'; 64 * 1024 * 1024 + 1]))
        .mount(&oversize_server)
        .await;
    let mut oversize = Command::cargo_bin("signoz-cli").unwrap();
    oversize
        .args([
            "--url",
            &oversize_server.uri(),
            "--output",
            "json",
            "auth",
            "check",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .code(7)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"response_too_large\""));

    let reflected_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/service_accounts/me"))
        .respond_with(ResponseTemplate::new(400).set_body_string("bad key: echo-secret"))
        .mount(&reflected_server)
        .await;
    let mut reflected = Command::cargo_bin("signoz-cli").unwrap();
    reflected
        .args([
            "--url",
            &reflected_server.uri(),
            "--output",
            "json",
            "auth",
            "check",
        ])
        .env("SIGNOZ_API_KEY", "echo-secret")
        .assert()
        .code(5)
        .stdout("")
        .stderr(predicate::str::contains("[REDACTED]"))
        .stderr(predicate::str::contains("echo-secret").not());
}

#[tokio::test]
async fn log_search_sends_v5_spec_and_reports_pagination_meta() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range"))
        .and(body_partial_json(json!({
            "schemaVersion": "v1",
            "requestType": "raw",
            "compositeQuery": {"queries": [{"spec": {
                "signal": "logs",
                "filter":{"expression":"(body CONTAINS 'timeout') AND (service.name = 'checkout')"},
                "order":[{"key":{"name":"timestamp"},"direction":"asc"},{"key":{"name":"id"},"direction":"asc"}],
                "limit": 1,
                "offset": 2
            }}]}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"data": {"results": [{"rows": [{"data": {"body": "failed"}}]}]}}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "logs",
            "search",
            "--service",
            "checkout",
            "--order",
            "asc",
            "--search",
            "timeout",
            "--since",
            "1h",
            "--limit",
            "1",
            "--offset",
            "2",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"limit\": 1"))
        .stdout(predicate::str::contains("\"offset\": 2"))
        .stdout(predicate::str::contains("\"nextOffset\": 3"))
        .stdout(predicate::str::contains("\"start\""))
        .stdout(predicate::str::contains("\"end\""));
}

#[tokio::test]
async fn aggregate_commands_require_a_field_and_never_advertise_offset_pagination() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range"))
        .and(body_partial_json(json!({
            "requestType": "scalar",
            "compositeQuery": {"queries": [{"spec": {
                "signal": "logs",
                "limit": 1,
                "aggregations": [{"expression": "p99(duration_nano)"}]
            }}]}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"data": {"results": [{"rows": [{"data": {"p99": 42}}]}]}}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "logs",
            "aggregate",
            "--since",
            "1h",
            "--aggregation",
            "p99",
            "--aggregate-on",
            "duration_nano",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"logs.aggregate\""))
        .stdout(predicate::str::contains("\"hasMore\"").not())
        .stdout(predicate::str::contains("\"nextOffset\"").not());
    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert!(
        body.pointer("/compositeQuery/queries/0/spec/offset")
            .is_none()
    );

    let mut missing_field = Command::cargo_bin("signoz-cli").unwrap();
    missing_field
        .args([
            "--output",
            "json",
            "traces",
            "aggregate",
            "--since",
            "1h",
            "--aggregation",
            "avg",
        ])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains(
            "--aggregate-on is required for --aggregation avg",
        ));

    let mut offset = Command::cargo_bin("signoz-cli").unwrap();
    offset
        .args([
            "--output",
            "json",
            "logs",
            "aggregate",
            "--since",
            "1h",
            "--offset",
            "1",
        ])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("unexpected argument '--offset'"));
}

#[tokio::test]
async fn aggregate_commands_support_grouped_time_series() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range"))
        .and(body_partial_json(json!({
            "requestType": "time_series",
            "compositeQuery": {"queries": [{"spec": {
                "signal": "traces",
                "limit": 25,
                "stepInterval": 300,
                "groupBy": [{"name": "service.name"}],
                "aggregations": [{"expression": "count()"}]
            }}]}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"data": {"results": [{"rows": []}]}}
        })))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "traces",
            "aggregate",
            "--since",
            "1h",
            "--group-by",
            "service.name",
            "--step",
            "300",
            "--limit",
            "25",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "\"command\": \"traces.aggregate\"",
        ));
}

#[test]
fn invalid_time_is_a_validation_error_before_network_access() {
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--output", "json", "logs", "search", "--since", "0h"])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"validation\""));
}

#[test]
fn missing_connection_is_a_structured_configuration_error() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--output", "json", "auth", "check"])
        .env("SIGNOZ_CONFIG", directory.path().join("config.toml"))
        .env_remove("SIGNOZ_URL")
        .env_remove("SIGNOZ_API_KEY")
        .assert()
        .code(3)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"config\""));
}

#[test]
fn raw_query_rejects_non_v5_json_before_network_access() {
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--output", "json", "query", "run", "--file", "-"])
        .write_stdin("{}")
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("Query Builder v5"));
}

#[test]
fn meter_hour_overflow_is_a_structured_validation_error_before_connection_setup() {
    let directory = tempfile::tempdir().unwrap();
    for (start, end) in [(i64::MIN, i64::MIN + 1), (i64::MAX - 1, i64::MAX)] {
        let output = Command::cargo_bin("signoz-cli")
            .unwrap()
            .env("SIGNOZ_CONFIG", directory.path().join("config.toml"))
            .env("SIGNOZ_CLI_CREDENTIAL_STORE", "file")
            .env_remove("SIGNOZ_URL")
            .env_remove("SIGNOZ_API_KEY")
            .args([
                "--output",
                "json",
                "meters",
                "summary",
                "--start",
                &format!("@{start}"),
                "--end",
                &format!("@{end}"),
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "validation");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("out of bounds")
        );
    }
}

#[tokio::test]
async fn raw_query_inserts_an_omitted_v5_schema_version() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range"))
        .and(body_partial_json(json!({"schemaVersion": "v1"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;
    let request = json!({
        "start": 1,
        "end": 2,
        "requestType": "raw",
        "compositeQuery": {"queries": [{
            "type": "builder_query",
            "spec": {"name": "A", "signal": "logs"}
        }]}
    });
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "query",
            "run",
            "--file",
            "-",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .write_stdin(request.to_string())
        .assert()
        .success();
}

#[tokio::test]
async fn query_preview_uses_the_public_lightweight_validation_endpoint_by_default() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v5/query_range/preview"))
        .and(query_param("verbose", "false"))
        .and(body_partial_json(json!({"schemaVersion": "v1"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"queries": [{"valid": true}]}
        })))
        .mount(&server)
        .await;
    let request = json!({
        "start": 1,
        "end": 2,
        "requestType": "raw",
        "compositeQuery": {"queries": [{
            "type": "builder_query",
            "spec": {"name": "A", "signal": "logs"}
        }]}
    });

    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args([
            "--url",
            &server.uri(),
            "--output",
            "json",
            "query",
            "preview",
            "--file",
            "-",
        ])
        .env("SIGNOZ_API_KEY", "test-secret")
        .write_stdin(request.to_string())
        .assert()
        .success()
        .stdout(predicate::str::contains("\"command\": \"query.preview\""));
}

#[tokio::test]
async fn unsupported_rule_list_reports_the_minimum_version() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v2/rules"))
        .respond_with(ResponseTemplate::new(404).set_body_string("missing"))
        .mount(&server)
        .await;
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--url", &server.uri(), "--output", "json", "rules", "list"])
        .env("SIGNOZ_API_KEY", "test-secret")
        .assert()
        .code(7)
        .stdout("")
        .stderr(predicate::str::contains(
            "\"code\": \"feature_unsupported\"",
        ))
        .stderr(predicate::str::contains("requires SigNoz 0.120 or newer"));
}

struct RemoteCase {
    args: &'static [&'static str],
    method: &'static str,
    path: &'static str,
    command: &'static str,
    response: serde_json::Value,
}

async fn assert_remote_cases(cases: Vec<RemoteCase>) {
    for case in cases {
        let server = MockServer::start().await;
        Mock::given(method(case.method))
            .and(path(case.path))
            .respond_with(ResponseTemplate::new(200).set_body_json(case.response))
            .expect(1)
            .mount(&server)
            .await;
        let mut arguments = vec![
            "--url".to_owned(),
            server.uri(),
            "--output".to_owned(),
            "json".to_owned(),
        ];
        arguments.extend(case.args.iter().map(|value| (*value).to_owned()));
        let mut command = Command::cargo_bin("signoz-cli").unwrap();
        command
            .args(arguments)
            .env("SIGNOZ_API_KEY", "test-secret")
            .assert()
            .success()
            .stdout(predicate::str::contains(format!(
                "\"command\": \"{}\"",
                case.command
            )));
    }
}

#[tokio::test]
async fn remaining_remote_subcommands_dispatch_to_their_read_routes() {
    let query_response = || json!({"data": {"data": {"results": [{"rows": []}]}}});
    let cases = [
        RemoteCase {
            args: &["metrics", "top", "--since", "1h"],
            method: "POST",
            path: "/api/v2/metrics/treemap",
            command: "metrics.top",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["metrics", "cardinality", "requests", "--since", "1h"],
            method: "GET",
            path: "/api/v2/metrics/attributes",
            command: "metrics.cardinality",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["fields", "keys", "--signal", "logs"],
            method: "GET",
            path: "/api/v1/fields/keys",
            command: "fields.keys",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["fields", "values", "--signal", "logs", "service.name"],
            method: "GET",
            path: "/api/v1/fields/values",
            command: "fields.values",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["logs", "aggregate", "--since", "1h"],
            method: "POST",
            path: "/api/v5/query_range",
            command: "logs.aggregate",
            response: query_response(),
        },
        RemoteCase {
            args: &["traces", "search", "--since", "1h"],
            method: "POST",
            path: "/api/v5/query_range",
            command: "traces.search",
            response: query_response(),
        },
        RemoteCase {
            args: &["traces", "aggregate", "--since", "1h"],
            method: "POST",
            path: "/api/v5/query_range",
            command: "traces.aggregate",
            response: query_response(),
        },
        RemoteCase {
            args: &["traces", "get", "trace-id", "--since", "1h"],
            method: "POST",
            path: "/api/v5/query_range",
            command: "traces.get",
            response: query_response(),
        },
        RemoteCase {
            args: &["services", "list", "--since", "1h"],
            method: "POST",
            path: "/api/v1/services",
            command: "services.list",
            response: json!([]),
        },
        RemoteCase {
            args: &["services", "operations", "checkout", "--since", "1h"],
            method: "POST",
            path: "/api/v1/service/top_operations",
            command: "services.operations",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["alerts", "list"],
            method: "GET",
            path: "/api/v1/alerts",
            command: "alerts.list",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["rules", "get", "rule-id"],
            method: "GET",
            path: "/api/v2/rules/rule-id",
            command: "rules.get",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["rules", "history", "rule-id", "--since", "1h"],
            method: "GET",
            path: "/api/v2/rules/rule-id/history/timeline",
            command: "rules.history",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["dashboards", "get", "dashboard-id"],
            method: "GET",
            path: "/api/v2/dashboards/dashboard-id",
            command: "dashboards.get",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["views", "list", "--source-page", "logs"],
            method: "GET",
            path: "/api/v1/explorer/views",
            command: "views.list",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["views", "get", "view-id"],
            method: "GET",
            path: "/api/v1/explorer/views/view-id",
            command: "views.get",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["channels", "list"],
            method: "GET",
            path: "/api/v1/channels",
            command: "channels.list",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["channels", "get", "channel-id"],
            method: "GET",
            path: "/api/v1/channels/channel-id",
            command: "channels.get",
            response: json!({"data": {}}),
        },
    ];

    assert_remote_cases(cases.into()).await;
}

#[tokio::test]
async fn extended_observability_subcommands_dispatch_to_their_routes() {
    let query_response = || json!({"data": {"data": {"results": [{"rows": []}]}}});
    let cases = vec![
        RemoteCase {
            args: &["metrics", "metadata", "requests"],
            method: "GET",
            path: "/api/v2/metrics/metadata",
            command: "metrics.metadata",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["metrics", "highlights", "requests"],
            method: "GET",
            path: "/api/v2/metrics/highlights",
            command: "metrics.highlights",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["metrics", "inspect", "requests", "--since", "15m"],
            method: "POST",
            path: "/api/v2/metrics/inspect",
            command: "metrics.inspect",
            response: json!({"data": {"series": []}}),
        },
        RemoteCase {
            args: &["services", "dependencies", "--since", "1h"],
            method: "POST",
            path: "/api/v1/dependency_graph",
            command: "services.dependencies",
            response: json!([]),
        },
        RemoteCase {
            args: &["exceptions", "list", "--since", "1h"],
            method: "POST",
            path: "/api/v1/listErrors",
            command: "exceptions.list",
            response: json!([]),
        },
        RemoteCase {
            args: &["exceptions", "group", "group-id", "--timestamp", "123"],
            method: "GET",
            path: "/api/v1/errorFromGroupID",
            command: "exceptions.group",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["infrastructure", "check", "hosts"],
            method: "GET",
            path: "/api/v2/infra_monitoring/checks",
            command: "infrastructure.check",
            response: json!({"data": {"ready": true}}),
        },
        RemoteCase {
            args: &["infrastructure", "list", "hosts", "--since", "1h"],
            method: "POST",
            path: "/api/v2/infra_monitoring/hosts",
            command: "infrastructure.list",
            response: json!({"data": {"records": [], "total": 0}}),
        },
        RemoteCase {
            args: &["meters", "summary", "--since", "7d"],
            method: "POST",
            path: "/api/v5/query_range",
            command: "meters.summary",
            response: query_response(),
        },
        RemoteCase {
            args: &["rules", "history-stats", "rule-id", "--since", "1h"],
            method: "GET",
            path: "/api/v2/rules/rule-id/history/stats",
            command: "rules.history-stats",
            response: json!({"data": {}}),
        },
        RemoteCase {
            args: &["rules", "history-status", "rule-id", "--since", "1h"],
            method: "GET",
            path: "/api/v2/rules/rule-id/history/overall_status",
            command: "rules.history-status",
            response: json!({"data": []}),
        },
        RemoteCase {
            args: &["rules", "history-contributors", "rule-id", "--since", "1h"],
            method: "GET",
            path: "/api/v2/rules/rule-id/history/top_contributors",
            command: "rules.history-contributors",
            response: json!({"data": []}),
        },
    ];

    assert_remote_cases(cases).await;
}

#[test]
fn clap_errors_are_structured_when_json_is_requested() {
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["--output", "json", "logs", "search", "--invented-flag"])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"validation\""))
        .stderr(predicate::str::contains("unexpected argument"))
        .stderr(predicate::str::contains(
            "\"hint\": \"Run `signoz-cli --help`",
        ))
        .stderr(predicate::str::contains("Run `signoz --help`").not());
}

#[test]
fn clap_errors_are_structured_for_auto_output_in_a_pipeline() {
    let mut command = Command::cargo_bin("signoz-cli").unwrap();
    command
        .args(["logs", "search", "--invented-flag"])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicate::str::contains("\"code\": \"validation\""))
        .stderr(predicate::str::contains("unexpected argument"));
}

#[test]
fn export_cannot_replace_config_or_change_it_before_rejection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "# original\n").unwrap();
    Command::cargo_bin("signoz-cli")
        .unwrap()
        .current_dir(dir.path())
        .arg("--config-file")
        .arg(&path)
        .args([
            "config",
            "set",
            "language",
            "zh",
            "--out-file",
            "./config.toml",
        ])
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicates::str::contains("overwrite"));
    for (dest, code) in [(".signoz-cli.lock", 2), (".", 7)] {
        Command::cargo_bin("signoz-cli")
            .unwrap()
            .current_dir(dir.path())
            .arg("--config-file")
            .arg(&path)
            .args(["config", "set", "language", "zh", "--out-file", dest])
            .assert()
            .code(code)
            .stdout("");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# original\n");
    }
}

#[test]
fn query_output_paths_are_checked_before_saving() {
    let dir = tempfile::tempdir().unwrap();
    for dest in ["./body.json", ".", "body.json/receipt.json"] {
        Command::cargo_bin("signoz-cli")
            .unwrap()
            .current_dir(dir.path())
            .args([
                "query",
                "build",
                "--signal",
                "logs",
                "--out",
                "body.json",
                "--out-file",
                dest,
            ])
            .assert()
            .code(2)
            .stdout("");
        assert!(!dir.path().join("body.json").exists());
    }
    Command::cargo_bin("signoz-cli")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "query",
            "build",
            "--signal",
            "logs",
            "--out",
            "body.json",
            "--out-file",
            "receipt.json",
        ])
        .assert()
        .success()
        .stdout("");
    Command::cargo_bin("signoz-cli")
        .unwrap()
        .current_dir(dir.path())
        .args(["query", "validate", "--file", "body.json"])
        .assert()
        .success();
}
