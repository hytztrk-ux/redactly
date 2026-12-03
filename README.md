<p align="center">
  <img src="assets/banner.svg" alt="redactly: personal data stays on your machine, AI APIs see placeholders" width="820">
</p>

<p align="center">
  A local proxy that masks personal data before a request reaches a cloud AI API and puts the real values back into the answer.
</p>

<p align="center">
  <a href="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml"><img src="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/rust-1.88%2B-orange.svg" alt="Rust 1.88+">
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey.svg" alt="Platforms: Linux, macOS, Windows">
</p>

<p align="center">
  <b>English</b> · <a href="README.tr.md">Türkçe</a> · <a href="README.zh-CN.md">简体中文</a>
</p>

---

You point your OpenAI, Anthropic or Gemini SDK at `http://127.0.0.1:8790`
instead of the provider. redactly finds national ID numbers, IBANs, phone
numbers, e-mail addresses, card numbers, tax numbers, IP addresses and API
keys in the request, replaces each with a placeholder such as `<EMAIL_1>`,
forwards the request, and replaces the placeholders in the answer with the
real values again, also in streamed answers. The provider never receives the
values; your application never sees the placeholders. It is meant for
developers and companies that send customer text to these APIs and must not
send customer data with it. Turkish formats (T.C. kimlik no, VKN, TR IBAN,
Turkish phone numbers, the Troy card scheme) are first-class, next to the
international ones.

