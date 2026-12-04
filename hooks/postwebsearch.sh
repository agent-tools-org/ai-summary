#!/bin/bash
# Lightweight non-blocking PostToolUse guidance for WebSearch (once per session).
# Never blocks or adds an extra agent turn; suggests `ai-summary` via Bash.

command -v jq >/dev/null 2>&1 && command -v ai-summary >/dev/null 2>&1 || exit 0
input=$(cat)
session=$(printf '%s' "$input" | jq -r '.session_id // empty')
value=$(printf '%s' "$input" | jq -r '.tool_input.query // empty')
[[ "$session" =~ ^[[:alnum:]_-]{1,128}$ ]] && [ -n "$value" ] || exit 0

umask 077
state="$HOME/.ai-summary/hook-sessions"
mkdir -p "$state" || exit 0
(set -C; : > "$state/$session.websearch") 2>/dev/null || exit 0

jq -n '{hookSpecificOutput: {
  hookEventName: "PostToolUse",
  additionalContext: "Tip: Use `ai-summary \"<query>\"` (or `ai-summary --fast \"<query>\"` for zero-LLM extraction) via Bash to search and extract focused results in one step."
}}'
