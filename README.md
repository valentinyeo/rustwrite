# zigwrite-rs

A lightweight Windows AI text rewriter system tray app and cross-platform CLI rewritten in Rust from [zigwrite](https://github.com/valentinyeo/zigwrite).

## Highlights

- **Global hotkey & tray workflow**: press `Ctrl+Alt+Z` anywhere on Windows to pop open the editor preloaded with your clipboard, rewrite with **Improve**, **Bulletify**, or **Humanize**, undo up to 10 steps (`Ctrl+Z`), and **Copy** (`Ctrl+Shift+C`) or **Paste & Close** (`Ctrl+Shift+V`).
- **Config compatibility**: reads `%APPDATA%\ai-rewrite-go\config.json` (both `snake_case` and `PascalCase` fields) and custom prompt overrides under `prompts/{improve,bulletify,humanize}.txt`. Also supports `ANTHROPIC_API_KEY` and `ZIGWRITE_CONFIG_DIR`.
- **Reliable JSON & HTTP**: replaces fragile string scanning with `serde_json` + `ureq` with automatic retry backoff on HTTP `429`/`529` and redacted `ApiKey` handling.
- **Cross-platform CLI mode**: pipe text straight into `zigwrite --rewrite improve|bulletify|humanize [--model haiku|sonnet|opus]` on Linux or Windows.

## Usage

Download `zigwrite-windows-x86_64.exe` or `zigwrite-linux-x86_64` from [Releases](https://github.com/valentinyeo/zigwrite-rs/releases).

```powershell
zigwrite.exe                                        # Launch Windows system tray app
echo "how do i fix this" | zigwrite --rewrite improve
zigwrite --rewrite bulletify --model haiku < draft.txt
zigwrite --doctor
zigwrite --self-test
```

## Verification

- End-to-end verification skill (with local mock Anthropic API server, zero paid calls): `.claude/skills/verify-zigwrite/`
- Formal property-based verification skill: `.claude/skills/formal-verify-zigwrite/`
- All builds, clippy checks, formal invariants, mutation proofs, and mock-API E2E tests run on GitHub Actions free runners.
