//! Agentic search API adapters: Tavily, Exa, and self-hosted SearXNG.
//! Keeps credentials in headers and refuses HTTP redirects on authenticated calls.

use crate::types::{error_detail, SearchResult};
use reqwest::Url;
use serde_json::{json, Value};
use std::{collections::HashSet, time::Duration};

pub(crate) fn search_tavily(
    query: &str,
    num: usize,
    key: &str,
) -> Result<Vec<SearchResult>, String> {
    let response = crate::credential_client()?
        .post("https://api.tavily.com/search")
        .bearer_auth(key)
        .json(&json!({
            "query": query,
            "max_results": num.clamp(1, 20),
            "search_depth": "basic",
            "include_answer": false
        }))
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|error| format!("request failed: {}", error.without_url()))?;
    let status = response.status();
    let bytes = crate::read_limit(response, 1024 * 1024)?;
    let body = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", error_detail(&body, key)));
    }
    let value: Value =
        serde_json::from_str(&body).map_err(|error| format!("invalid JSON response: {error}"))?;
    let results = parse_tavily_value(&value, num);
    if results.is_empty() {
        return Err("response contained no web results".into());
    }
    Ok(results)
}

pub(crate) fn search_exa(query: &str, num: usize, key: &str) -> Result<Vec<SearchResult>, String> {
    let response = crate::credential_client()?
        .post("https://api.exa.ai/search")
        .header("x-api-key", key)
        .json(&json!({
            "query": query,
            "numResults": num.clamp(1, 20),
            "type": "auto",
            "contents": {
                "highlights": { "maxCharacters": 800 }
            }
        }))
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|error| format!("request failed: {}", error.without_url()))?;
    let status = response.status();
    let bytes = crate::read_limit(response, 1024 * 1024)?;
    let body = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", error_detail(&body, key)));
    }
    let value: Value =
        serde_json::from_str(&body).map_err(|error| format!("invalid JSON response: {error}"))?;
    let results = parse_exa_value(&value, num);
    if results.is_empty() {
        return Err("response contained no web results".into());
    }
    Ok(results)
}

pub(crate) fn search_searxng(
    base_url: &str,
    query: &str,
    num: usize,
) -> Result<Vec<SearchResult>, String> {
    let mut url = crate::fetch::http::validate_url(base_url)
        .map_err(|_| "invalid SEARXNG_URL".to_string())?;
    let base_path = url.path().trim_end_matches('/');
    let search_path = if base_path.ends_with("/search") {
        base_path.to_owned()
    } else {
        format!("{base_path}/search")
    };
    url.set_path(&search_path);
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("format", "json");
    let response = crate::credential_client()?
        .get(url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|error| format!("request failed: {}", error.without_url()))?;
    let status = response.status();
    let bytes = crate::read_limit(response, 1024 * 1024)?;
    let body = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", error_detail(&body, "")));
    }
    let value: Value =
        serde_json::from_str(&body).map_err(|error| format!("invalid JSON response: {error}"))?;
    let results = parse_searxng_value(&value, num);
    if results.is_empty() {
        return Err("response contained no web results".into());
    }
    Ok(results)
}

pub(crate) fn parse_tavily_value(value: &Value, limit: usize) -> Vec<SearchResult> {
    collect_results(value.get("results"), limit, |item| {
        item.get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    })
}

pub(crate) fn parse_exa_value(value: &Value, limit: usize) -> Vec<SearchResult> {
    collect_results(value.get("results"), limit, |item| {
        if let Some(highlights) = item.get("highlights").and_then(Value::as_array) {
            let joined = highlights
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            if !joined.trim().is_empty() {
                return joined;
            }
        }
        item.get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(800)
            .collect()
    })
}

pub(crate) fn parse_searxng_value(value: &Value, limit: usize) -> Vec<SearchResult> {
    collect_results(value.get("results"), limit, |item| {
        item.get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    })
}

fn collect_results(
    array: Option<&Value>,
    limit: usize,
    snippet_of: impl Fn(&Value) -> String,
) -> Vec<SearchResult> {
    let Some(items) = array.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.to_string();
            if Url::parse(&url).is_err()
                || crate::fetch::http::validate_url(&url).is_err()
                || !seen.insert(url.clone())
            {
                return None;
            }
            Some(SearchResult {
                url,
                title: item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                snippet: snippet_of(item),
            })
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tavily_results_and_filters_non_http() {
        let value = json!({
            "results": [
                {"url": "https://docs.rs/reqwest", "title": "reqwest", "content": "Async HTTP client"},
                {"url": "file:///etc/passwd", "title": "bad", "content": "skip"},
                {"url": "https://docs.rs/reqwest", "title": "dup", "content": "dup"}
            ]
        });
        let results = parse_tavily_value(&value, 5);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].url, "https://docs.rs/reqwest");
        assert_eq!(results[0].snippet, "Async HTTP client");
    }

    #[test]
    fn parses_exa_highlights_and_text_fallback() {
        let value = json!({
            "results": [
                {"url": "https://alpha.example/", "title": "Alpha", "highlights": ["First fact.", "Second fact."]},
                {"url": "https://beta.example/", "title": "Beta", "text": "Fallback body text"}
            ]
        });
        let results = parse_exa_value(&value, 5);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].snippet, "First fact. Second fact.");
        assert_eq!(results[1].snippet, "Fallback body text");
    }

    #[test]
    fn parses_searxng_json_results() {
        let value = json!({
            "results": [
                {"url": "https://rust-lang.org/", "title": "Rust", "content": "Systems programming"}
            ]
        });
        let results = parse_searxng_value(&value, 3);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Rust");
    }
}
