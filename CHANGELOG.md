# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-11-30

First public release.

### Added

- Single `redactly` binary with the commands `proxy`, `scan`, `mask`,
  `unmask`, `init`, `check` and `stats`.
- Local reverse proxy with path-prefix routes (defaults for OpenAI,
  Anthropic and Gemini). Masks string values in JSON request bodies and plain
  text bodies, forwards headers unchanged, and restores placeholders in JSON,
  text and server-sent event responses, including placeholders split across
  events. Non-JSON bodies are refused by default.
- Detectors with validation: T.C. kimlik no, VKN (with optional keyword
  context), IBAN (79 countries, mod 97), payment cards (issuer prefix and
  Luhn, including Troy), Turkish and international phone numbers, e-mail,
  IPv4, IPv6, API keys and tokens in well-known formats. Each can be switched
  off; user-defined regex rules and an allow-list in the config.
- Stable per-request placeholders (`<EMAIL_1>`) that never reuse
  placeholder-shaped text already present in the input.
- Mapping files for `mask` / `unmask` (mode 0600 on Unix, atomic writes),
  shareable across files; refuses input that would not round-trip.
- Audit log in JSON Lines with types and counts only, `/_redactly/stats` and
  `/_redactly/health` endpoints, `redactly stats` summary.
- English and Turkish output (`--lang`, config, or `LANG`).
- CI and release workflows for Linux, macOS and Windows.

[Unreleased]: https://github.com/hytztrk-ux/redactly/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/hytztrk-ux/redactly/releases/tag/v0.1.0