Detection is pattern-based with validation: a number is only treated as a
T.C. kimlik no if both check digits are right, an IBAN only if its length
fits the country and the mod-97 check passes, a card only if the issuer
prefix and the Luhn digit are right. It does not find names or addresses;
see [Limitations](#limitations).

<p align="center">
  <img src="assets/proxy.svg" alt="A request through redactly proxy: the client gets the real values back, the upstream received placeholders" width="820">
</p>

<p align="center"><sub>A request through the proxy. The upstream here is a local mock that echoes
the prompt and logs what it received; real output of the release binary.</sub></p>

The same detection works on files, without the proxy. `redactly scan` reports
what would be masked and exits with 1 if it found anything, so it can guard a
CI job or a pre-commit hook:

<p align="center">
  <img src="assets/scan.svg" alt="Output of redactly scan: line, column, type and length of each value found in a support ticket" width="560">
</p>

`redactly mask` and `redactly unmask` do the round trip with a mapping file,
for text you want to paste into a chat window or hand to a batch job:

<p align="center">
  <img src="assets/mask.svg" alt="redactly mask writes placeholders, redactly unmask restores the exact original bytes" width="720">
</p>

## Quick start

Building from source is the way to install it today (Rust 1.88 or newer).
Prebuilt binaries for Linux, macOS and Windows are on the [Releases page](https://github.com/hytztrk-ux/redactly/releases).

```sh
cargo install --git https://github.com/hytztrk-ux/redactly --locked

redactly init      # writes a commented redactly.toml (optional; the defaults work)
redactly check     # validates it and shows what is enabled
redactly proxy     # listens on http://127.0.0.1:8790
```

Then change only the base URL in your code. API keys are passed through
unchanged, so they stay where they are (environment variables or your
secrets store):

```python
from openai import OpenAI
client = OpenAI(base_url="http://127.0.0.1:8790/openai/v1")

import anthropic
client = anthropic.Anthropic(base_url="http://127.0.0.1:8790/anthropic")

from google import genai
from google.genai import types
client = genai.Client(http_options=types.HttpOptions(base_url="http://127.0.0.1:8790/gemini"))
```

The OpenAI and Anthropic SDKs also read `OPENAI_BASE_URL` and
`ANTHROPIC_BASE_URL`, so existing programs can be pointed at the proxy
without a code change. Any other OpenAI-compatible server works with its own
`[[route]]`:

```toml
[[route]]
prefix = "/local"
upstream = "http://127.0.0.1:11434"
```

## What it does

- **Detectors with validation:** T.C. kimlik no (both check digits), VKN
  (check digit, and by default a nearby "vergi"/"VKN"/"tax"), IBAN for 79
  countries (registered length and mod 97), payment cards (issuer prefix and
  Luhn, including Troy), Turkish mobile and landline numbers (operator and
  area-code prefixes), international numbers written with `+`, e-mail
  (including non-ASCII such as `ayşe@örnek.com.tr`), IPv4, IPv6, and API keys
  and tokens in well-known formats (OpenAI, Anthropic, AWS, GitHub, GitLab,
  Google, Slack, Stripe, Hugging Face, JWTs, PEM private keys). Word
  boundaries are Unicode-aware, so `ş10000000146` is not an ID but
  `(10000000146)` and `TC:10000000146.` are.
- **Your own rules and an allow-list** in the config: regular expressions with
  their own placeholder label, and values or patterns that are never masked.
  Each built-in detector can be switched off.
- **Stable placeholders:** the same value gets the same placeholder within a
  request, so the model can still tell that two mentions are the same person.
  Placeholder-shaped text that is already in the request (`<EMAIL_1>` typed
  by a user) is never reused, so restoring cannot turn it into someone's
  address.
- **Streaming:** server-sent event streams are restored event by event. A
  placeholder cut in half across two events (`"<EMA"` then `"IL_1> ..."`)
  is held back until it is complete; events that need no change are passed
  through byte for byte.
- **JSON stays JSON:** only string values are changed; keys, numbers (exact
  digits) and key order are kept. Responses that escape `<` as `\u003c` are
  restored too. Requests with nothing to mask are forwarded unchanged, byte
  for byte.
- **Fails closed:** a request body that is not JSON or text (file uploads,
  audio) is refused with 415 by default instead of being sent unscanned.
  Invalid JSON is refused with 400. Nothing goes upstream in either case.
- **Audit log and stats:** one JSON line per request with the route, status
  and how many values of each type were masked, never the values, the
  placeholders, headers or query strings. `GET /_redactly/stats` shows the
  counters since start; `redactly stats` summarises the log.
- **Auth headers pass through untouched** and are never logged.
- **Files and stdin:** `scan` (text or JSON report), `mask` and `unmask`
  with a mapping file that several files can share. The round trip is
  byte-identical, including line endings and invalid-looking placeholders.
- English and Turkish output (`--lang`, `language` in the config, or `LANG`).

## How it works

```mermaid
flowchart LR
    app[Your app / SDK] -->|request with real values| mask[redactly: detect + mask<br/>per-request mapping]
    mask -->|placeholders only| api[AI API<br/>OpenAI / Anthropic / Gemini]
    api -->|answer with placeholders<br/>JSON or SSE stream| restore[redactly: restore]
    restore -->|real values| app
    mask --> audit[(audit log<br/>types and counts)]
```

Each request gets its own mapping, kept in memory only for the time of that
request and dropped afterwards. A placeholder in the answer is only replaced
if it was created for that same request, so one client can never receive
another client's values, even if a model invents a placeholder. The mapping
is not written to disk by the proxy.

For the upstream request redactly asks for an uncompressed answer
(`accept-encoding: identity`) so it can restore the placeholders.

## Compared with the usual options

| | redactly | Sending data as is | Masking code inside each application | Hosted privacy gateway |
|---|---|---|---|---|
| Where values are removed | On your machine, before the request leaves | Not at all | In your process | On the gateway provider's servers |
| Changes to applications | Base URL only | None | Code in every app | Base URL and an account |
| Values back in the answer | Yes, including streams | n/a | Only if you build it | Varies |
| Names, addresses, free text | Not detected | n/a | Depends on what you build | Often detected with ML models |
| Turkish formats (TCKN, VKN, TR phone) | Built in, checksum-validated | n/a | You write them | Varies |

If you need names and addresses removed, you need a model-based detector in
addition to (or instead of) redactly. redactly is for the structured
identifiers that patterns can find reliably, without sending anything to a
third party to find them.

## Measured numbers

Measured on this build on the machine it was built on (Linux x86_64, 2
cores shared with other builds). They are measurements, not guarantees.

| | |
|---|---|
| Release binary (`target/release/redactly`, stripped) | 4.0 MiB (4 165 064 bytes) |
| Proxy resident memory (`VmRSS`), idle after start | 6.6 MiB (6 724 kB) |
| Proxy resident memory after 4 100 requests (peak) | 7.2 MiB (7 340 kB), 3 threads |
| Added latency per JSON request (median) | 0.13 ms (0.26 ms through the proxy, 0.13 ms direct) |
| `redactly mask` on a 10 MiB text file with 35 063 values | 0.14 s, peak RSS 28 MiB |
| `redactly scan` on the same file | 0.12 s, peak RSS 24 MiB |

The latency figure comes from 1 000 sequential keep-alive requests from a
Python client to a Python mock upstream on the same machine; each request was
689 bytes and had 20 values masked and restored (5 distinct). The memory run
was that benchmark repeated with streamed answers as well. File timings are
the best of three runs; unmasking the result gave back a byte-identical file.

## Documentation

The full reference is in [docs/reference.md](docs/reference.md): every
command and option, exit codes, every configuration key, each detector and
what it accepts, how requests and responses are handled, the audit log and
mapping file formats, and SDK setup. A commented example config is in
[`redactly.example.toml`](redactly.example.toml); `redactly init` writes the
same file.

## Limitations

redactly reduces what leaves your machine. It is not a compliance guarantee
(KVKK, GDPR or otherwise), and it does not make sending customer data to a
third party lawful by itself.

- **Pattern-based only.** Names, postal addresses, dates of birth, health
  details and any other free-form sensitive text are **not** detected. "Ayşe
  Yılmaz" goes through as it is. Custom rules help only for things that have
  a pattern.
- **Detection gaps by design**, to keep false positives low: a ten-digit
  Turkish mobile number written without a leading 0 and without spaces
  (`5321234567`) is not detected; international numbers are only detected
  with a leading `+`; a VKN is only masked when "vkn", "vergi" or "tax" is
  near it unless you turn that off; short codes such as `444 1 444` are not
  detected; IPv6 needs at least three groups or a four-digit first group
  (`fe80::1` yes, `::1` no).
- **The model sees placeholders.** Questions about the value itself ("is this
  IBAN valid?", "which city is this area code?") cannot be answered. If a
  model rewrites a placeholder (`<EMAIL 1>`, `<E-MAIL_1>`) it is not restored.
- **Numbering is per request.** In a long conversation the same person can be
  `<EMAIL_1>` in one request and `<EMAIL_2>` in the next if the history
  changes order.
- **Only text is scanned.** JSON keys are not masked. String values under the
  keys in `proxy.skip_keys` (model names, roles, base64 `data`) and data URLs
  are not scanned. Images, PDFs and audio are never scanned: non-JSON bodies
  are refused by default, or forwarded unscanned if you set
  `non_json = "forward"`.
- **Restored values inside tool-call arguments** are inserted into the
  argument string as they are. Built-in detectors never match quotes or
  backslashes, so this is safe for them; a custom rule that matches `"` could
  produce invalid argument JSON.
- **Streaming means SSE.** Other streaming formats (for example Gemini
  without `alt=sse`, which sends one JSON array) are buffered and restored
  when complete, so the answer arrives at once. WebSocket and realtime APIs
  are not supported. Upstream connections use HTTP/1.1.
- **Compressed answers are not restored.** redactly asks for uncompressed
  responses; if an upstream compresses anyway, the placeholders reach the
  client (this is logged).
- **TLS trust:** upstream certificates are checked against the bundled
  Mozilla root store. A corporate TLS-inspecting proxy with a private CA is
  not supported yet.
- **Only tested against local mocks.** The proxy has been tested against
  local mock servers that imitate the OpenAI, Anthropic and Gemini wire
  formats, and with the official Python SDKs (openai 3.60.0, anthropic
  2.14.0, google-genai 3.6.1) pointed at it, but not against the real
  provider APIs.
- **No access control on the proxy.** Anyone who can reach the port can send
  requests through it. It listens on 127.0.0.1 by default; keep it there.
- The audit log has no rotation. Request bodies are buffered in full (up to
  `max_body_mb`, 32 MiB by default).

## Roadmap

Ideas, not promises:

- An optional per-conversation mapping, isolated per client, so numbering
  stays stable across requests.
- An optional local model for names and addresses.
- More national formats (other countries' ID and tax numbers, postcodes).
- A custom CA bundle for TLS-inspecting proxies, and HTTP/2 upstream.
- Audit log rotation and a Prometheus endpoint.
- Ready-made pre-commit and CI recipes for `redactly scan`.

## Contributing

Bug reports and pull requests are welcome, in English or Turkish. See
[CONTRIBUTING.md](CONTRIBUTING.md). If redactly missed a value or masked
something it should not have, a minimal example text (with made-up values)
is the most useful thing you can send.

## License

[MIT](LICENSE) © The redactly contributors

---

<p align="center"><sub>Built and maintained at <a href="https://nexnexus.com">NEXNEXUS</a>.</sub></p>
