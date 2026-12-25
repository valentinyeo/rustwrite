---
name: verify-zigwrite
description: Drive the compiled zigwrite binary end-to-end against a local mock Anthropic Messages HTTP server to verify improve, bulletify, humanize, custom prompts, model selection, and 429 retry behavior with zero paid API calls.
---

# Verify zigwrite-rs

## Launch

Build the release binary on GitHub Actions (`ubuntu-latest` or `windows-latest`):

```sh
cargo build --release
```

Do not build locally on shared VPS hosts.

## Doctor

```sh
target/release/zigwrite --doctor
```

Expected: exit code `0`, stdout containing `ok version=` and `model=`.

## Drive

Run the bundled end-to-end verification harness with a local mock Anthropic server:

```sh
python3 .claude/skills/verify-zigwrite/scripts/verify.py --bin target/release/zigwrite --evidence-dir verify-evidence
```

The harness executes `--version`, `--help`, `--doctor`, `--self-test`, spins up a local HTTP mock Anthropic `/v1/messages` server, runs `--rewrite improve`, `--rewrite bulletify --model haiku`, and `--rewrite humanize --model opus` with isolated `ZIGWRITE_CONFIG_DIR`, verifies HTTP headers (`x-api-key`, `anthropic-version: 2023-06-01`), tests custom prompt override files, and proves automatic retry recovery after an HTTP 429 rate-limit response.

## Evidence

Proof report is saved to `verify-evidence/verify-report.json` with full request/response assertions and command outputs, uploaded as CI artifacts (`verify-evidence-linux`, `verify-evidence-windows`).

## Cleanup

Temporary config directories are removed in a `finally` block and the local mock HTTP server shuts down cleanly on exit.

## Helpers

- `.claude/skills/verify-zigwrite/scripts/verify.py`
- `.claude/skills/verify-zigwrite/features/README.md`
