# CLAUDE.md — abrevo

Read-only Rust CLI for the Brevo REST API v3, designed for AI agents. Public
repo: everything in English, no real data (fixtures use example.com).

## Commands

```bash
cargo test                                   # unit + proptest + e2e (local mock, no network)
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run -- doctor                          # needs BREVO_API_KEY
```

## Layout

- `src/lib.rs` — `run()`, dispatch; `main.rs` is a thin shell (lql ADR 0001).
- `src/cli.rs` — clap derive surface.
- `src/client.rs` — `Api` trait (GET only), `HttpApi` (reqwest blocking), error classes, retries.
- `src/page.rs` — offset pagination, ceiling, coverage.
- `src/output.rs` — TOON/JSON rendering, flattening, sanitising, summary line.
- `src/resources.rs` — the table of listable resources (drives listings, `--fields`, `schema`).
- `src/input.rs` — dates, reason codes, identifiers, `--fields`, `--filter`.
- `src/commands/` — one module per area; each returns `Printed {stdout, stderr, code}`.
- `tests/cli.rs` + `tests/support/` — the real binary against a std-only mock server.
- `tests/meta_tests.rs` — no write HTTP verbs in `src/`, no ignored tests.

## Rules

1. **Read-only by construction.** Never add a non-GET call (docs/adr/0001).
2. **Semantic honesty.** Exit 0 only when the effect is complete; no partial
   output on failure; every listing states shown/total/complete; unknown names
   are errors, never empty results.
3. **Never flood the context.** Listings have a ceiling; full data goes through `export`.
4. **Never print the key.** All output goes through `auth::redact`.
5. Every bug fixed gets a regression test; every command has a normal-output
   and an error-output test written from the agent's point of view.
