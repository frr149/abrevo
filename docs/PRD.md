# PRD — abrevo v1 (read-only Brevo CLI for agents)

## Goal

A command-line client for the [Brevo](https://www.brevo.com) REST API v3 whose
main user is an AI agent: it explores an account read-only and makes complete,
verifiable exports. The first job it exists for is migrating away from a CRM:
pull out of Brevo, in a form another system can import,

1. who unsubscribed from which list (`listUnsubscribed` on each contact),
2. the global blocklist with its reason (unsubscribe link, hard bounce, spam
   complaint, blocked by an admin),
3. contacts that were "marked" instead of deleted (an attribute, a list, an
   admin block — the tool must make it cheap to find out which).

A second user is a scheduled sync job that runs `abrevo export ...` and imports
the JSONL.

## Principles (inherited from lql)

- **Never flood the context.** Every listing has a hard default ceiling
  (`--limit`, default 50; `--all` stops at 1000 rows and points to `export`).
  Every listing ends with a one-line summary: total, shown, and the exact flag
  for the next page, more columns, or the full export.
- **TOON by default** (`[N]{cols}:` rows), `--json` for scripts, `--pretty` for
  humans reading JSON. Rows are flat: arrays become `a;b`, objects become
  compact JSON, so the TOON table stays tabular.
- **Errors say what to do next.** Each failure class has its own message and
  exit code; the API key never appears in output, errors or logs.
- **Tolerant input.** Reason codes, dates and API paths are normalised when the
  intent is unambiguous; ambiguous input is rejected with the accepted values.
- **Blocking HTTP, no async, no disk cache.** Same stack as lql: clap derive,
  reqwest blocking + rustls, serde, toon-format.

## Commands (v1)

- `doctor` — `GET /account` + one probe per resource. Key source, account, plan, which resources the key can read. Detects the "unrecognised IP" block and says where to authorise the IP.
- `account` — `GET /account`. Marketing-automation key redacted.
- `contacts list` — `GET /contacts`. `--modified-since`, `--created-since`, `--list`, `--segment`, `--filter`, `--blocklisted` (client-side scan), `--limit/--offset/--all`, `--fields`.
- `contacts get <email|id>` — `GET /contacts/{id}`. Statistics summarised as counts unless `--full`.
- `lists list` / `lists get <id>` / `lists contacts <id>` — `/contacts/lists...`.
- `folders list` — `GET /contacts/folders`.
- `attributes list` — `GET /contacts/attributes`. Not paginated by the API; ceiling applied locally.
- `segments list` — `GET /contacts/segments`.
- `blocked list` — `GET /smtp/blockedContacts`. Reason code column, `--since/--until`, `--sender`, `--reason` (client-side).
- `campaigns list` / `campaigns get <id>` — `/emailCampaigns...`. HTML content excluded unless `--html`.
- `webhooks list` — `GET /webhooks`. All types unless `--type`.
- `senders list` — `GET /senders`.
- `export contacts --out f.jsonl` — `GET /contacts` (1000/page, ascending). One JSON object per line, every field returned. `--resume` continues an interrupted file; ends with count + sha256.
- `export blocked --out f.jsonl` — `GET /smtp/blockedContacts` (100/page). Same contract.
- `raw GET <path> [--query k=v]` — any GET. Escape hatch. Only GET exists. Responses over 100 KB are refused unless `--max-bytes 0`.

## Output contract

- stdout carries the payload: TOON (default), compact JSON (`--json`) or
  pretty JSON (`--pretty`).
- In TOON mode the summary line (`── ...`) is the last line of stdout. In JSON
  mode it goes to stderr, so stdout parses as JSON.
- Errors go to stderr as `error: <what happened>` followed by `hint: <what to do>`.
- Exit codes: `0` ok, `1` API or local error, `2` usage error, `3` key rejected,
  IP not authorised or permission denied, `4` not found, `5` rate limited after
  retries, `6` network error.

## Authentication

Resolution order: `--api-key` → `BREVO_API_KEY` → `api_key_cmd` in
`~/.config/abrevo/config.toml` (run through `sh -c`; the key is never stored by
abrevo). The key is sent only in the `api-key` header and is redacted from
every message.

## Rate limits

429 is retried with backoff, honouring `x-sib-ratelimit-reset` when present.
When `x-sib-ratelimit-remaining` reaches 0, the next request waits for the reset.

## Non-goals (v1)

- **No write endpoints.** Nothing that creates, updates or deletes is compiled
  in; `raw` accepts only GET.
- No transactional email events/reports, SMS, WhatsApp, CRM objects, ecommerce.
- No local cache or database; no incremental sync state beyond `--resume`.
- No release to crates.io in v1 (release tooling is configured, not run).

## Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
  green; tests never touch the real API (a local mock HTTP server stands in).
- Property tests over argument normalisation, row flattening, pagination
  planning, summary lines and key redaction.
- Every command has a test of its normal output and of an error output.
