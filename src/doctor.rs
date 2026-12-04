//! Report installed tools and provider readiness without sending a prompt.
//! Hosted authentication checks are explicit and print no keys or endpoint URLs.

use crate::{commands::output, config::Config, llm::OPENROUTER_API_URL, subprocess, Cli};
use reqwest::{
    blocking::{Client, RequestBuilder},
    Url,
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    net::{SocketAddr, TcpStream},
    process::Command,
    time::Duration,
};

#[derive(Serialize)]
struct Status {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

pub fn run(cli: &Cli, cfg: &Config, check_hosted: bool) {
    let client =
        crate::credential_client().unwrap_or_else(|error| crate::commands::fail(2, &error));
    let tools = ["defuddle", "agent-browser", "gh", "repomix", "opencode"]
        .into_iter()
        .map(|name| (name, identify(name)))
        .collect::<BTreeMap<_, _>>();
    let http = http_status(&client, cfg);
    let openrouter = openrouter_status(&client, cfg, check_hosted);
    let gemini_summary = configured(&cfg.gemini_api_key);
    let openai_env = configured(&cfg.openai_api_key);
    let groq_env = configured(&cfg.groq_api_key);
    let deepseek_env = configured(&cfg.deepseek_api_key);
    let nvidia_env = configured(&cfg.nvidia_api_key);
    let search = [
        ("gemini", configured(&cfg.gemini_api_key)),
        ("tavily", configured(&cfg.tavily_api_key)),
        ("exa", configured(&cfg.exa_api_key)),
        ("brave", configured(&cfg.brave_api_key)),
        ("searxng", configured(&cfg.searxng_url)),
    ];
    let local_hints = if http.status == "unreachable" {
        detect_local_servers()
    } else {
        Vec::new()
    };
    if output::structured(cli) {
        output::emit_json(json!({
            "tools": tools,
            "summary": {
                "http": http,
                "openrouter": openrouter,
                "gemini": gemini_summary,
                "openai_env": openai_env,
                "groq_env": groq_env,
                "deepseek_env": deepseek_env,
                "nvidia_env": nvidia_env,
                "opencode_model": cfg.opencode_model,
                "nvidia_model": cfg.nvidia_model,
                "extractive_fast": state("ready"),
            },
            "search": search.iter().map(|(name, status)| (*name, status)).collect::<BTreeMap<_, _>>(),
            "local_servers_detected": local_hints,
            "summary_timeout_secs": cfg.summary_timeout_secs.clamp(1, 600),
            "opencode_timeout_secs": cfg.opencode_timeout_secs.clamp(1, 600),
        }));
    } else {
        println!("Summary backends:");
        for (name, status) in [
            ("  HTTP summary", &http),
            ("  OpenRouter", &openrouter),
            ("  Gemini", &gemini_summary),
            ("  OpenAI (env)", &openai_env),
            ("  Groq (env)", &groq_env),
            ("  DeepSeek (env)", &deepseek_env),
            ("  NVIDIA NIM (env)", &nvidia_env),
        ] {
            display(name, status);
        }
        println!("  opencode model: {}", cfg.opencode_model);
        println!("  Fast extractive (--fast): ready — no LLM required");

        println!("\nSearch providers:");
        for (name, status) in &search {
            display(&format!("  {name}"), status);
        }

        println!("\nOptional tools:");
        for (name, status) in &tools {
            display(&format!("  {name}"), status);
        }

        print_next_steps(
            &http,
            &openrouter,
            &gemini_summary,
            &openai_env,
            &groq_env,
            &deepseek_env,
            &nvidia_env,
            &tools,
            &search,
            &local_hints,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn print_next_steps(
    http: &Status,
    openrouter: &Status,
    gemini: &Status,
    openai: &Status,
    groq: &Status,
    deepseek: &Status,
    nvidia: &Status,
    tools: &BTreeMap<&str, Status>,
    search: &[(&str, Status)],
    local_hints: &[&str],
) {
    let mut tips = Vec::new();
    let has_summary = http.status == "reachable"
        || openrouter.status != "not_configured"
        || gemini.status != "not_configured"
        || openai.status != "not_configured"
        || groq.status != "not_configured"
        || deepseek.status != "not_configured"
        || nvidia.status != "not_configured"
        || tools
            .get("opencode")
            .is_some_and(|s| s.status == "installed");

    if !has_summary {
        tips.push(
            "No LLM backend ready: run `ai-summary setup --gemini-key YOUR_KEY` (or `--openrouter-key`), or use `--fast` for instant no-LLM extraction."
                .to_string(),
        );
    }
    for hint in local_hints {
        tips.push((*hint).to_string());
    }
    let has_search_api = search
        .iter()
        .any(|(_, status)| status.status != "not_configured");
    if !has_search_api {
        tips.push(
            "No search API configured (DDG HTML scraping may hit CAPTCHAs): run `ai-summary setup --brave-key ...`, `--tavily-key`, `--exa-key`, `--gemini-key`, or `--searxng-url`."
                .to_string(),
        );
    }
    if !tips.is_empty() {
        println!("\nNext steps:");
        for tip in tips {
            println!("  - {tip}");
        }
    }
}

fn detect_local_servers() -> Vec<&'static str> {
    let mut hints = Vec::new();
    if tcp_open("127.0.0.1:11434") {
        hints.push(
            "Ollama detected on 127.0.0.1:11434 — run `ai-summary setup --set-api-url http://127.0.0.1:11434 --set-model <model>`",
        );
    }
    if tcp_open("127.0.0.1:1234") {
        hints.push(
            "LM Studio detected on 127.0.0.1:1234 — run `ai-summary setup --set-api-url http://127.0.0.1:1234 --set-model <model>`",
        );
    }
    hints
}

fn tcp_open(addr: &str) -> bool {
    addr.parse::<SocketAddr>()
        .ok()
        .and_then(|socket| TcpStream::connect_timeout(&socket, Duration::from_millis(200)).ok())
        .is_some()
}

fn display(name: &str, status: &Status) {
    println!(
        "{name}: {}{}",
        status.status,
        status
            .detail
            .as_ref()
            .map(|value| format!(" — {value}"))
            .unwrap_or_default()
    );
}

fn identify(name: &str) -> Status {
    let result = subprocess::capture(
        Command::new(name).arg("--version"),
        None,
        Duration::from_secs(2),
        4096,
    );
    match result {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout);
            Status {
                status: "installed",
                detail: version
                    .lines()
                    .next()
                    .map(|line| crate::text::prefix(line, 120).into()),
            }
        }
        Ok(_) => state("version_failed"),
        Err(error) if error.contains("No such file") => state("missing"),
        Err(_) => state("unavailable"),
    }
}

fn http_status(client: &Client, cfg: &Config) -> Status {
    let Ok(mut url) = Url::parse(&cfg.api_url) else {
        return state("invalid_endpoint");
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return state("invalid_endpoint");
    }
    if !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")) {
        return state("external_not_checked");
    }
    let base = url.path().trim_end_matches('/');
    let path = if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    };
    url.set_path(&path);
    let mut request = client.get(url);
    if !cfg.api_key.is_empty() {
        request = request.bearer_auth(&cfg.api_key);
    }
    probe(request)
}

