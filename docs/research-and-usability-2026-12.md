# Open-Source & Industry Research + Usability Overhaul Plan (Dec 2026)

## 1. Executive Summary

We audited `ai-summary` v3.1.0 against the latest 2025–2026 open-source tooling and industry benchmarks for AI coding agent web retrieval and context compression.

**Core finding:** `ai-summary` v3.1.0 is architecturally clean and well-tested on synthetic fixtures, but its **real-world usability is severely impaired** by five structural issues:

1. **Zero-config and single-key setups fail out of the box** — `GEMINI_API_KEY` (our #1 recommended key) is never wired into `llm_summarize()`, standard env keys (`OPENAI_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`) are ignored, `chat_template_kwargs` breaks strict OpenAI-compatible APIs with HTTP 400, and there is no fast no-LLM extractive mode.
2. **Search reliability collapses on DuckDuckGo CAPTCHA** — `search_web()` scrapes DDG *before* using a configured Brave API key, `--deep` fires 3 concurrent DDG scrapes that trip `anomaly-modal`, and modern agentic search APIs (Tavily, Exa, SearXNG) are unsupported.
3. **Web extraction lags 2026 standards** — HTTP requests do not negotiate Cloudflare's `Accept: text/markdown` ("Markdown for Agents"), reject JSON/XML/RSS/Markdown feeds, and collapse HTML into a flat single-line wall of text when `defuddle` isn't installed.
4. **Prompt-guided fetch & CJK passage selection are broken** — `fetch -p "<question>"` ignores the prompt during page slicing (always taking the first 4,000 chars), and `passage.rs` filters out words `< 4` bytes, breaking CJK queries and short technical terms (`api`, `tcp`, `tls`, `jwt`, `sql`, `mcp`).
5. **CLI & onboarding friction** — Running `ai-summary https://...` triggers a web search instead of a fetch; `setup` only supports `--openrouter-key`; `doctor` omits actionable fixes and newly supported providers.

---

## 2. Latest Open-Source Projects & Industry Research (2025–2026)

### 2.1 Edge-Native Markdown & Web Extraction
- **Cloudflare "Markdown for Agents" (`Accept: text/markdown`)**: Cloudflare-proxied sites and modern doc platforms (Cloudflare Docs, Anthropic, Stripe, Mintlify, Fumadocs, Vercel) dynamically serve clean Markdown (`Content-Type: text/markdown`, `x-markdown-tokens`) when clients send `Accept: text/markdown`. This eliminates HTML transfer overhead and DOM extraction noise entirely.
- **Open-source extractors**:
  - **Firecrawl** / **Crawl4AI**: Industry leaders for JS rendering and "fit markdown" (stripping nav/footer boilerplate while preserving headings, tables, and fenced code blocks).
  - **Defuddle / `defuddle-rs`**: Clean main-content extraction tailored for knowledge bases and AI agents.
  - **Rust HTML→Markdown ecosystem**: `htmd`, `html2markdown`, `fast_html2md`, `dom_smoothie` show that preserving structural Markdown (headings, lists, code blocks) yields dramatically higher downstream accuracy than flat text stripping.

### 2.2 Agentic Search APIs vs. Anti-Bot Scraping
- **2025–2026 Agentic Search Benchmarks** (AIMultiple, Openbenchmarks, BrowseComp):
  - **Exa** (neural/semantic index) and **Parallel** lead hard multi-hop retrieval.
  - **Tavily** bundles clean, LLM-ready snippets/content for high-volume agent loops.
  - **Brave Search API** leads cost-to-accuracy ($5/1k queries) with an independent 30B+ page index.
  - **Self-hosted SearXNG** provides zero-key local/team metasearch without vendor lock-in.
- **Anti-bot reality**: Over 50% of web traffic is automated; raw HTML SERP scraping (like `html.duckduckgo.com`) routinely trips CAPTCHAs (`anomaly-modal`) and HTTP 403s, especially under concurrent burst queries. Scraping must be a *last-resort fallback*, never prioritized ahead of configured APIs.

### 2.3 Token Compression Benchmarks & The "Extra Turn" Trap
Independent 2026 benchmarks evaluating CLI token-compression proxies (**RTK / `rtk-ai/rtk`**, **Context-Mode**, **Squeez**, **Headroom**):
- **JetBrains SkillsBench (July 2026)**: RTK reduced individual shell outputs but net session cost was **+7.6% higher** at low effort and **±0%** at high effort.
- **TokenTrial (Nov 2026)** & **Quesma Terminal-Bench 2.1**: Over-aggressive compression or tool friction increased cost per solved task by **+36% to +49%**.
- **Root cause**: Modern coding agents rely heavily on **Prompt Caching**. Any failure, missing detail, or retry loop adds extra conversational turns that re-read the entire cached prompt prefix—wiping out local token savings.
- **Lesson for `ai-summary`**: **First-try reliability, speed, and lossless preservation of code/identifiers matter far more than squeezing an extra 5% compression ratio.**

### 2.4 Extractive vs. Abstractive Compression & Anthropic Dynamic Filtering
- **Anthropic Dynamic Filtering (`web_fetch_20260318` / `web_search_20260209`)**: Filtering pages *before* injecting into context reduced input tokens by ~24% while improving task accuracy.
- **Extractive vs. Abstractive Research** (EXIT, BM25 structural markdown pruning, Contextual Retrieval):
  - For coding agents, **extractive compression beats abstractive LLM summarization** on latency (milliseconds vs. 10–30s), cost ($0), and fidelity (never hallucinates function names, flags, or error codes).
  - Structural Markdown chunking (preserving `#` headings and fenced code blocks) + lexical scoring (BM25 / term density) is the gold standard for technical documentation and code.

### 2.5 Agent-Friendly CLI Design (2026 "Two-Loop Pattern")
- **CLI vs. MCP**: CLIs win for local/high-frequency agent tools (zero ambient schema token tax in the system prompt).
- **Best practices**:
  - `stdout` is a strict API; `stderr` is diagnostics.
  - Never hang interactively; fail fast with actionable `next_steps`.
  - Support deterministic, bounded, low-latency modes (`--fast` / `--max-chars`) so agents never get stuck waiting 30–60s on slow sub-LLMs.

---

## 3. Root-Cause Audit of `ai-summary` v3.1.0

| # | Area | Current Behavior in v3.1.0 | Usability Impact |
|---|------|---------------------------|------------------|
| 1 | `src/llm/mod.rs` | `Backend::plan()` ignores `gemini_api_key` and standard env keys (`OPENAI_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`). | Users with `GEMINI_API_KEY` fail on `fetch`/`sum`/`github`/`repo` with `connection refused 127.0.0.1:8000`. |
| 2 | `src/llm/http.rs` | Hardcodes `"chat_template_kwargs": {"enable_thinking": false}` on every OpenAI-compatible request. | Strict APIs (Groq, OpenAI, proxies) reject with HTTP 400. |
| 3 | `src/search.rs` & `src/search/deep.rs` | Always hits DDG HTML scrape before Brave; `--deep` launches 3 parallel DDG requests; no Tavily/Exa/SearXNG. | Frequent `anomaly-modal` CAPTCHA failures; slow failover even when paid APIs are configured. |
| 4 | `src/fetch/http.rs` | Does not send `Accept: text/markdown`; rejects JSON/XML/RSS/Markdown extensions. | Misses Cloudflare Markdown for Agents; fails on API specs, `llms.txt`, and feeds. |
| 5 | `src/fetch_utils.rs` | Built-in fallback strips HTML and collapses all newlines into spaces. | Destroys code blocks, headings, lists, and readability when `defuddle` isn't installed. |
| 6 | `src/commands/fetch.rs` & `src/fetch/passage.rs` | `fetch -p` does not pass prompt to passage selection; `passage.rs` drops words `< 4` bytes and grabs only 1 window. | Long docs only return top nav/intro; CJK queries and short tech terms (`api`, `tls`, `sql`) fail to match. |
| 7 | `src/cli.rs` | Bare URL `ai-summary https://...` routes to `search` instead of `fetch`; no `--fast` extractive mode; no `--max-chars` on `fetch`. | Counter-intuitive CLI; impossible to get instant sub-second focused extraction without an LLM. |
| 8 | `src/config/commands.rs` & `src/doctor.rs` | `setup` only configures `--openrouter-key`; `doctor` omits Gemini/Tavily/Exa/SearXNG/env LLM status and actionable remediation. | High onboarding friction; users don't know why commands fail or how to fix them. |

---

## 4. Iteration Roadmap (v3.2 Usability & Reliability Overhaul)

### Phase 1 (Implementing Now — High-Impact Core Fixes)
1. **Modern Markdown-First Fetch & Structured HTML Fallback**:
   - Negotiate `Accept: text/markdown, text/html;q=0.9, ...` (Cloudflare Markdown for Agents).
   - Recognize `text/markdown`, `application/json`, `application/xml`, RSS/Atom, `.md`, `.json`, `.yaml`, `.toml`.
   - Replace flat single-line HTML stripping with a clean, zero-dependency structure-preserving HTML-to-Markdown extractor (removes `script`/`style`/`nav`/`footer`/`aside`/`svg`/`noscript`; preserves headings, paragraphs, lists, links, and fenced code blocks).
2. **Fast Extractive Mode (`--fast`) + CJK/Tech-Aware Structural Passage Selection**:
   - Wire `fetch -p "<prompt>"` into query-focused extraction.
   - Upgrade `passage.rs` to score structural blocks (sections/paragraphs) with CJK bigrams + 2-char technical token support, selecting the highest-relevance passages in original document order while preserving headings.
   - Add global `--fast` flag (instant, zero-LLM, deterministic extractive compression for `search`, `fetch`, `sum`, `github`, `repo`, `crawl`).
   - Add `--max-chars` flag for `fetch` and cache multi-URL fetches.
3. **Reliable LLM Routing & Compatibility Fixes**:
   - Only send `chat_template_kwargs` to loopback/oMLX endpoints.
   - Add `Gemini` (`GEMINI_API_KEY`) and standard env-var OpenAI-compatible backends (`OPENAI_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`) to `Backend::plan()` while preserving strict origin isolation.
   - Emit actionable remediation hints when summary backends are unconfigured/unreachable.
4. **Reliable Agentic Search Chain**:
   - Add **Tavily** (`TAVILY_API_KEY`), **Exa** (`EXA_API_KEY`), and **SearXNG** (`SEARXNG_URL`) search providers.
   - Prioritize configured API search providers (Tavily / Exa / Brave / SearXNG) *before* scraping DuckDuckGo HTML.
   - Avoid parallel DDG burst storms in `--deep` mode (prefer configured API providers; serialize DDG lookups when DDG-only).
5. **Ergonomic CLI, `setup`, and `doctor`**:
   - Auto-route bare `http://` / `https://` arguments (`ai-summary https://...`) to `fetch`!
   - Expand `ai-summary setup` to configure `--gemini-key`, `--brave-key`, `--tavily-key`, `--exa-key`, `--searxng-url`, `--openrouter-key`, `--api-url`, `--api-key`, `--model`.
   - Upgrade `ai-summary doctor` to inspect all search & LLM providers (including local Ollama/LM Studio hints) and print actionable next steps.

### Phase 2 (Follow-up)
- Live benchmark suite comparing v3.1 vs v3.2 across latency, first-try success rate, CJK/English retrieval accuracy, and token efficiency.
- Optional MCP server mode (`ai-summary mcp`) exposing lean `search` + `fetch` tools for non-shell agent environments.
- Streamed/progressive local index (inspired by Context-Mode) for large multi-page research sessions.
