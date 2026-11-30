# redactly reference

**English** | [Türkçe](reference.tr.md) · [Back to the README](../README.md)

- [Commands](#commands)
- [Exit codes](#exit-codes)
- [Configuration reference](#configuration-reference)
- [Detectors](#detectors)
- [Placeholders](#placeholders)
- [How the proxy handles requests and responses](#how-the-proxy-handles-requests-and-responses)
- [SDK setup](#sdk-setup)
- [Audit log and stats](#audit-log-and-stats)
- [Mapping files](#mapping-files)
- [Security notes](#security-notes)

## Commands

| Command | What it does |
|---|---|
| `redactly proxy [--listen ADDR]` | Runs the local proxy until stopped with Ctrl-C or SIGTERM. `--listen` overrides `proxy.listen`. |
| `redactly scan [FILE...] [--json] [--show-values]` | Reports what would be masked: line, column (in characters), type and length of each value, then counts by type. Reads stdin when no file or `-` is given. Values are hidden unless `--show-values` is given. |
| `redactly mask [FILE] -m MAPPING [-o OUT]` | Masks a file or stdin and writes the result to stdout or `OUT`. The mapping file is created if it does not exist, and extended if it does, so several files can share one mapping. |
| `redactly unmask [FILE] -m MAPPING [-o OUT]` | Replaces the placeholders known to the mapping with the real values. Unknown placeholder-shaped text is left alone. |
| `redactly init [--force]` | Writes the commented example config to `redactly.toml` (or the path given with `--config`). |
| `redactly check` | Validates the config, lists enabled and disabled detectors, rules, routes and the audit log path, and prints warnings. |
| `redactly stats [--audit PATH] [--json]` | Summarises the audit log: requests, requests with masked values, totals by type, first and last timestamp. |

Global options:

- `-c, --config <PATH>`: configuration file. Also `REDACTLY_CONFIG`. Without
  it, `redactly.toml` in the current directory is used if it exists, and the
  built-in defaults otherwise. A path given explicitly must exist.
- `--lang en|tr`: language of messages. Also `REDACTLY_LANG`. Without it,
  `language` from the config is used, then `LC_ALL`, `LC_MESSAGES` or `LANG`
  (a value starting with `tr` means Turkish), then English.
- `-q, --quiet`: no summaries on stderr (`mask`, `unmask`). Results and
  errors are still printed.
- `-h, --help` on every command, `-V, --version`.

`mask`, `unmask` and `scan` need UTF-8 input. The output of `mask` and
`unmask` goes to stdout unless `-o` is given; summaries go to stderr, so
`redactly mask in.txt -m map.json > out.txt` works as expected.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success. For `scan`: nothing was found. |
| `1` | `scan` only: at least one value was found. |
| `2` | Error: invalid config, unreadable input, input that is not UTF-8, a missing or invalid mapping file, a mask that would not round-trip, a port that cannot be opened, or invalid command-line arguments. |

## Configuration reference

A complete, commented example is in [`redactly.example.toml`](../redactly.example.toml).
`redactly init` writes the same file. Every key is optional; an empty file
means the defaults. Unknown keys are rejected so typos are caught, and
`redactly check` reports all problems at once.

### Top level

| Key | Default | Description |
|---|---|---|
| `language` | from `LANG` | `"en"` or `"tr"`. |

### `[proxy]`

| Key | Default | Description |
|---|---|---|
| `listen` | `"127.0.0.1:8790"` | Address and port of the proxy. `check` warns if it is not a loopback address. |
| `max_body_mb` | `32` | Largest request body, and largest non-streamed response body that is restored, in MiB (1 to 1024). Larger requests get 413. |
| `connect_timeout_secs` | `10` | Time allowed to connect to the upstream. |
| `read_timeout_secs` | `300` | Longest pause between two reads of an upstream response. A stream can run longer as long as data keeps coming. |
| `non_json` | `"reject"` | Request bodies that are neither JSON nor `text/*`: `"reject"` answers 415 and sends nothing upstream; `"forward"` sends them unscanned and marks the audit record with `"unmasked_body": true`. |
| `skip_keys` | see below | JSON keys whose string values are not scanned. |
| `log_requests` | `true` | One line per request on stderr: time, method, path (no query string), status, counts by type, duration. |

The default `skip_keys` are `model`, `role`, `type`, `id`, `tool_call_id`,
`tool_use_id`, `media_type`, `mime_type`, `mimeType`, `data`, `signature`,
`encrypted_content`, `stop_reason` and `finish_reason`. Setting `skip_keys`
replaces this list. Strings that are data URLs (`data:...;base64,...`) are
always skipped.

### `[[route]]`

| Key | Description |
|---|---|
| `prefix` | Path prefix, starting with `/` and not ending with `/`. `"/"` matches everything. `/_redactly` is reserved. |
| `upstream` | `http://` or `https://` base URL, optionally with a path (`https://example.com/openai`). No query string. |

A request matches a route if its path equals the prefix or continues with
`/` after it; the longest matching prefix wins. The prefix is removed and the
rest of the path and the query string are appended to `upstream`:
`/openai/v1/chat/completions?x=1` with `upstream = "https://api.openai.com"`
goes to `https://api.openai.com/v1/chat/completions?x=1`.

Without any `[[route]]`, these three are used:

| Prefix | Upstream |
|---|---|
| `/openai` | `https://api.openai.com` |
| `/anthropic` | `https://api.anthropic.com` |
| `/gemini` | `https://generativelanguage.googleapis.com` |

If you define one route, only your routes are used.

### `[detectors]`

| Key | Default | Description |
|---|---|---|
| `tckn`, `vkn`, `iban`, `card`, `phone_tr`, `phone_intl`, `email`, `ipv4`, `ipv6`, `secret` | `true` | Switch a built-in detector on or off. |
| `vkn_require_context` | `true` | Only mask a VKN if `vkn`, `verg` (vergi, VERGİ), `tax` or `v.k.n` appears within 40 characters before or 20 after it. |

### `[allow]`

| Key | Default | Description |
|---|---|---|
| `values` | `[]` | Exact values that are never masked, e.g. your own support address. |
| `patterns` | `[]` | Regular expressions matched against each detected value; a match means it is not masked. Anchor them (`^...$`) if you mean the whole value. |

### `[[rule]]`

| Key | Default | Description |
|---|---|---|
| `name` | required | Identifier used in reports and the audit log: `a-z`, `0-9`, `_`, not the name of a built-in detector. |
| `pattern` | required | Regular expression ([Rust regex syntax](https://docs.rs/regex/latest/regex/#syntax), no look-around or backreferences). Must not match the empty string. |
| `label` | name in upper case | Word in the placeholder: upper-case letters, digits and `_`, starting with a letter. |
| `enabled` | `true` | Set to `false` to keep a rule without using it. |

```toml
[[rule]]
name = "customer_no"
pattern = 'MUS-[0-9]{6}'
label = "CUSTOMER"     # MUS-123456 becomes <CUSTOMER_1>
```

Use single-quoted TOML strings for patterns so backslashes need no escaping.

### `[audit]`

| Key | Default | Description |
|---|---|---|
| `enabled` | `true` | Write the audit log. |
| `path` | `"redactly-audit.jsonl"` | Relative to the current directory. Parent directories are created. |

## Detectors

Every detector first finds candidates, then validates them. A value is only
taken if neither the character before nor the one after it is a letter,
digit or underscore (Unicode-aware, so Turkish letters count). Digit-only
values that look like part of a decimal number (`3.10000000146`) are
skipped. When two candidates overlap, the longer one wins; with equal length
the order is: custom rules, secret, email, iban, card, ipv6, phone_tr,
phone_intl, tckn, vkn, ipv4.

| Id | Placeholder | Accepts | Validation |
|---|---|---|---|
| `tckn` | `TCKN` | 11 digits written together | First digit not 0; 10th digit = (7 × sum of digits 1,3,5,7,9 − sum of digits 2,4,6,8) mod 10; 11th digit = sum of the first ten mod 10. |
| `vkn` | `VKN` | 10 digits written together | The official check digit; by default also a keyword nearby (see `vkn_require_context`). |
| `iban` | `IBAN` | Country code, 2 check digits, then the rest, with or without single spaces (`TR33 0006 1005 ...`); upper or lower case | Registered length for one of 79 countries and mod 97 = 1. |
| `card` | `CARD` | 13 to 19 digits, together or in groups of at least 3 separated by one space or hyphen | Known issuer prefix with a length that issuer uses (Visa, Mastercard, American Express, Discover, Diners, JCB, UnionPay, Maestro, Mir, Troy) and the Luhn digit. |
| `phone_tr` | `PHONE` | `+90 5xx xxx xx xx`, `0090 ...`, `05xx xxx xx xx`, `(0532) 123 45 67`, `0212 555 01 01`, `532 123 45 67` (grouped), with spaces, hyphens or parentheses | Ten-digit national number starting with a mobile prefix (50x, 53x, 54x, 55x, 56x), a geographic area code (212, 216, 312, ...) or 800/811/822/850/888. |
| `phone_intl` | `PHONE` | `+` then digits, optionally grouped (`+1 415 555 2671`, `+4915112345678`) | 8 to 15 digits, first digit not 0. Numbers starting `+90` are handled by `phone_tr`. |
| `email` | `EMAIL` | `local@domain.tld`, including non-ASCII letters | Local part up to 64 characters without leading, trailing or double dots; at least two domain labels, no label starting or ending with `-`; the last label is at least two letters. A trailing dot is not part of the address. |
| `ipv4` | `IP` | Dotted quad | Each part 0 to 255 without leading zeros; not part of a longer dotted sequence such as a version number `1.2.3.4.5`. |
| `ipv6` | `IP` | Full and compressed forms, also with an IPv4 tail | Must parse as an IPv6 address and have at least three groups, or two groups with a four-digit first group (`fe80::1`). Times (`12:30:45`), MAC addresses and `a::b` are rejected. |
| `secret` | `SECRET` | OpenAI (`sk-`, `sk-proj-`), Anthropic (`sk-ant-`), AWS access key ids (`AKIA`, `ASIA`), GitHub (`ghp_` and friends, `github_pat_`), GitLab (`glpat-`), Google (`AIza`), Slack (`xox?-`), Stripe secret and restricted keys, Hugging Face (`hf_`), JWTs, PEM private key blocks | Exact format with minimum lengths; not preceded by a letter, digit, `_` or `-` (so `task-...` is not an `sk-` key). |

## Placeholders

A placeholder is `<`, the label, `_`, a number starting at 1, `>`:
`<EMAIL_1>`, `<PHONE_2>`, `<CUSTOMER_1>`. Numbering is per label; the two
phone detectors share `PHONE` and the two IP detectors share `IP`.

- The same value gets the same placeholder within one request (proxy) or one
  mapping file (`mask`).
- Before masking, placeholder-shaped text already present in the input is
  reserved, so its number is skipped: `see <EMAIL_1> and ali@example.com`
  becomes `see <EMAIL_1> and <EMAIL_2>`, and unmasking gives back the input
  exactly.
- Unmasking replaces only exact placeholders that the mapping knows. Other
  text that looks like a placeholder is left alone.

## How the proxy handles requests and responses

**Requests.** The body is read completely (up to `max_body_mb`).

| Request body | What happens |
|---|---|
| Empty (GET, DELETE, ...) | Forwarded as is. |
| JSON (`application/json`, `*+json`, or no content type and starting with `{` or `[`) | Parsed; every string value not under a `skip_keys` key is scanned and masked; re-serialised only if something was masked, otherwise forwarded byte for byte. Keys, numbers and key order are kept. |
| Invalid JSON | 400, nothing is sent upstream. |
| `text/*` (UTF-8) | Masked as plain text. |
| Anything else | 415 and nothing sent (`non_json = "reject"`), or forwarded unscanned (`"forward"`). |

Headers are forwarded as they are, including `Authorization`, `x-api-key`,
`x-goog-api-key`, `anthropic-version` and similar, with three exceptions:
hop-by-hop headers (`Connection`, `Transfer-Encoding`, ...) and `Host` are
dropped, `Content-Length` is recomputed, and `Accept-Encoding` is set to
`identity` so the answer arrives uncompressed. Redirects from the upstream
are passed to the client, not followed.

**Responses.** If nothing was masked in the request, the response is passed
through untouched as a stream. Otherwise:

| Response | What happens |
|---|---|
| `text/event-stream` | Restored event by event, see below. |
| JSON | Read completely (up to `max_body_mb`), every string value restored, re-serialised only if a placeholder was found. Escaped placeholders (`<EMAIL_1>`) are found too. |
| `text/*` | Read completely and restored as text. |
| Compressed (`Content-Encoding` other than identity) | Passed through unchanged; a warning is logged. |
| Anything else | Passed through unchanged. |

The status code and headers of the upstream answer are kept (except
hop-by-hop headers and `Content-Length`).

**Streams.** Bytes are collected until an event is complete (blank line).
For an event whose `data:` is JSON, every string is restored. If a string
ends with the beginning of a placeholder of this request (`<`, `<EM`,
`<EMAIL_`), that tail is cut off and the event waits. The next event decides:

- it has a string at the same JSON path, with the same `index` /
  `*_index` values: the tail moves to the front of that string and both
  events are sent;
- it belongs to a parallel stream (the same path with a different `index`,
  such as another choice): the tail keeps waiting and later events queue
  behind it, so event order never changes;
- otherwise (a stop event, `[DONE]`, a comment): the tail is put back where
  it was, unchanged.

Events that need no change are forwarded byte for byte, including `event:`,
`id:` and comment lines and CRLF line endings. A changed event is written
with a single `data:` line.

**Errors** from redactly itself are JSON:
`{"error": {"type": "redactly_error", "message": "..."}}`.

| Status | Cause |
|---|---|
| 400 | Request body is not valid JSON. |
| 404 | No route matches the path, or an unknown `/_redactly/` path. |
| 413 | Request body larger than `max_body_mb`. |
| 415 | Body type cannot be scanned and `non_json = "reject"`. |
| 502 | Upstream unreachable, or a buffered response larger than `max_body_mb`. |

## SDK setup

These were checked with the official Python SDKs (openai 3.60.0, anthropic
2.14.0, google-genai 3.6.1) against the proxy and a local mock upstream, for
both normal and streamed calls.

| SDK | Setting |
|---|---|
| OpenAI | `OpenAI(base_url="http://127.0.0.1:8790/openai/v1")` or `OPENAI_BASE_URL=http://127.0.0.1:8790/openai/v1` |
| Anthropic | `Anthropic(base_url="http://127.0.0.1:8790/anthropic")` or `ANTHROPIC_BASE_URL=http://127.0.0.1:8790/anthropic` |
| Google Gen AI | `genai.Client(http_options=types.HttpOptions(base_url="http://127.0.0.1:8790/gemini"))` |
| curl / anything else | Replace `https://api.openai.com` with `http://127.0.0.1:8790/openai` (and so on) in the URL. |

## Audit log and stats

The audit log is a JSON Lines file, one record per forwarded request:

```json
{"ts":"2026-11-30T07:37:54Z","route":"/openai","method":"POST","path":"/openai/v1/chat/completions","status":200,"masked":{"email":1,"tckn":1},"duration_ms":1}
```

| Field | Meaning |
|---|---|
| `ts` | Time the upstream answered (UTC). |
| `route` | Prefix of the matched route. |
| `method`, `path` | HTTP method and path, without the query string (Gemini puts API keys there). |
| `status` | Upstream status code. |
| `masked` | Number of masked occurrences per detector id or rule name. |
| `unmasked_body` | Present and `true` only if a non-JSON body was forwarded unscanned. |
| `duration_ms` | Time until the upstream's response headers arrived. |

Values, placeholders, headers and query strings are never written. Requests
refused by redactly (400, 413, 415) and requests that failed to reach the
upstream are not in the audit log; they are counted in `/_redactly/stats`.

Endpoints of the proxy itself (not forwarded):

| Path | Content |
|---|---|
| `GET /_redactly/stats` | JSON: `started`, `requests`, `requests_masked`, `masked` (by type), `restored`, `rejected`, `upstream_errors`, since the proxy started. |
| `GET /_redactly/health` | `{"status":"ok"}` |

`redactly stats` reads the audit log (default `audit.path`) and prints the
totals; `--json` prints them as JSON.

## Mapping files

`redactly mask` writes the mapping as JSON:

```json
{
  "version": 1,
  "entries": [
    { "placeholder": "<EMAIL_1>", "value": "ayse@ornek.com.tr", "type": "email" }
  ]
}
```

The file contains the real values. On Unix it is created with mode `0600`,
and it is replaced atomically (written to a temporary file, then renamed).
Treat it like the original data.

If the input of `mask` already contains a placeholder that the existing
mapping would restore (for example, a file that was masked before), `mask`
stops with exit code 2 instead of producing output that would not round-trip.
Use a new mapping file in that case.

## Security notes

- Keep the proxy on `127.0.0.1`. It has no authentication of its own, and the
  requests that pass through it carry your API keys.
- The per-request mapping lives in memory only for the duration of the
  request. The proxy never writes values to disk; the audit log contains
  counts only.
- Logs never contain request headers, query strings, values or placeholders.
- Upstream TLS uses rustls with the bundled Mozilla root certificates. There
  is no option to skip certificate checks.
- Outgoing connections honour the usual `HTTPS_PROXY` / `HTTP_PROXY` /
  `NO_PROXY` environment variables.
