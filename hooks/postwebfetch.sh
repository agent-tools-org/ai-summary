#!/bin/bash
# Lightweight non-blocking PostToolUse guidance for WebFetch (once per session).
# Never blocks or adds an extra agent turn; suggests zero-LLM `ai-summary --fast`.

command -v jq >/dev/null 2>&1 && command -v ai-summary >/dev/null 2>&1 || exit 0
input=$(cat)
session=$(printf '%s' "$input" | jq -r '.session_id // empty')
value=$(printf '%s' "$input" | jq -r '.tool_input.url // empty')
[[ "$session" =~ ^[[:alnum:]_-]{1,128}$ ]] && [ -n "$value" ] || exit 0

umask 077
state="$HOME/.ai-summary/hook-sessions"
mkdir -p "$state" || exit 0
(set -C; : > "$state/$session.webfetch") 2>/dev/null || exit 0

jq -n '{hookSpecificOutput: {
  hookEventName: "PostToolUse",
  additionalContext: "Tip: For faster Markdown extraction with fewer tokens, use `ai-summary --fast <url> -p \"<question>\"` (zero-LLM, sub-second) or `ai-summary <url> -p \"<question>\"` via Bash."
}}'
