#!/bin/bash
# Opt-in PreToolUse fast-intercept hook for WebFetch (`ai-summary init --fast-intercept`).
# Runs zero-LLM `ai-summary --fast` directly and returns the focused Markdown inline.
# Falls through silently to native WebFetch on any fetch error or sparse output.

command -v jq >/dev/null 2>&1 && command -v ai-summary >/dev/null 2>&1 || exit 0
input=$(cat)
url=$(printf '%s' "$input" | jq -r '.tool_input.url // empty')
prompt=$(printf '%s' "$input" | jq -r '.tool_input.prompt // empty')

case "$url" in
  http://*|https://*) ;;
  *) exit 0 ;;
esac

if [ -n "$prompt" ]; then
  result=$(ai-summary --fast fetch --max-chars 6000 -p "$prompt" -- "$url" 2>/dev/null) || exit 0
else
  result=$(ai-summary --fast fetch --max-chars 6000 -- "$url" 2>/dev/null) || exit 0
fi

# Require meaningful extracted text; otherwise let native WebFetch handle JS/auth pages.
[ "${#result}" -ge 100 ] || exit 0

jq -n --arg body "$result" '{hookSpecificOutput: {
  hookEventName: "PreToolUse",
  permissionDecision: "deny",
  permissionDecisionReason: ("[ai-summary --fast] Content fetched and extracted directly (no need to retry WebFetch):\n\n" + $body)
}}'
