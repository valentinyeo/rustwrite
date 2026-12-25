---
name: formal-verify-zigwrite
description: Property-based formal verification for zigwrite-rs CRLF normalization idempotence, bounded LIFO undo stack, Anthropic JSON request/response round-tripping, and API key redaction.
---

# Formal Verification for zigwrite-rs

## Covered Properties

1. **Win32 EDIT CRLF normalization (`src/core/state.rs`):** Across 512 arbitrary strings containing mixed `\r`, `\n`, and `\r\n`, `normalize_crlf` leaves zero bare `\n` bytes and is strictly idempotent (`normalize_crlf(normalize_crlf(x)) == normalize_crlf(x)`).
2. **Bounded LIFO undo stack (`UndoStack`):** Across 512 arbitrary push/pop sequences up to length 40, stack size never exceeds `MAX_UNDO` (10) and every `pop` matches the exact FIFO-evicted reference stack model.
3. **API JSON codec round-trip (`src/core/api.rs`):** Across arbitrary prompts, user text, and replies (including quotes, backslashes, and control characters), `build_request_body` produces valid JSON matching exact fields and `extract_response_text` recovers the exact reply string.
4. **Config parser safety & API key redaction (`src/core/config.rs`):** Arbitrary inputs never panic `AppConfig::parse_json`, and `Debug` formatting of `ApiKey` never contains the raw secret.

## Tool & Scope

- **Tool:** Rust `proptest` (512 generated traces per property) running directly on compiled Rust domain modules (`tests/formal_invariants.rs`).
- **Bounds & Exclusions:** Bounded to 40 undo ops and 128-byte random payloads per case. Does not model Win32 clipboard lock contention across external processes.

## How to Run

On GitHub Actions (never on shared VPS hosts):

```sh
cargo test --test formal_invariants
python3 .claude/skills/formal-verify-zigwrite/scripts/check-mutation.py
```

## Mutation Proof

`check-mutation.py` runs `cargo test --test formal_invariants --features break-invariant`, which causes `normalize_crlf` to double `\r\n` into `\r\r\n` (violating idempotence), proves the formal verifier FAILS immediately, and confirms the clean build PASSES.

## Coverage Record

- Files: `src/core/state.rs`, `src/core/config.rs`, `src/core/api.rs`
- Sync commit: initial `main` commit
