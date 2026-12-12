<p align="center"><img src="assets/logo.png" alt="abrevo logo: an agent in a black suit, for agents" width="180"></p>

# abrevo — read-only Brevo (Sendinblue) CLI for AI agents

[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.93%2B-orange.svg)](https://www.rust-lang.org)
[![CI](https://github.com/frr149/abrevo/actions/workflows/ci.yml/badge.svg)](https://github.com/frr149/abrevo/actions/workflows/ci.yml)

**abrevo is a read-only command-line client (CLI) for the Brevo (formerly
Sendinblue) REST API v3, written in Rust for AI agents, that lists and exports
contacts, lists, the email blocklist and unsubscribes with their reason, in a
compact output that cannot write to your account.**

The name is "Agent" + "Brevo"; the logo is an agent in a black suit, for agents.

```
$ abrevo blocked list --limit 3
[3]{email,reason.code,senderEmail,blockedAt}:
  blocked1@example.com,unsubscribedViaEmail,news@example.com,"2026-04-01T10:00:00.000+02:00"
  blocked2@example.com,adminBlocked,news@example.com,"2026-04-01T10:00:00.000+02:00"
  blocked3@example.com,contactFlaggedAsSpam,news@example.com,"2026-04-01T10:00:00.000+02:00"
── shown 3 of 120 blocked contacts (INCOMPLETE) · next page: abrevo blocked list --limit 3 --offset 3 · everything: abrevo export blocked --out blocked.jsonl · other columns: --fields a,b (list: abrevo schema blocked)
```

## What it is for

- **Leaving or auditing Brevo**: get, with evidence, who unsubscribed from which
  list, who is on the email blocklist and why (unsubscribe link, hard bounce,
  spam complaint, blocked by an admin), and which contacts were marked instead
  of deleted (for GDPR erasure requests).
- **Full exports** of contacts and blocked contacts to JSONL, verified with a
  record count and a sha256 hash, resumable if interrupted.
- **Agent use**: an AI coding agent (Claude Code, Codex, Cursor...) can explore
  an account without flooding its context and without any risk of changing it.

It follows the design of [lql](https://github.com/frr149/lql), a Linear CLI for
agents: compact TOON output, strict input with suggestions, errors that say
what to do next.

## Install

### Homebrew (macOS and Linux)

```bash
brew install frr149/tools/abrevo
```

### Shell installer (macOS and Linux)

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/frr149/abrevo/releases/latest/download/abrevo-installer.sh | sh
```

The shell installer also installs `abrevo-update`, which updates abrevo in place.

### Prebuilt binaries

macOS (Apple silicon and Intel), Linux (x86_64 glibc and musl, aarch64) and
Windows (x86_64) archives are attached to each
[GitHub release](https://github.com/frr149/abrevo/releases/latest).

### From source (cargo)

```bash
cargo install --git https://github.com/frr149/abrevo
```

## Quick start

```bash
export BREVO_API_KEY=xkeysib-...      # a Brevo REST API key (not an SMTP key)
abrevo doctor                         # key, IP authorisation, account, what the key can read
abrevo whoami                         # which account this is
abrevo lists list                     # contact lists with subscriber and blocklist counts
abrevo contacts get ana@example.com   # one contact: blocklist flags, lists, unsubscribed lists
abrevo schema                         # every resource, column and exit code, machine-readable
```

### Authentication

Resolution order:

1. `--api-key xkeysib-...` (visible in shell history; avoid),
2. `BREVO_API_KEY` env var,
3. `api_key_cmd` in `~/.config/abrevo/config.toml`: a command that prints the
   key, e.g. `api_key_cmd = "op read 'op://<vault>/Brevo/api-key'"`. abrevo
   never stores the key. See [`config.example.toml`](config.example.toml).

Brevo can restrict API calls to authorised IP addresses. When it blocks a call,
abrevo says so and points to *Settings > Security > Authorised IPs*.

## How do I export all Brevo contacts?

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

- One JSON object per line, exactly as the Brevo API returns it (`email`, `id`,
  `emailBlacklisted`, `smsBlacklisted`, `listIds`, `listUnsubscribed`,
  `attributes`, `createdAt`, `modifiedAt`...), oldest first, 1000 per request.
- Filters: `--list <id>`, `--segment <id>`, `--modified-since 2026-01-01`,
  `--created-since ...`, `--filter 'equals(ATTRIBUTE,value)'`.
- A sidecar `<file>.meta.json` records the account, filters, progress and hash.
- Interrupted? Run the same command with `--resume` (a half-written last line
  is cut first). An existing file is never overwritten without `--force`.
- Exit 0 only if the file holds as many records as Brevo reports at the end.

## How do I list blocklisted and unsubscribed contacts, and the reason?

Brevo keeps two different things, and abrevo reads both:

- **Marketing blocklist and list unsubscribes**, on each contact:
  `emailBlacklisted` (global email blocklist) and `listUnsubscribed` (the lists
  the contact left).

  ```bash
  abrevo contacts list --blocklisted              # contacts on the email blocklist
  abrevo contacts list --fields email,listUnsubscribed
  abrevo contacts get ana@example.com             # includes statistics.unsubscriptions
  abrevo export contacts --out contacts.jsonl     # everything, for a cross-check
  ```

- **Transactional blocked contacts**, with Brevo's reason code
  (`hardBounce`, `contactFlaggedAsSpam`, `adminBlocked`, `unsubscribedViaEmail`,
  `unsubscribedViaMA`, `unsubscribedViaApi`):

  ```bash
  abrevo blocked list --reason hard-bounce --since 2026-01-01
  abrevo blocked list --sender news@example.com
  abrevo export blocked --out blocked.jsonl
  ```

To find contacts that were "marked" rather than deleted, look at the
attributes (`abrevo attributes list`), then filter on one:
`abrevo contacts list --filter 'equals(ERASE_REQUESTED,true)'`.

## How is this different from the official Brevo CLI and MCP server?

- The **official Brevo CLI** (`@getbrevo/cli`, Node.js) is a developer tool for
  building Brevo integrations: it creates and manages OAuth apps, scaffolds
  starter code, runs a local test server and works with Brevo Functions. It
  does not list or export contacts, lists or the blocklist.
- The **official Brevo MCP server** connects an MCP client (Claude, ChatGPT,
  Cursor...) to Brevo modules such as contacts, campaigns and CRM, and can
  perform actions. It needs an MCP-capable agent host and an MCP key.
- **abrevo** is a single static binary you run from any shell or script, with
  no agent host required. It only reads, has hard output ceilings, verified
  full exports to files, and output designed to be read by an agent (TOON,
  coverage line, exit codes).

Use the official tools to build integrations or to let an assistant act on your
account; use abrevo to inspect and export data safely.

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

## FAQ

**Can abrevo change, send or delete anything in my Brevo account?**
No. Only GET requests exist in the code; `abrevo raw` refuses other methods,
and a test fails if any other HTTP verb is added.

**Which API key do I need?**
A Brevo REST API key (`xkeysib-...`), from *Settings > SMTP & API > API keys*.
SMTP keys (`xsmtpsib-...`) do not work with the REST API.

**Brevo says my IP is not authorised.**
Brevo can restrict API keys to known IP addresses. Add the IP under
*Settings > Security > Authorised IPs*, or deactivate the restriction there.
`abrevo doctor` detects this case.

**Does it handle Brevo rate limits?**
Yes. On HTTP 429 it waits (honouring `x-sib-ratelimit-reset`) and retries a
bounded number of times, saying how long it waits. Exports can be resumed.

**Is Sendinblue the same as Brevo?**
Yes. Sendinblue renamed itself Brevo in 2023; the API (v3) is the same.

**Does it work without an AI agent?**
Yes. It is a normal CLI; `--pretty` prints JSON for people, `--json` for scripts.

**Is there an SBOM?**
Yes, see [Supply chain](#supply-chain).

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

## Supply chain

Every [release](https://github.com/frr149/abrevo/releases) is built by GitHub
Actions with [cargo-dist](https://opensource.axo.dev/cargo-dist/) and includes:

- a **CycloneDX SBOM** (`abrevo.cdx.xml`) listing every Rust dependency;
- binaries built with **cargo-auditable**, so the dependency list is embedded
  in the binary itself (check it with `cargo audit bin $(which abrevo)`);
- a `sha256.sum` file and one `.sha256` per archive.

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
