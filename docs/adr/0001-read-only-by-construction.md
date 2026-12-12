# 0001 — Read-only by construction, blocking HTTP, std-only mock server

- Status: Accepted
- Date: 2026-12-12

## Context

abrevo's main user is an AI agent. A write call against a mailing tool
(unsubscribing, deleting, sending) is irreversible and reaches real people.
Telling the agent "don't write" in a prompt is a prohibition; it can be
ignored or misread.

## Decision

1. The client trait `Api` has one method, `get`. No other HTTP verb is
   compiled in. `abrevo raw` refuses any method but GET before building a
   request. A meta test (`tests/meta_tests.rs`) fails if `.post(`, `.put(`,
   `.patch(`, `.delete(` or `.request(` appears in `src/`.
2. Blocking `reqwest` + rustls, no async runtime (same as lql): a CLI does
   one request at a time and has to respect rate limits anyway.
3. End-to-end tests run the real binary against a ~100-line mock HTTP server
   built on `std::net` (`tests/support/mod.rs`), pointed to by
   `ABREVO_BASE_URL`. No wiremock (it needs tokio), no network, no real key.
   `ABREVO_BASE_URL` accepts plain HTTP only for localhost, so the key cannot
   be sent in clear by mistake.

## Consequences

- Adding a write command later means changing the trait and the meta test on
  purpose, in a reviewed change; it cannot slip in.
- The mock answers what the fixtures say; live validation against a real
  account stays a manual step (`abrevo doctor`, then a small export).
