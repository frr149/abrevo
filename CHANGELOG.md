# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.3](https://github.com/frr149/abrevo/releases/tag/v0.1.3) - 2026-12-12

### Fixed

- Release workflow permissions: v0.1.1 and v0.1.2 were tagged but never
  built. Same contents as v0.1.1.

## [0.1.2](https://github.com/frr149/abrevo/releases/tag/v0.1.2) - 2026-12-12

### Fixed

- Release workflow: v0.1.1 was tagged but never built (the Homebrew publish
  job failed to start). Same contents as v0.1.1.

## [0.1.1](https://github.com/frr149/abrevo/releases/tag/v0.1.1) - 2026-12-12

### Security

- Releases are published with short-lived GitHub App tokens instead of a
  personal access token; every CI action is pinned to a full commit SHA.

## [0.1.0](https://github.com/frr149/abrevo/releases/tag/v0.1.0) - 2026-12-12

### Added

- Read-only commands for the Brevo REST API v3: `doctor`, `whoami`, `account`,
  `contacts list|get`, `lists list|get|contacts`, `folders list`,
  `attributes list`, `segments list`, `blocked list`, `campaigns list|get`,
  `webhooks list`, `senders list`, `raw GET`, `schema`.
- `export contacts` and `export blocked`: full JSONL dumps with record count,
  sha256, a `.meta.json` sidecar and `--resume`.
- TOON output by default with a coverage summary line; `--json` / `--pretty`.
- Hard listing ceiling (1000 rows), distinct exit codes, key redaction,
  rate-limit backoff, detection of Brevo's "unauthorised IP" block.
- Release artifacts: shell installer, Homebrew formula, CycloneDX SBOM,
  binaries built with cargo-auditable.