fn openrouter_status(client: &Client, cfg: &Config, check: bool) -> Status {
    if cfg.openrouter_api_key.is_empty() {
        return state("not_configured");
    }
    if !check {
        return state("configured_not_checked");
    }
    let url = format!("{OPENROUTER_API_URL}/v1/key");
    let mut status = probe(client.get(url).bearer_auth(&cfg.openrouter_api_key));
    if status.status == "reachable" {
        status.status = "key_valid";
        status.detail = Some("chat availability and account credits were not checked".into());
    }
    status
}

fn probe(request: RequestBuilder) -> Status {
    let response = match request.timeout(Duration::from_secs(3)).send() {
        Ok(response) => response,
        Err(error) if error.is_timeout() => return state("timed_out"),
        Err(error) if error.is_connect() => return state("unreachable"),
        Err(_) => return state("request_failed"),
    };
    match response.status().as_u16() {
        200..=299 => state("reachable"),
        401 | 403 => state("authentication_failed"),
        402 => state("credits_required"),
        429 => state("rate_limited"),
        status => Status {
            status: "http_error",
            detail: Some(format!("HTTP {status}")),
        },
    }
}

fn configured(key: &str) -> Status {
    if key.is_empty() {
        state("not_configured")
    } else {
        state("configured_not_checked")
    }
}

fn state(status: &'static str) -> Status {
    Status {
        status,
        detail: None,
    }
}
