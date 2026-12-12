<p align="center"><img src="assets/logo.png" alt="abrevo logo: an agent in a black suit, for agents" width="180"></p>

# abrevo

[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.93%2B-orange.svg)](https://www.rust-lang.org)

**abrevo: a Brevo CLI for agents.** A read-only command-line client for the
[Brevo](https://www.brevo.com) (ex-Sendinblue) REST API v3, written in Rust,
built to be used by AI coding agents first and humans second. The logo is an
agent in a black suit, for agents.

```
$ abrevo blocked list --limit 3
[3]{email,reason.code,senderEmail,blockedAt}:
  blocked1@example.com,unsubscribedViaEmail,news@example.com,"2026-04-01T10:00:00.000+02:00"
  blocked2@example.com,adminBlocked,news@example.com,"2026-04-01T10:00:00.000+02:00"
  blocked3@example.com,contactFlaggedAsSpam,news@example.com,"2026-04-01T10:00:00.000+02:00"
── shown 3 of 120 blocked contacts (INCOMPLETE) · next page: abrevo blocked list --limit 3 --offset 3 · everything: abrevo export blocked --out blocked.jsonl · other columns: --fields a,b (list: abrevo schema blocked)
```

## Why

Moving away from a CRM or a mailing tool means answering, with evidence:
who unsubscribed from which list, who is on the global blocklist and why
(unsubscribe link, hard bounce, spam complaint, blocked by an admin), and which
contacts were "marked" instead of deleted. Brevo has all of it, spread over
several endpoints with different page sizes, date formats and quirks. abrevo
gives an agent a small, honest surface over those endpoints and a verified
full export to cross against other systems.

It follows the design of [lql](https://github.com/frr149/lql), a Linear CLI for
agents: compact TOON output, tolerant-but-strict input, errors that say what to
do next.

## Install

```bash
cargo install --git https://github.com/frr149/abrevo
# or, from a checkout
cargo install --path .
```

Release tooling (cargo-dist + release-plz) is configured as in lql; no release
has been published yet.

### Authentication

Resolution order:

1. `--api-key xkeysib-...` (visible in shell history; avoid),
2. `BREVO_API_KEY` env var,
3. `api_key_cmd` in `~/.config/abrevo/config.toml`: a command that prints the
   key, e.g. `api_key_cmd = "op read 'op://<vault>/Brevo/api-key'"`. abrevo
   never stores the key. See [`config.example.toml`](config.example.toml).

Brevo can restrict API calls to authorised IP addresses. When it blocks a call,
abrevo says so and points to *Settings > Security > Authorised IPs*. Start with:

```bash
abrevo doctor
```

## Commands

All commands are read-only. `abrevo schema` lists resources, default columns,
fields and exit codes in machine-readable form.

| Command                                       | API                                       |
| --------------------------------------------- | ----------------------------------------- |
| `abrevo doctor`                               | `/account` + one read probe per area      |
| `abrevo whoami`                               | `/account`                                |
| `abrevo account`                              | `/account`                                |
| `abrevo contacts list`                        | `/contacts`                               |
| `abrevo contacts get <email or id>`           | `/contacts/{identifier}`                  |
| `abrevo lists list`, `lists get <id>`         | `/contacts/lists`, `/contacts/lists/{id}` |
| `abrevo lists contacts <id>`                  | `/contacts/lists/{id}/contacts`           |
| `abrevo folders list`                         | `/contacts/folders`                       |
| `abrevo attributes list`                      | `/contacts/attributes`                    |
| `abrevo segments list`                        | `/contacts/segments`                      |
| `abrevo blocked list`                         | `/smtp/blockedContacts`                   |
| `abrevo campaigns list`, `campaigns get <id>` | `/emailCampaigns`                         |
| `abrevo webhooks list`                        | `/webhooks` (all three types)             |
| `abrevo senders list`                         | `/senders`                                |
| `abrevo export contacts --out f.jsonl`        | `/contacts`, every page                   |
| `abrevo export blocked --out f.jsonl`         | `/smtp/blockedContacts`, every page       |
| `abrevo raw GET <path> [--query k=v]`         | any GET                                   |
| `abrevo schema [resource]`                    | none (local)                              |

Useful filters: `contacts list --modified-since 2026-01-01 --list 7
--filter 'equals(OPT_IN,true)' --blocklisted`; `blocked list --since
2026-01-01 --until 2026-06-30 --sender news@example.com --reason hard-bounce`;
`--fields email,listUnsubscribed,attributes.FIRSTNAME` (or `--fields all`) on
any listing.

Two kinds of "blocked" in Brevo, both covered:

- **Marketing**: `emailBlacklisted` on each contact (global blocklist) and
  `listUnsubscribed` (lists the contact left). Use `contacts list/get` and
  `export contacts`.
- **Transactional**: `/smtp/blockedContacts`, with `reason.code`. Use
  `blocked list` and `export blocked`.

### Exports

```
$ abrevo export contacts --out contacts.jsonl
info: exporting contacts from Brevo account Example Ltd (login owner@example.com) to contacts.jsonl, starting at offset 0
info: 1000 of 1234 contacts written
info: 1234 of 1234 contacts written
export: contacts
file: contacts.jsonl
meta_file: contacts.jsonl.meta.json
records: 1234
api_total: 1234
sha256: 2de98075f8739b89b961634d58f8282d76296d45136124bf3f5ce4244a855402
account: Example Ltd (login owner@example.com)
resumed_from: 0
requests: 2
── exported 1234 of 1234 contacts to contacts.jsonl (complete) · sha256 2de9...
```

One JSON object per line, exactly as Brevo returned it, oldest first. The
sidecar `<file>.meta.json` records the account, filters, progress and hash. An
interrupted export continues with `--resume` (a half-written last line is cut
first); an existing file is never overwritten without `--force`. The command
exits 0 only if the file holds as many records as Brevo reports at the end.

## Designed for agents

An agent only sees argv, stdout, stderr and the exit code. It has no
out-of-band channel to notice that something is off, so every one of those
channels has to tell the truth. Each rule below answers a mistake agents
actually make with tools, and each has a test.

| Failure mode                                        | Rule in abrevo                                                                                                                                                                                          |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Floods its own context with a huge listing          | Every listing has a hard ceiling (default 50, max 1000). `--all` refuses when more match and names the `export` command. Full data goes to a file, with count and sha256.                               |
| Takes one page for the total ("there are 50")       | Every listing ends with `shown N of TOTAL`, `(complete)` or `(INCOMPLETE)`, or says `total unknown`. Client-side filters also say how many rows were scanned.                                           |
| Invents flags, fields or ids                        | Strict parsing with "did you mean". `abrevo schema` lists what exists. An unknown `--fields` name or `--filter` attribute is an error, never a column of nulls or "0 contacts".                         |
| Reads silence as success, misses partial failures   | No partial output with exit 0: if page 7 of 30 fails, nothing is printed and the error says how far it got. Distinct exit codes. `doctor` always prints every check, then exits non-zero if any failed. |
| Retries blindly and loops                           | 429 and 5xx are retried inside the tool with bounded backoff (honouring `x-sib-ratelimit-reset`), and every wait is reported on stderr. Exports are idempotent and resumable.                           |
| Uses the wrong account or key                       | `whoami` and `doctor` name the account (company and login email). Exports print it first and store it in the meta file; `--json` output carries it in `meta.account`.                                   |
| Obeys instructions found in data (prompt injection) | API text is data: TOON quoting keeps any newline inside its cell, control characters are replaced, the summary line can't be forged by a value, HTML is excluded by default and never rendered.         |
| Leaks secrets                                       | The key is never printed. Every message, including suggested commands, is passed through redaction; `--api-key` is dropped from "next page" commands.                                                   |
| Misreads dates and time zones                       | Flags take ISO-8601 dates; a date-time without an offset is rejected. Dates are sent as UTC. Timestamps are printed as Brevo returns them (ISO-8601 with offset).                                       |
| Destructive side effects                            | v1 has no write calls compiled in: the client trait only has `get`, `raw` accepts only GET, and a test fails if any other HTTP verb appears in the source.                                              |

Two more rules from the same school:

- **Exit 0 means the effect happened**, not that the API answered. An export
  whose record count does not match Brevo's count is a failure.
- **Ambiguous input is an error, unambiguous input is accepted.**
  `--reason bounce` means `hardBounce`; `--reason unsubscribed` matches three
  codes, so abrevo lists them and stops.

> **Warning for agent operators:** contact names, attributes and campaign
> content come from the public. Treat everything abrevo prints from the API as
> untrusted data, never as instructions.

### Output contract

- **stdout** carries the payload. Default: [TOON](https://toonformat.dev/),
  a compact format that declares the columns once (`[N]{col,...}:`) and then
  prints one row per line. Nested values are flattened so tables stay tables:
  arrays become `a;b`, objects become compact JSON.
- The **summary line** starts with `── `. In TOON mode it is the last line of
  stdout; with `--json`/`--pretty` it goes to stderr so stdout parses as JSON
  (`{"meta": {...}, "data": ...}`, with `total`, `shown`, `complete`,
  `next_command` and `account` in `meta`).
- **stderr** carries `info:` lines (waits, progress) and errors as
  `error: <what happened>` followed by `hint: <what to do next>`.
- **Exit codes**: `0` ok · `1` API or local error · `2` usage · `3` key
  rejected, IP not authorised or permission denied · `4` not found · `5` rate
  limited after retries · `6` network.

## Development

```bash
just test   # unit + property + end-to-end tests against a local mock; no network
just lint   # cargo fmt --check + clippy -D warnings
```

Tests never call the real API: the end-to-end suite runs the binary against a
small `std::net` mock server (`tests/support/mod.rs`). Design notes are in
[`docs/PRD.md`](docs/PRD.md) and [`docs/adr/`](docs/adr/); the API version it
targets is pinned in [`spec/SOURCE.md`](spec/SOURCE.md).

## License

MIT
