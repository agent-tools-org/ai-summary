//! Integration tests for v3.2 usability and reliability improvements:
//! bare URL auto-routing, Accept: text/markdown negotiation, JSON fetch,
//! --fast extractive mode (English + CJK), expanded setup, and doctor.

#[allow(dead_code)]
mod summary_fixture;

use serde_json::Value;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
use summary_fixture::{Fixture, Server};

fn serve_custom(content_type: &str, body: &str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let ct = content_type.to_owned();
    let payload = body.to_owned();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0_u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        req
    });
    (format!("http://{addr}/docs"), handle)
}

#[test]
fn bare_url_auto_routes_to_fetch_and_negotiates_markdown() {
    let (url, handle) = serve_custom(
        "text/markdown; charset=utf-8",
        "# Cloudflare Markdown\n\nServed natively for AI agents.",
    );
    let fixture = Fixture::new();
    let output = fixture.run(&["--raw", "--json", &url], "");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let req = handle.join().unwrap();
    assert!(
        req.to_ascii_lowercase().contains("accept: text/markdown"),
        "expected Accept: text/markdown header, got:\n{req}"
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["pages"][0]["extractor"], "markdown");
    assert!(json["pages"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Served natively for AI agents."));
}

#[test]
fn fetch_accepts_application_json_endpoints() {
    let (url, handle) = serve_custom(
        "application/json",
        r#"{"openapi":"3.1.0","info":{"title":"Demo"}}"#,
    );
    let fixture = Fixture::new();
    let output = fixture.run(&["--raw", "--json", "fetch", &url], "");
    let _ = handle.join();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json["pages"][0]["text"]
        .as_str()
        .unwrap()
        .contains("\"openapi\":\"3.1.0\""));
}

#[test]
fn fast_extractive_fetch_works_without_any_llm_and_focuses_cjk_query() {
    let filler = "# Background\n\nGeneral overview paragraph with filler words.\n\n".repeat(120);
    let body = format!(
        "{filler}# TLS & JWT 认证配置\n\n启用 TLS 1.3 并验证 JWT 签名即可保护 API 网关。\n\n```rust\nlet tls = true;\n```\n"
    );
    let server = Server::new(200, &body);
    let fixture = Fixture::new();
    let output = fixture.run(
        &[
            "--fast",
            "--metadata",
            &server.url,
            "-p",
            "JWT TLS 认证配置",
            "--max-chars",
            "800",
        ],
        "",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["provider"], "extractive");
    assert_eq!(json["model"], "extractive-bm25");
    let summary = json["summary"].as_str().unwrap();
    assert!(summary.contains("TLS 1.3"));
    assert!(summary.contains("JWT 签名"));
}

#[test]
fn fast_extractive_stdin_summarization_requires_no_backend() {
    let filler = "# Unrelated\n\nLots of boilerplate log lines here.\n\n".repeat(80);
    let input = format!("{filler}# Retry Policy\n\nAlways honor Retry-After on HTTP 429.\n");
    let fixture = Fixture::new();
    let output = fixture.run(&["--fast", "--metadata", "sum", "HTTP 429 retry"], &input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["provider"], "extractive");
    assert!(json["summary"]
        .as_str()
        .unwrap()
        .contains("Retry-After on HTTP 429"));
}

#[test]
fn setup_saves_multiple_providers_and_config_redacts_all_keys() {
    let fixture = Fixture::new();
    let saved = fixture.run(
        &[
            "setup",
            "--gemini-key",
            "secret-gemini-123",
            "--tavily-key",
            "secret-tavily-456",
            "--brave-key",
            "secret-brave-789",
        ],
        "",
    );
    assert!(
        saved.status.success(),
        "{}",
        String::from_utf8_lossy(&saved.stderr)
    );
    let cfg = fixture.run(&["config"], "");
    let stdout = String::from_utf8_lossy(&cfg.stdout);
    assert!(!stdout.contains("secret-gemini-123"));
    assert!(!stdout.contains("secret-tavily-456"));
    assert!(!stdout.contains("secret-brave-789"));

    let doc = fixture.run(&["--json", "doctor"], "");
    assert!(doc.status.success());
    let json: Value = serde_json::from_slice(&doc.stdout).unwrap();
    assert_eq!(
        json["summary"]["gemini"]["status"],
        "configured_not_checked"
    );
    assert_eq!(json["summary"]["extractive_fast"]["status"], "ready");
    assert_eq!(json["search"]["tavily"]["status"], "configured_not_checked");
    assert_eq!(json["search"]["brave"]["status"], "configured_not_checked");
}

#[test]
fn init_defaults_to_non_blocking_post_hooks_and_supports_fast_intercept_switch() {
    let fixture = Fixture::new();
    let root = fixture.path(".claude");
    std::fs::create_dir_all(root.join("hooks")).unwrap();
    let legacy_search = root.join("hooks/ai-summary-prewebsearch.sh");
    std::fs::write(&legacy_search, "#!/bin/bash\n").unwrap();
    let settings_path = root.join("settings.json");
    std::fs::write(
        &settings_path,
        serde_json::json!({
            "hooks": {
                "PreToolUse": [{
                    "matcher": "WebSearch",
                    "hooks": [{"type": "command", "command": legacy_search}]
                }]
            }
        })
        .to_string(),
    )
    .unwrap();

    // Default init migrates legacy blocking PreToolUse web hooks to non-blocking PostToolUse.
    assert!(fixture.run(&["init"], "").status.success());
    let settings: Value = serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    let pre = settings["hooks"]["PreToolUse"].as_array().unwrap();
    let post = settings["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(pre.len(), 1);
    assert_eq!(pre[0]["matcher"], "Bash");
    assert_eq!(post.len(), 2);
    assert!(root.join("hooks/ai-summary-postwebfetch.sh").exists());
    assert!(root.join("hooks/ai-summary-postwebsearch.sh").exists());
    assert!(!legacy_search.exists());

    // Switching to --fast-intercept installs PreToolUse WebFetch inline extractor and cleans up PostToolUse WebFetch.
    assert!(fixture
        .run(&["init", "--fast-intercept"], "")
        .status
        .success());
    let settings: Value = serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    let pre = settings["hooks"]["PreToolUse"].as_array().unwrap();
    let post = settings["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(pre.len(), 2);
    assert!(pre.iter().any(|g| g["matcher"] == "WebFetch"));
    assert_eq!(post.len(), 1);
    assert_eq!(post[0]["matcher"], "WebSearch");
    assert!(root.join("hooks/ai-summary-prewebfetch.sh").exists());
    assert!(!root.join("hooks/ai-summary-postwebfetch.sh").exists());

    // Uninstall cleans up both PreToolUse and PostToolUse cleanly.
    assert!(fixture.run(&["init", "--uninstall"], "").status.success());
    let settings: Value = serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    assert!(settings.get("hooks").is_none());
    assert!(!root.join("hooks/ai-summary-prewebfetch.sh").exists());
    assert!(!root.join("hooks/ai-summary-postwebsearch.sh").exists());
}

#[test]
#[cfg(unix)]
fn fast_intercept_webfetch_hook_returns_inline_extract_or_falls_through_silently() {
    let jq_available = std::process::Command::new("jq")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !jq_available {
        return;
    }

    let (url, handle) = serve_custom(
        "text/markdown; charset=utf-8",
        "# Retry Guide\n\nUse exponential backoff with jitter and respect the Retry-After header when handling HTTP 429 and 503 responses.\n",
    );
    let fixture = Fixture::new();
    assert!(fixture
        .run(&["init", "--fast-intercept"], "")
        .status
        .success());

    let bin_dir = fixture.path("hook-bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_ai-summary"), bin_dir.join("ai-summary"))
        .unwrap();
    let path_env = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
    );
    let hook = fixture.path(".claude/hooks/ai-summary-prewebfetch.sh");

    // 1. Reachable URL -> returns extracted content inline in hookSpecificOutput.
    let payload = serde_json::json!({
        "tool_input": {"url": url, "prompt": "HTTP 429 retry"}
    })
    .to_string();
    let mut child = std::process::Command::new("/bin/bash")
        .arg(&hook)
        .env_clear()
        .env("HOME", fixture.path(""))
        .env("PATH", &path_env)
        .env("NO_PROXY", "127.0.0.1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(
        !output.stdout.is_empty(),
        "expected inline hook JSON, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = handle.join();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    let reason = json["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("ai-summary --fast"));
    assert!(reason.contains("Retry-After"));

    // 2. Unreachable URL -> exits 0 with empty stdout (silent passthrough to native WebFetch).
    let dead_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://{}/down", dead_listener.local_addr().unwrap());
    drop(dead_listener);
    let fail_payload = serde_json::json!({
        "tool_input": {"url": dead_url, "prompt": "anything"}
    })
    .to_string();
    let mut child = std::process::Command::new("/bin/bash")
        .arg(&hook)
        .env_clear()
        .env("HOME", fixture.path(""))
        .env("PATH", &path_env)
        .env("NO_PROXY", "127.0.0.1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(fail_payload.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(
        output.stdout.is_empty(),
        "expected silent passthrough on fetch failure, got: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}
