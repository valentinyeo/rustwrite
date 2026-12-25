# Rewrite Actions & Anthropic Messages API

## Sub-features
- Three actions: `improve`, `bulletify`, `humanize` with built-in prompts materialized to `prompts/*.txt` and overridable on disk
- Three models: `haiku` (`claude-haiku-4-5-20251001`), `sonnet` (`claude-sonnet-4-5-20250929`), `opus` (`claude-opus-4-6`)
- Proper `serde_json` request encoding and response content extraction, with exponential retry on HTTP 429/529
- CLI mode `--rewrite <action> [--model <id>]` reading stdin and writing rewritten output to stdout

## How to get to it (user POV)
Press `Ctrl+Alt+Z` on Windows to open the editor with clipboard text and click Improve, Bulletify, or Humanize; or pipe text into `zigwrite --rewrite improve`.

## Driving it with verify.py
`verify.py` starts a local mock Anthropic server, sets `ANTHROPIC_BASE_URL` and isolated `ZIGWRITE_CONFIG_DIR`, drives all three actions + model flags + custom prompt override + 429 retry recovery.

## Gotchas
- Zero paid Anthropic calls are made during verification.
