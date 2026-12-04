//! Select relevant passages and extractive summaries using structural BM25-style scoring.
//! Supports ASCII/Unicode technical terms (>=2 chars) and CJK characters/bigrams,
//! while keeping fenced code blocks and section headings intact.

use std::collections::{HashMap, HashSet};

const STOPWORDS: &[&str] = &[
    "about", "after", "again", "also", "and", "any", "are", "been", "before", "between", "both",
    "but", "can", "could", "did", "does", "doing", "down", "during", "each", "for", "from", "had",
    "has", "have", "her", "here", "him", "his", "how", "into", "its", "just", "more", "most",
    "not", "now", "off", "once", "only", "other", "our", "out", "over", "own", "same", "she",
    "should", "some", "such", "than", "that", "the", "their", "them", "then", "there", "these",
    "they", "this", "those", "through", "too", "under", "until", "very", "was", "were", "what",
    "when", "where", "which", "while", "who", "whom", "why", "will", "with", "would", "you",
    "your",
];

/// Extract the highest-relevance structural sections for `query` within `max_chars`.
/// Returns `(extracted_text, truncated)`.
pub(crate) fn extract_focused(text: &str, query: &str, max_chars: usize) -> (String, bool) {
    let trimmed = text.trim();
    if trimmed.is_empty() || max_chars == 0 {
        return (String::new(), false);
    }
    if trimmed.chars().count() <= max_chars {
        return (trimmed.to_owned(), false);
    }
    let terms = query_terms(query);
    if terms.is_empty() {
        return (truncate_clean(trimmed, max_chars), true);
    }

    let blocks = split_blocks(trimmed);
    if blocks.len() <= 2 {
        return window_extract(trimmed, &terms, max_chars);
    }

    // Compute inverse document frequency across blocks.
    let doc_count = blocks.len() as f64;
    let mut df: HashMap<String, usize> = HashMap::new();
    let block_terms: Vec<HashMap<String, usize>> = blocks
        .iter()
        .map(|block| {
            let counts = term_counts(&block.text);
            for term in counts.keys() {
                if terms.contains(term) {
                    *df.entry(term.clone()).or_insert(0) += 1;
                }
            }
            counts
        })
        .collect();

    let avg_len = (blocks.iter().map(|b| b.text.len()).sum::<usize>() as f64 / doc_count).max(1.0);
    let mut scored: Vec<(usize, f64)> = blocks
        .iter()
        .enumerate()
        .map(|(idx, block)| {
            let counts = &block_terms[idx];
            let mut score = 0.0;
            let mut distinct = 0usize;
            let len_norm = 1.0 - 0.5 + 0.5 * (block.text.len() as f64 / avg_len);
            for term in &terms {
                if let Some(&tf) = counts.get(term) {
                    distinct += 1;
                    let doc_freq = *df.get(term).unwrap_or(&1) as f64;
                    let idf = ((doc_count - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
                    let tf_f = tf as f64;
                    let bm25 = idf * (tf_f * 2.2) / (tf_f + 1.2 * len_norm);
                    score += bm25;
                }
            }
            if block.is_heading && distinct > 0 {
                score *= 1.35;
            }
            if distinct >= 2 {
                score += (distinct as f64) * 0.75;
            }
            (idx, score)
        })
        .collect();

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let has_match = scored.first().is_some_and(|(_, score)| *score > 0.0);
    if !has_match {
        return (truncate_clean(trimmed, max_chars), true);
    }

    let mut chosen = vec![false; blocks.len()];
    let mut used_chars = 0usize;
    for (idx, score) in scored {
        if score <= 0.0 {
            break;
        }
        let heading_idx = blocks[idx].heading_index;
        let heading_cost = heading_idx
            .filter(|&h| !chosen[h])
            .map_or(0, |h| blocks[h].text.chars().count() + 2);
        let block_chars = blocks[idx].text.chars().count();
        let needed = block_chars + heading_cost + usize::from(used_chars > 0) * 2;
        if used_chars + needed <= max_chars {
            if let Some(h) = heading_idx {
                if !chosen[h] {
                    chosen[h] = true;
                    used_chars += blocks[h].text.chars().count() + 2;
                }
            }
            chosen[idx] = true;
            used_chars += block_chars + 2;
        } else if used_chars == 0 {
            // Single best block exceeds max_chars; extract best window inside it.
            let (slice, _) = window_extract(&blocks[idx].text, &terms, max_chars);
            return (slice, true);
        }
    }

    let mut result = String::new();
    let mut prev_included = true;
    for (idx, block) in blocks.iter().enumerate() {
        if !chosen[idx] {
            prev_included = false;
            continue;
        }
        if !result.is_empty() {
            if !prev_included && !block.is_heading {
                result.push_str("\n\n...\n\n");
            } else {
                result.push_str("\n\n");
            }
        }
        result.push_str(&block.text);
        prev_included = true;
    }
    if result.trim().is_empty() {
        return (balance_fences(&truncate_clean(trimmed, max_chars)), true);
    }
    (balance_fences(&truncate_clean(&result, max_chars)), true)
}

fn balance_fences(text: &str) -> String {
    let mut cleaned = text.trim().to_owned();
    // Strip a dangling lone opening fence line left at the very start of an excerpt.
    if let Some(first_nl) = cleaned.find('\n') {
        let first = cleaned[..first_nl].trim();
        let rest = &cleaned[first_nl + 1..];
        let total_fences = cleaned
            .lines()
            .filter(|line| line.trim_start().starts_with("```"))
            .count();
        if first.starts_with("```") && total_fences % 2 == 1 {
            cleaned = rest.trim_start().to_owned();
        }
    }
    let fence_count = cleaned
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    if fence_count % 2 == 1 {
        cleaned.push_str("\n```");
    }
    cleaned
}

/// Produce an instant, deterministic extractive summary for `--fast` mode.
pub(crate) fn extractive_summary(prompt: &str, content: &str, max_chars: usize) -> String {
    let budget = max_chars.clamp(400, 16_000);
    let (extracted, _) = extract_focused(content, prompt, budget);
    extracted
}

struct Block {
    text: String,
    is_heading: bool,
    heading_index: Option<usize>,
}

fn split_blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut in_fence = false;
    let mut current_heading: Option<usize> = None;

    let flush =
        |blocks: &mut Vec<Block>, current: &mut String, current_heading: &mut Option<usize>| {
            let trimmed = current.trim();
            if trimmed.is_empty() {
                current.clear();
                return;
            }
            let is_heading = trimmed.starts_with('#') && !trimmed.contains('\n');
            let idx = blocks.len();
            blocks.push(Block {
                text: trimmed.to_owned(),
                is_heading,
                heading_index: if is_heading { None } else { *current_heading },
            });
            if is_heading {
                *current_heading = Some(idx);
            }
            current.clear();
        };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
            continue;
        }
        if in_fence {
            current.push('\n');
            current.push_str(line);
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut blocks, &mut current, &mut current_heading);
            continue;
        }
        if trimmed.starts_with('#') {
            flush(&mut blocks, &mut current, &mut current_heading);
            current.push_str(trimmed);
            flush(&mut blocks, &mut current, &mut current_heading);
            continue;
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
    }
    flush(&mut blocks, &mut current, &mut current_heading);
    blocks
}

