//! Convert HTML documents into compact, structure-preserving Markdown.
//! Strips navigation/boilerplate while keeping headings, lists, and code blocks.

use scraper::{node::Node, ElementRef, Html, Selector};

const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "svg", "nav", "footer", "aside", "iframe", "template", "canvas",
    "audio", "video", "form",
];

pub fn to_markdown(html: &str) -> String {
    let document = Html::parse_document(html);
    let main_selector = Selector::parse("main, article, [role='main']").expect("static selector");
    let body_selector = Selector::parse("body").expect("static selector");

    let mut best_main = String::new();
    for element in document.select(&main_selector) {
        let rendered = render_root(element);
        if rendered.len() > best_main.len() {
            best_main = rendered;
        }
    }
    if best_main.len() >= 200 {
        return best_main;
    }
    document
        .select(&body_selector)
        .next()
        .map(render_root)
        .unwrap_or_else(|| render_root(document.root_element()))
}

fn render_root(root: ElementRef<'_>) -> String {
    let mut out = String::new();
    render_element(root, &mut out, false);
    normalize_markdown(&out)
}

fn should_skip(element: ElementRef<'_>) -> bool {
    let name = element.value().name();
    if SKIP_TAGS.contains(&name) {
        return true;
    }
    if element.attr("aria-hidden") == Some("true") || element.attr("hidden").is_some() {
        return true;
    }
    matches!(
        element.attr("role"),
        Some("navigation" | "banner" | "contentinfo" | "complementary")
    )
}

fn render_element(element: ElementRef<'_>, out: &mut String, in_pre: bool) {
    if should_skip(element) {
        return;
    }
    let tag = element.value().name();
    match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = (tag.as_bytes()[1] - b'0') as usize;
            let text = inline_text(element);
            if !text.is_empty() {
                ensure_blank_line(out);
                for _ in 0..level {
                    out.push('#');
                }
                out.push(' ');
                out.push_str(&text);
                out.push_str("\n\n");
            }
        }
        "pre" => {
            let code = element.text().collect::<String>();
            let trimmed = code.trim_matches('\n');
            if !trimmed.trim().is_empty() {
                ensure_blank_line(out);
                out.push_str("```\n");
                out.push_str(trimmed);
                out.push_str("\n```\n\n");
            }
        }
        "code" if !in_pre => {
            let text = collapse_inline(&element.text().collect::<String>());
            if !text.is_empty() {
                out.push('`');
                out.push_str(&text);
                out.push('`');
            }
        }
        "li" => {
            let text = render_children_inline(element);
            if !text.is_empty() {
                ensure_newline(out);
                out.push_str("- ");
                out.push_str(&text);
                out.push('\n');
            }
        }
        "blockquote" => {
            let text = render_children_inline(element);
            if !text.is_empty() {
                ensure_blank_line(out);
                for line in text.lines() {
                    let line = line.trim();
                    if !line.is_empty() {
                        out.push_str("> ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                out.push('\n');
            }
        }
        "tr" => {
            let cell_selector = Selector::parse("th, td").expect("static selector");
            let cells: Vec<String> = element
                .select(&cell_selector)
                .map(inline_text)
                .filter(|cell| !cell.is_empty())
                .collect();
            if !cells.is_empty() {
                ensure_newline(out);
                out.push_str("| ");
                out.push_str(&cells.join(" | "));
                out.push_str(" |\n");
            }
        }
        "br" => out.push('\n'),
        "hr" => {
            ensure_blank_line(out);
            out.push_str("---\n\n");
        }
        "p" | "section" | "article" | "div" | "ul" | "ol" | "table" | "dl" | "dt" | "dd" => {
            let before = out.len();
            if matches!(tag, "p" | "ul" | "ol" | "table") {
                ensure_blank_line(out);
            }
            render_children(element, out, in_pre);
            if out.len() > before {
                if matches!(tag, "p" | "ul" | "ol" | "table") {
                    ensure_blank_line(out);
                } else {
                    ensure_newline(out);
                }
            }
        }
        _ => {
            render_children(element, out, in_pre);
        }
    }
}

fn render_children(element: ElementRef<'_>, out: &mut String, in_pre: bool) {
    for node in element.children() {
        match node.value() {
            Node::Text(text) => {
                let content = if in_pre {
                    text.to_string()
                } else {
                    collapse_inline(text)
                };
                if content.is_empty() {
                    continue;
                }
                if !in_pre
                    && !out.is_empty()
                    && !out.ends_with([' ', '\n', '`', '(', '['])
                    && !content.starts_with([' ', '.', ',', ';', ':', ')', ']', '!', '?'])
                {
                    out.push(' ');
                }
                out.push_str(&content);
            }
            Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(node) {
                    render_element(child_el, out, in_pre);
                }
            }
            _ => {}
        }
    }
}

fn render_children_inline(element: ElementRef<'_>) -> String {
    let mut buf = String::new();
    render_children(element, &mut buf, false);
    buf.trim().to_string()
}

fn inline_text(element: ElementRef<'_>) -> String {
    collapse_inline(&element.text().collect::<String>())
}

fn collapse_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

fn ensure_newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn ensure_blank_line(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn normalize_markdown(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut blank_run = 0usize;
    let mut in_fence = false;
    for line in raw.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim_start().starts_with("```") {
            in_fence = !in_fence;
            blank_run = 0;
            out.push_str(trimmed);
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push_str(trimmed);
            out.push('\n');
            continue;
        }
        let cleaned = trimmed.trim();
        if cleaned.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            out.push_str(cleaned);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_headings_lists_and_code_blocks_while_stripping_nav() {
        let html = r#"
            <html><body>
                <nav><a href="/">Home</a><a href="/docs">Docs</a></nav>
                <main>
                    <h1>HTTP Retries</h1>
                    <p>Use exponential backoff with <code>Retry-After</code> headers.</p>
                    <pre><code>let delay = base * 2u64.pow(attempt);</code></pre>
                    <ul><li>Idempotent GET is safe</li><li>Check status 429</li></ul>
                </main>
                <footer>Copyright 2026</footer>
            </body></html>
        "#;
        let md = to_markdown(html);
        assert!(md.contains("# HTTP Retries"));
        assert!(md.contains("`Retry-After`"));
        assert!(md.contains("```\nlet delay = base * 2u64.pow(attempt);\n```"));
        assert!(md.contains("- Idempotent GET is safe"));
        assert!(!md.contains("Copyright 2026"));
        assert!(!md.contains("Home"));
    }
}
