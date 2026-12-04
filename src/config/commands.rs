//! Implement redacted config display and atomic setup writes.
//! Stores TOML in the existing per-user configuration location.

use super::{config_path, load_config};
use std::{fs, io, path::Path};

const TEMPLATE: &str = include_str!("default.toml");

#[derive(Default)]
pub struct SetupOptions<'a> {
    pub openrouter_key: Option<&'a str>,
    pub clear_openrouter: bool,
    pub gemini_key: Option<&'a str>,
    pub gemini_model: Option<&'a str>,
    pub brave_key: Option<&'a str>,
    pub tavily_key: Option<&'a str>,
    pub exa_key: Option<&'a str>,
    pub searxng_url: Option<&'a str>,
    pub opencode_model: Option<&'a str>,
    pub nvidia_model: Option<&'a str>,
    pub api_url: Option<&'a str>,
    pub api_key: Option<&'a str>,
    pub model: Option<&'a str>,
}

impl SetupOptions<'_> {
    fn updates(&self) -> Vec<(&'static str, &str)> {
        [
            ("openrouter_api_key", self.openrouter_key),
            ("gemini_api_key", self.gemini_key),
            ("gemini_model", self.gemini_model),
            ("brave_api_key", self.brave_key),
            ("tavily_api_key", self.tavily_key),
            ("exa_api_key", self.exa_key),
            ("searxng_url", self.searxng_url),
            ("opencode_model", self.opencode_model),
            ("nvidia_model", self.nvidia_model),
            ("api_url", self.api_url),
            ("api_key", self.api_key),
            ("model", self.model),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect()
    }
}

pub fn print_config() -> Result<(), String> {
    let path = config_path();
    if !path.exists() {
        save_config(&path, TEMPLATE).map_err(write_error)?;
    }
    let mut cfg = load_config()?;
    for field in [
        &mut cfg.api_key,
        &mut cfg.brave_api_key,
        &mut cfg.tavily_api_key,
        &mut cfg.exa_api_key,
        &mut cfg.gemini_api_key,
        &mut cfg.cf_api_token,
        &mut cfg.jina_api_key,
        &mut cfg.openrouter_api_key,
    ] {
        if !field.is_empty() {
            *field = "[redacted]".into();
        }
    }
    if let Ok(mut url) = reqwest::Url::parse(&cfg.api_url) {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        cfg.api_url = url.to_string();
    } else {
        cfg.api_url = "[invalid URL]".into();
    }
    let text = toml::to_string_pretty(&cfg).map_err(|_| "cannot serialize configuration")?;
    println!("Config file: {}\n\n{text}", path.display());
    Ok(())
}

pub fn run_setup(options: SetupOptions<'_>) -> Result<(), String> {
    let updates = options.updates();
    if !updates.is_empty() || options.clear_openrouter {
        save_updates(&updates, options.clear_openrouter)?;
        let mut names: Vec<&str> = updates.iter().map(|(key, _)| *key).collect();
        if options.clear_openrouter {
            names.push("openrouter_api_key (cleared)");
        }
        println!("Saved {} to {}", names.join(", "), config_path().display());
        return Ok(());
    }
    let cfg = load_config()?;
    let has = |value: &str, env_var: &str| {
        !value.is_empty() || std::env::var(env_var).is_ok_and(|item| !item.is_empty())
    };
    let status = |configured: bool| {
        if configured {
            "configured"
        } else {
            "not configured"
        }
    };
    println!("ai-summary setup\n\nLLM backend priority:");
    if has(&cfg.openrouter_api_key, "OPENROUTER_API_KEY") {
        println!(
            "  1. OpenRouter API ({}) — configured",
            cfg.openrouter_model
        );
    } else {
        println!("  1. OpenRouter API (direct) — not configured");
    }
    println!(
        "  2. Gemini API ({}) — {}",
        cfg.gemini_model,
        status(has(&cfg.gemini_api_key, "GEMINI_API_KEY"))
    );
    println!(
        "  3. Env APIs — OpenAI: {}, Groq: {}, DeepSeek: {}, NVIDIA: {} ({})",
        status(has("", "OPENAI_API_KEY")),
        status(has("", "GROQ_API_KEY")),
        status(has("", "DEEPSEEK_API_KEY")),
        status(has("", "NVIDIA_API_KEY")),
        cfg.nvidia_model,
    );
    let opencode = if crate::llm::has_opencode() {
        "installed"
    } else {
        "not found"
    };
    println!("  4. opencode CLI ({}) — {opencode}", cfg.opencode_model);
    println!("  5. Custom/local HTTP API ({})", cfg.api_url);
    println!("\nSearch providers:");
    println!(
        "  Gemini Grounding: {} | Tavily: {} | Exa: {} | Brave: {} | SearXNG: {}",
        status(has(&cfg.gemini_api_key, "GEMINI_API_KEY")),
        status(has(&cfg.tavily_api_key, "TAVILY_API_KEY")),
        status(has(&cfg.exa_api_key, "EXA_API_KEY")),
        status(has(&cfg.brave_api_key, "BRAVE_API_KEY")),
        status(has(&cfg.searxng_url, "SEARXNG_URL")),
    );
    println!("\nQuick setup examples:");
    println!("  ai-summary setup --gemini-key YOUR_KEY");
    println!("  ai-summary setup --openrouter-key YOUR_KEY");
    println!(
        "  ai-summary setup --brave-key YOUR_KEY   # or --tavily-key / --exa-key / --searxng-url"
    );
    println!("\nNo LLM? Use `ai-summary --fast <query|url>` for instant zero-LLM extraction.");
    println!("Config: {}", config_path().display());
    Ok(())
}

fn save_updates(updates: &[(&str, &str)], clear_openrouter: bool) -> Result<(), String> {
    for (name, value) in updates {
        if value.trim().is_empty() {
            return Err(format!("{name} is empty"));
        }
    }
    let path = config_path();
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => TEMPLATE.into(),
        Err(error) => return Err(format!("cannot read configuration: {}", error.kind())),
    };
    let mut table: toml::Table =
        toml::from_str(&source).map_err(|_| "invalid TOML configuration")?;
    if clear_openrouter {
        table.insert("openrouter_api_key".into(), "".into());
    }
    for (name, value) in updates {
        table.insert((*name).into(), value.trim().into());
    }
    let text = toml::to_string_pretty(&table).map_err(|_| "cannot serialize configuration")?;
    toml::from_str::<super::Config>(&text).map_err(|_| "invalid configuration values")?;
    save_config(&path, &text).map_err(write_error)
}

fn save_config(path: &Path, text: &str) -> io::Result<()> {
    crate::storage::write_atomic(path, text.as_bytes(), 0o600)
}

fn write_error(error: io::Error) -> String {
    format!("cannot save configuration: {}", error.kind())
}