fn window_extract(text: &str, terms: &HashSet<String>, max_chars: usize) -> (String, bool) {
    let window = (max_chars / 3).clamp(300, 1200);
    let mut best = (0usize, 0usize);
    let step = (window / 2).max(120);
    let mut offset = 0usize;
    while offset < text.len() {
        let begin = crate::text::prefix(text, offset).len();
        let snippet = crate::text::prefix(&text[begin..], window);
        let counts = term_counts(snippet);
        let distinct = terms
            .iter()
            .filter(|term| counts.contains_key(*term))
            .count();
        let hits: usize = terms
            .iter()
            .filter_map(|term| counts.get(term))
            .sum::<usize>()
            .min(12);
        let score = distinct * 10 + hits;
        if distinct >= 1 && score > best.0 {
            best = (score, begin);
        }
        offset += step;
    }
    if best.0 == 0 {
        return (truncate_clean(text, max_chars), true);
    }
    let nearby = best.1.saturating_sub(window / 3);
    let boundary = crate::text::prefix(text, nearby).len();
    let start = text[..boundary]
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(idx, ch)| idx + ch.len_utf8());
    (truncate_clean(&text[start..], max_chars), true)
}

fn truncate_clean(text: &str, max_chars: usize) -> String {
    let end = text
        .char_indices()
        .nth(max_chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    if end == text.len() {
        return text.to_owned();
    }
    let slice = &text[..end];
    if let Some(pos) = slice.rfind('\n') {
        if pos > end / 2 {
            return slice[..pos].trim_end().to_owned();
        }
    }
    if let Some(pos) = slice.rfind(' ') {
        if pos > end * 2 / 3 {
            return slice[..pos].trim_end().to_owned();
        }
    }
    slice.to_owned()
}

fn query_terms(query: &str) -> HashSet<String> {
    tokenize(query)
        .into_iter()
        .filter(|term| !STOPWORDS.contains(&term.as_str()))
        .take(48)
        .collect()
}

fn term_counts(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for term in tokenize(text) {
        *counts.entry(term).or_insert(0) += 1;
    }
    counts
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut latin = String::new();
    let mut cjk_run: Vec<char> = Vec::new();

    let flush_latin = |latin: &mut String, tokens: &mut Vec<String>| {
        if latin.chars().count() >= 2 {
            tokens.push(latin.to_lowercase());
        }
        latin.clear();
    };
    let flush_cjk = |run: &mut Vec<char>, tokens: &mut Vec<String>| {
        if run.len() == 1 {
            tokens.push(run[0].to_string());
        } else if run.len() >= 2 {
            for pair in run.windows(2) {
                let mut bigram = String::with_capacity(6);
                bigram.push(pair[0]);
                bigram.push(pair[1]);
                tokens.push(bigram);
            }
        }
        run.clear();
    };

    for ch in text.chars() {
        if is_cjk(ch) {
            flush_latin(&mut latin, &mut tokens);
            cjk_run.push(ch);
        } else if ch.is_alphanumeric() || ch == '_' {
            flush_cjk(&mut cjk_run, &mut tokens);
            latin.push(ch);
        } else {
            flush_latin(&mut latin, &mut tokens);
            flush_cjk(&mut cjk_run, &mut tokens);
        }
    }
    flush_latin(&mut latin, &mut tokens);
    flush_cjk(&mut cjk_run, &mut tokens);
    tokens
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_relevant_passage_after_the_default_prefix() {
        let text = format!(
            "{}A client can automatically retry an idempotent request. {}",
            " unrelated document text é ".repeat(450),
            "generic appendix. ".repeat(300)
        );
        let (focused, truncated) = extract_focused(
            &text,
            "When can a client automatically retry an idempotent request?",
            1200,
        );
        assert!(truncated);
        assert!(focused.contains("automatically retry an idempotent request"));
    }

    #[test]
    fn matches_cjk_and_short_technical_terms_and_preserves_headings() {
        let filler =
            "# Intro\n\nThis is general background text about software systems.\n\n".repeat(40);
        let doc = format!(
            "{filler}# TLS & JWT 配置指南\n\n使用 TLS 1.3 和 JWT 令牌进行双向认证，避免明文传输 API 密钥。\n\n```toml\nmin_tls = \"1.3\"\n```\n\n# Appendix\n\nUnrelated footer notes."
        );
        let (focused, truncated) = extract_focused(&doc, "JWT TLS 配置", 600);
        assert!(truncated);
        assert!(focused.contains("TLS & JWT 配置指南"));
        assert!(focused.contains("使用 TLS 1.3 和 JWT 令牌进行双向认证"));
    }
}
