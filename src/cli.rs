//! Define CLI options and parse the default search command.
//! Exports Cli, Commands, and parse().

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "ai-summary",
    version,
    about = "Web search & summarization with local LLM. Save tokens, search smarter.",
    long_about = "Search the web, fetch pages, or pipe text — summarize with an LLM or fast local extraction.\n\n\
        Examples:\n  \
        ai-summary what is Rust                  Search + summarize\n  \
        ai-summary https://docs.rs/reqwest       Fetch URL + summarize (auto-routed)\n  \
        ai-summary fetch <urls> -p <q>           Fetch URLs + summarize\n  \
        ai-summary --fast fetch <url> -p <q>     Instant no-LLM focused extraction\n  \
        echo text | ai-summary sum <prompt>      Summarize stdin\n  \
        ai-summary github owner/repo -p <q>      Read GitHub code\n\n\
        Designed for Claude Code and AI coding agents to reduce token consumption."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
    /// Search multiple angles, read and cross-check up to ten source pages
    #[arg(long, global = true)]
    pub deep: bool,
    /// Skip summarization, return raw acquired content
    #[arg(long, global = true)]
    pub raw: bool,
    /// Fast no-LLM extractive compression (sub-second, zero API cost, preserves code)
    #[arg(long, visible_alias = "extract", global = true)]
    pub fast: bool,
    #[arg(long, global = true)]
    pub cf: bool,
    #[arg(long, global = true)]
    pub browser: bool,
    #[arg(long, env = "AI_SUMMARY_API_URL", global = true)]
    pub api_url: Option<String>,
    #[arg(
        long,
        env = "AI_SUMMARY_API_KEY",
        hide_env_values = true,
        global = true
    )]
    pub api_key: Option<String>,
    #[arg(long, env = "AI_SUMMARY_MODEL", global = true)]
    pub model: Option<String>,
    /// Bypass summary cache
    #[arg(long, global = true)]
    pub no_cache: bool,
    /// Output structured JSON metadata
    #[arg(long, global = true)]
    pub metadata: bool,
    #[arg(long, global = true)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Search the web and summarize results
    #[command(visible_alias = "s")]
    Search {
        query: Vec<String>,
    },
    #[command(visible_alias = "sum")]
    Summarize {
        prompt: Vec<String>,
    },
    Fetch {
        urls: Vec<String>,
        #[arg(short, long)]
        prompt: Option<String>,
        /// Maximum extracted characters per page (overrides config max_page_chars)
        #[arg(short = 'm', long)]
        max_chars: Option<usize>,
    },
    Compress {
        #[arg(short, long, default_value = "4000")]
        max_chars: usize,
        #[arg(short, long)]
        source: Option<String>,
    },
    /// Run a command, compress large passing test output, preserve exit code.
    /// Used by PreToolUse hook to rewrite test commands.
    Wrap {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    Stats,
    ResetStats,
    /// Report tools and summary route readiness without generating content
    Doctor {
        /// Check the configured OpenRouter key with a read-only request
        #[arg(long)]
        check_hosted: bool,
    },
    /// Clear the summary cache
    ResetCache,
    Config,
    /// Benchmark fetch + summarization on a set of test URLs.
    Bench,
    Crawl {
        url: String,
        #[arg(short, long)]
        prompt: Option<String>,
        #[arg(short, long, default_value = "10")]
        limit: u32,
        #[arg(short, long, default_value = "2")]
        depth: u32,
    },
    /// Search GitHub code or read files from repos via gh CLI.
    Github {
        /// Search query, or owner/repo[/path]
        #[arg(num_args = 1..)]
        args: Vec<String>,
        /// Restrict search to a specific repo (owner/repo)
        #[arg(short, long)]
        repo: Option<String>,
        /// Filter by programming language
        #[arg(short, long)]
        language: Option<String>,
        /// Question to answer about the code
        #[arg(short, long)]
        prompt: Option<String>,
    },
    /// Pack a remote GitHub repo with repomix and summarize it.
    Repo {
        /// GitHub URL or owner/repo shorthand
        repo: String,
        #[arg(short, long)]
        prompt: Option<String>,
        /// Glob patterns for repomix --include (e.g. "src/**/*.rs,*.toml")
        #[arg(short = 'I', long)]
        include: Option<String>,
    },
    #[command(about = "Install Claude Code integration (prompt + non-blocking hooks)")]
    Init {
        #[arg(long)]
        uninstall: bool,
        /// Also install repomix globally (npm install -g repomix)
        #[arg(long)]
        with_repomix: bool,
        /// Intercept WebFetch with zero-LLM `ai-summary --fast` inline extraction (falls back silently on error)
        #[arg(long)]
        fast_intercept: bool,
    },
    #[command(
        about = "Configure LLM and search backends (Gemini, OpenRouter, Brave, Tavily, Exa, etc.)"
    )]
    Setup {
        /// Set OpenRouter API key for direct API calls (no subprocess overhead)
        #[arg(long)]
        openrouter_key: Option<String>,
        /// Clear saved OpenRouter API key from config
        #[arg(long)]
        clear_openrouter: bool,
        /// Set Gemini API key (used for both Google Search grounding and summarization)
        #[arg(long)]
        gemini_key: Option<String>,
        /// Save Gemini model ID (default: gemini-3.5-flash-lite)
        #[arg(long)]
        gemini_model: Option<String>,
        /// Set Brave Search API key
        #[arg(long)]
        brave_key: Option<String>,
        /// Set Tavily Search API key
        #[arg(long)]
        tavily_key: Option<String>,
        /// Set Exa Search API key
        #[arg(long)]
        exa_key: Option<String>,
        /// Set self-hosted SearXNG base URL (e.g. http://127.0.0.1:8888)
        #[arg(long)]
        searxng_url: Option<String>,
        /// Save opencode CLI model ID (e.g. opencode-go/qwen3.8-flash or opencode/nemotron-3.5-lightning-free)
        #[arg(long)]
        opencode_model: Option<String>,
        /// Save NVIDIA NIM model ID (used when NVIDIA_API_KEY is set)
        #[arg(long)]
        nvidia_model: Option<String>,
        /// Save default OpenAI-compatible summary API URL
        #[arg(long)]
        set_api_url: Option<String>,
        /// Save default OpenAI-compatible summary API key
        #[arg(long)]
        set_api_key: Option<String>,
        /// Save default OpenAI-compatible summary model
        #[arg(long)]
        set_model: Option<String>,
    },
}

pub fn parse() -> Cli {
    match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) if error.kind() == clap::error::ErrorKind::InvalidSubcommand => {
            let mut args: Vec<std::ffi::OsString> = std::env::args_os().collect();
            let executable = if args.is_empty() {
                "ai-summary".into()
            } else {
                args.remove(0)
            };
            let fallback = if first_positional_is_url(&args) {
                "fetch"
            } else {
                "search"
            };
            Cli::try_parse_from([executable, fallback.into()].into_iter().chain(args))
                .unwrap_or_else(|_| error.exit())
        }
        Err(error) => error.exit(),
    }
}

fn first_positional_is_url(args: &[std::ffi::OsString]) -> bool {
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        let Some(text) = arg.to_str() else {
            return false;
        };
        if matches!(
            text,
            "--api-url" | "--api-key" | "--model" | "-p" | "--prompt" | "-m" | "--max-chars"
        ) {
            skip_next = true;
            continue;
        }
        if text.starts_with('-') {
            continue;
        }
        return text.starts_with("http://") || text.starts_with("https://");
    }
    false
}
