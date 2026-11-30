# Contributing to redactly

Thank you for your interest in redactly. Bug reports, ideas and pull requests
are welcome, in English or Turkish.

## Reporting bugs

Please open an issue with:

- the redactly version (`redactly --version`) and your operating system,
- the relevant part of your `redactly.toml`,
- what you expected and what happened.

**Never paste real personal data or real API keys into an issue.** For a
missed value or a false positive, make up a value of the same shape. For
check-digit formats, `redactly scan --show-values` on your made-up sample
shows whether it is valid; `10000000146` is a well-known valid test T.C.
kimlik no, `TR330006100519786457841326` a valid test IBAN and
`4111 1111 1111 1111` a test card number.

## Development

You need a stable Rust toolchain (1.88 or newer). No other system libraries
are required: TLS uses rustls.

```sh
cargo build
cargo test
cargo fmt --all
cargo clippy --all-targets -- -D warnings
```

CI runs exactly these checks on Linux, Windows and macOS, so please run them
before opening a pull request.

### Tests

- Tests must not need the internet or an API key. The proxy tests start a
  mock upstream on `127.0.0.1` with an ephemeral port and run the real binary
  against it (see `tests/proxy.rs` and `tests/common/mod.rs`).
- A new detector, or a change to one, needs valid and invalid samples in
  `src/detect/tests.rs`: values next to punctuation, inside Turkish text,
  glued to letters or digits, and look-alikes that must not match.
- `tests/properties.rs` runs seeded random checks of the mask/unmask round
  trip, JSON validity and stream restoration. Keep them passing.
- Anything that changes a request or a response must keep two promises:
  JSON stays valid, and mask then unmask gives back the same bytes.

### Project layout

| Path | Contents |
|---|---|
| `src/detect/` | Detectors, validation (checksums, lengths, prefixes), overlap resolution |
| `src/mask.rs` | Placeholders, per-session mapping, mask and unmask |
| `src/json.rs` | Masking and restoring string values in JSON |
| `src/sse.rs` | Restoring placeholders in server-sent event streams |
| `src/proxy.rs` | The HTTP proxy |
| `src/config.rs` | TOML loading, defaults, validation |
| `src/audit.rs` | Audit log, counters, timestamps |
| `src/i18n.rs` | English and Turkish texts |
| `tests/` | Integration tests |

### Guidelines

- Keep the binary small. Discuss new dependencies in an issue first.
- Prefer missing a value over a noisy detector: every new pattern needs a
  validation step or a clear boundary rule.
- Never log or store values, placeholders, request headers or query strings.
- User-visible text must exist in both English and Turkish (`src/i18n.rs`).
- Update `README.md`, `README.tr.md`, `docs/` and `CHANGELOG.md` when
  behaviour or configuration changes.

## License

By contributing, you agree that your contributions are licensed under the MIT
license of this project.
