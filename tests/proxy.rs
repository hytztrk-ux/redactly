//! End-to-end tests: client -> redactly proxy (the real binary) -> local
//! mock upstream. They prove that the upstream never sees the raw values
//! and that the client gets them back, for plain JSON and for streams.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Router;
use common::{client, Captured, Log, Proxy};
use serde_json::{json, Value};

const INPUT: &str = "Müşteri Ayşe Yılmaz, TC 10000000146, tel +90 532 123 45 67, \
e-posta ayse.yilmaz@örnek.com.tr, IBAN TR33 0006 1005 1978 6457 8413 26, \
kart 4111 1111 1111 1111, sunucu 10.20.30.40, anahtar sk-proj-abcdefghijklmnopqrstuvwxyz0123456789.";

const RAW: &[&str] = &[
    "10000000146",
    "+90 532 123 45 67",
    "ayse.yilmaz@örnek.com.tr",
    "TR33 0006 1005 1978 6457 8413 26",
    "4111 1111 1111 1111",
    "10.20.30.40",
    "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789",
];

const AUTH: &str = "Bearer sk-test-THISISTHECLIENTKEY0000000000";

struct Upstream {
    base: String,
    log: Log,
}

impl Upstream {
    fn requests(&self) -> Vec<Captured> {
        self.log.lock().unwrap().clone()
    }
}

async fn start_upstream() -> Upstream {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new().fallback(mock).with_state(log.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Upstream {
        base: format!("http://{addr}"),
        log,
    }
}

/// Splits text into pieces of three characters (so placeholders get cut).
fn pieces(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(3).map(|c| c.iter().collect()).collect()
}

/// Sends `data` in 7-byte chunks with small pauses, ignoring event and
/// UTF-8 boundaries on purpose.
fn chunked_sse(data: String) -> Response {
    let bytes = data.into_bytes();
    let chunks: Vec<Bytes> = bytes.chunks(7).map(Bytes::copy_from_slice).collect();
    let stream = futures_util::stream::unfold(chunks.into_iter(), |mut it| async move {
        let next = it.next()?;
        tokio::time::sleep(Duration::from_millis(1)).await;
        Some((Ok::<Bytes, std::io::Error>(next), it))
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(stream))
        .unwrap()
}

fn last_text(v: &Value) -> String {
    if let Some(msgs) = v["messages"].as_array() {
        let c = &msgs.last().unwrap()["content"];
        if let Some(s) = c.as_str() {
            return s.to_string();
        }
        return c[0]["text"].as_str().unwrap_or("").to_string();
    }
    v["contents"][0]["parts"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

async fn mock(State(log): State<Log>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap()
        .to_vec();
    log.lock().unwrap().push(Captured {
        method: parts.method.to_string(),
        uri: parts.uri.to_string(),
        headers: parts
            .headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
            .collect(),
        body: body.clone(),
    });
    let path = parts.uri.path();
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let text = last_text(&v);
    match path {
        "/v1/chat/completions" if v["stream"] == true => {
            let mut s = String::new();
            for p in pieces(&text) {
                let ev = json!({"id": "c1", "object": "chat.completion.chunk",
                    "choices": [{"index": 0, "delta": {"content": p}, "finish_reason": null}]});
                s.push_str(&format!("data: {ev}\n\n"));
            }
            s.push_str("data: {\"id\":\"c1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n");
            s.push_str("data: [DONE]\n\n");
            chunked_sse(s)
        }
        "/v1/chat/completions" => {
            let resp = json!({"id": "c1", "object": "chat.completion", "model": v["model"],
                "choices": [{"index": 0, "message": {"role": "assistant", "content": format!("Echo: {text}")},
                "finish_reason": "stop"}], "usage": {"prompt_tokens": 12, "completion_tokens": 34}});
            (
                [(header::CONTENT_TYPE, "application/json")],
                resp.to_string(),
            )
                .into_response()
        }
        "/v1/messages" => {
            let ev = |t: &str, d: Value| format!("event: {t}\r\ndata: {d}\r\n\r\n");
            let mut s = ev(
                "message_start",
                json!({"type": "message_start", "message": {"id": "m1", "content": []}}),
            );
            s += &ev(
                "content_block_start",
                json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            );
            for p in pieces(&text) {
                s += &ev(
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": p}}),
                );
            }
            s += &ev(
                "content_block_stop",
                json!({"type": "content_block_stop", "index": 0}),
            );
            s += &ev("message_stop", json!({"type": "message_stop"}));
            chunked_sse(s)
        }
        p if p.ends_with(":streamGenerateContent") => {
            let mut s = String::new();
            for p in pieces(&text) {
                let ev = json!({"candidates": [{"content": {"parts": [{"text": p}], "role": "model"}, "index": 0}]});
                s.push_str(&format!("data: {ev}\r\n\r\n"));
            }
            chunked_sse(s)
        }
        "/escaped" => {
            let resp = json!({"answer": format!("Echo: {text}")}).to_string();
            let escaped = resp.replace('<', "\\u003c").replace('>', "\\u003e");
            (
                [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
                escaped,
            )
                .into_response()
        }
        "/plain" => ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response(),
        "/binary" => ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response(),
        _ => (axum::http::StatusCode::NOT_FOUND, "no such mock path").into_response(),
    }
}

fn config(upstream: &str, extra: &str) -> String {
    format!(
        r#"
[proxy]
{extra}
[[route]]
prefix = "/openai"
upstream = "{upstream}"

[[route]]
prefix = "/anthropic"
upstream = "{upstream}"

[[route]]
prefix = "/gemini"
upstream = "{upstream}"

[[route]]
prefix = "/down"
upstream = "http://127.0.0.1:9"

[audit]
path = "logs/audit.jsonl"
"#
    )
}

fn assert_no_raw(what: &str, data: &str) {
    for raw in RAW {
        assert!(
            !data.contains(raw),
            "{what} contains raw value {raw:?}:\n{data}"
        );
    }
}

fn openai_request(stream: bool) -> Value {
    json!({
        "model": "gpt-4o-mini",
        "stream": stream,
        "messages": [
            {"role": "system", "content": "You are a helpful assistant."},
            {"role": "user", "content": INPUT}
        ]
    })
}

/// Concatenates the text of an SSE response, using `extract` per event.
fn sse_text(body: &str, extract: impl Fn(&Value) -> Option<String>) -> String {
    let mut out = String::new();
    for line in body.lines() {
        if let Some(d) = line.strip_prefix("data: ") {
            if let Ok(v) = serde_json::from_str::<Value>(d) {
                if let Some(t) = extract(&v) {
                    out.push_str(&t);
                }
            }
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_json_round_trip() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);

    let resp = client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .header("authorization", AUTH)
        .json(&openai_request(false))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(
        v["choices"][0]["message"]["content"],
        format!("Echo: {INPUT}")
    );
    assert_eq!(v["usage"]["completion_tokens"], 34);

    let reqs = up.requests();
    assert_eq!(reqs.len(), 1);
    let sent = String::from_utf8(reqs[0].body.clone()).unwrap();
    assert_no_raw("upstream request", &sent);
    let sent_v: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent_v["model"], "gpt-4o-mini");
    assert_eq!(
        sent_v["messages"][1]["content"],
        "Müşteri Ayşe Yılmaz, TC <TCKN_1>, tel <PHONE_1>, e-posta <EMAIL_1>, IBAN <IBAN_1>, \
kart <CARD_1>, sunucu <IP_1>, anahtar <SECRET_1>."
    );
    assert_eq!(reqs[0].uri, "/v1/chat/completions");
    assert_eq!(reqs[0].header("authorization"), Some(AUTH));
    assert_eq!(reqs[0].header("accept-encoding"), Some("identity"));

    let log = proxy.log();
    assert!(
        !log.contains("THISISTHECLIENTKEY"),
        "auth leaked into the log:\n{log}"
    );
    assert_no_raw("proxy log", &log);
    assert!(
        log.contains("POST /openai/v1/chat/completions -> 200"),
        "{log}"
    );
    assert!(log.contains("tckn=1"), "{log}");

    let audit = std::fs::read_to_string(dir.path().join("logs/audit.jsonl")).unwrap();
    assert_no_raw("audit log", &audit);
    assert!(!audit.contains("THISISTHECLIENTKEY"));
    assert!(
        !audit.contains("<TCKN_1>"),
        "placeholders are not written either"
    );
    let rec: Value = serde_json::from_str(audit.lines().next().unwrap()).unwrap();
    assert_eq!(rec["route"], "/openai");
    assert_eq!(rec["status"], 200);
    assert_eq!(
        rec["masked"],
        json!({"card": 1, "email": 1, "iban": 1, "ipv4": 1, "phone_tr": 1, "secret": 1, "tckn": 1})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_stream_round_trip() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let resp = client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .header("authorization", AUTH)
        .json(&openai_request(true))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "text/event-stream");
    let body = resp.text().await.unwrap();
    let text = sse_text(&body, |v| {
        v["choices"][0]["delta"]["content"]
            .as_str()
            .map(String::from)
    });
    assert_eq!(text, INPUT);
    assert!(body.ends_with("data: [DONE]\n\n"));
    assert_no_raw(
        "upstream request",
        &String::from_utf8(up.requests()[0].body.clone()).unwrap(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn anthropic_stream_round_trip() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let req = json!({
        "model": "test-model",
        "max_tokens": 256,
        "stream": true,
        "messages": [{"role": "user", "content": [{"type": "text", "text": INPUT}]}]
    });
    let resp = client()
        .post(format!("{}/anthropic/v1/messages", proxy.base))
        .header("x-api-key", "sk-ant-api03-CLIENTKEYCLIENTKEYCLIENTKEY")
        .header("anthropic-version", "2023-06-01")
        .json(&req)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body = resp.text().await.unwrap();
    // Every event keeps its `event:` line and CRLF line endings.
    for block in body.split("\r\n\r\n").filter(|b| !b.is_empty()) {
        assert!(block.starts_with("event: "), "{block:?}");
    }
    let text = sse_text(&body, |v| v["delta"]["text"].as_str().map(String::from));
    assert_eq!(text, INPUT);
    let r = &up.requests()[0];
    assert_eq!(
        r.header("x-api-key"),
        Some("sk-ant-api03-CLIENTKEYCLIENTKEYCLIENTKEY")
    );
    assert_eq!(r.header("anthropic-version"), Some("2023-06-01"));
    assert_no_raw(
        "upstream request",
        &String::from_utf8(r.body.clone()).unwrap(),
    );
    assert!(!proxy.log().contains("CLIENTKEY"));
}

#[tokio::test(flavor = "multi_thread")]
async fn gemini_stream_keeps_query_string() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let req = json!({"contents": [{"role": "user", "parts": [{"text": INPUT}]}]});
    let resp = client()
        .post(format!(
            "{}/gemini/v1beta/models/gemini-flash:streamGenerateContent?alt=sse&key=GEMINIKEY123",
            proxy.base
        ))
        .json(&req)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body = resp.text().await.unwrap();
    let text = sse_text(&body, |v| {
        v["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .map(String::from)
    });
    assert_eq!(text, INPUT);
    let r = &up.requests()[0];
    assert_eq!(
        r.uri,
        "/v1beta/models/gemini-flash:streamGenerateContent?alt=sse&key=GEMINIKEY123"
    );
    let log = proxy.log();
    assert!(
        !log.contains("GEMINIKEY123"),
        "query string leaked into the log:\n{log}"
    );
    let audit = std::fs::read_to_string(dir.path().join("logs/audit.jsonl")).unwrap();
    assert!(!audit.contains("GEMINIKEY123"));
}

#[tokio::test(flavor = "multi_thread")]
async fn escaped_placeholders_in_json_are_restored() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let resp = client()
        .post(format!("{}/openai/escaped", proxy.base))
        .json(&json!({"messages": [{"role": "user", "content": INPUT}]}))
        .send()
        .await
        .unwrap();
    let body = resp.text().await.unwrap();
    let v: Value = serde_json::from_str(&body).expect("still valid JSON");
    assert_eq!(v["answer"], format!("Echo: {INPUT}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn literal_placeholder_in_the_prompt_survives() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let prompt = "Fill the template <EMAIL_1> for ali@example.com";
    let resp = client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .json(&json!({"messages": [{"role": "user", "content": prompt}]}))
        .send()
        .await
        .unwrap();
    let v: Value = resp.json().await.unwrap();
    assert_eq!(
        v["choices"][0]["message"]["content"],
        format!("Echo: {prompt}")
    );
    let sent: Value = serde_json::from_slice(&up.requests()[0].body).unwrap();
    assert_eq!(
        sent["messages"][0]["content"],
        "Fill the template <EMAIL_1> for <EMAIL_2>"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_text_bodies_are_masked_and_restored() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let resp = client()
        .post(format!("{}/openai/plain", proxy.base))
        .header("content-type", "text/plain; charset=utf-8")
        .body(INPUT)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.text().await.unwrap(), INPUT);
    assert_no_raw(
        "upstream request",
        &String::from_utf8(up.requests()[0].body.clone()).unwrap(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_without_personal_data_pass_through_unchanged() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let raw = "{ \"messages\" : [ {\"role\":\"user\",\"content\":\"Merhaba dünya\"} ] }";
    let resp = client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .header("content-type", "application/json")
        .body(raw)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    // Byte for byte, including the odd spacing.
    assert_eq!(up.requests()[0].body, raw.as_bytes());
}

#[tokio::test(flavor = "multi_thread")]
async fn non_json_bodies_are_rejected_by_default() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let resp = client()
        .post(format!("{}/openai/binary", proxy.base))
        .header("content-type", "application/octet-stream")
        .body(INPUT.as_bytes().to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 415);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(v["error"]["type"], "redactly_error");
    assert!(up.requests().is_empty(), "nothing may reach the upstream");

    let resp = client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .header("content-type", "application/json")
        .body("{\"messages\": [")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400);
    assert!(up.requests().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn non_json_bodies_can_be_forwarded_when_configured() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(
        dir.path(),
        &config(&up.base, "non_json = \"forward\""),
        None,
    );
    let data: Vec<u8> = (0u8..=255).collect();
    let resp = client()
        .post(format!("{}/openai/binary", proxy.base))
        .header("content-type", "application/octet-stream")
        .body(data.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.bytes().await.unwrap().to_vec(), data);
    let audit = std::fs::read_to_string(dir.path().join("logs/audit.jsonl")).unwrap();
    assert!(audit.contains("\"unmasked_body\":true"), "{audit}");
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_unknown_route_and_unreachable_upstream() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    let resp = client()
        .get(format!("{}/nowhere/v1/models", proxy.base))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 404);
    let resp = client()
        .post(format!("{}/down/v1/chat/completions", proxy.base))
        .json(&openai_request(false))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 502);
    let v: Value = resp.json().await.unwrap();
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("unreachable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn stats_endpoint_counts_types() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), None);
    for stream in [false, true] {
        let r = client()
            .post(format!("{}/openai/v1/chat/completions", proxy.base))
            .json(&openai_request(stream))
            .send()
            .await
            .unwrap();
        r.bytes().await.unwrap();
    }
    let health: Value = client()
        .get(format!("{}/_redactly/health", proxy.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["status"], "ok");
    let stats: Value = client()
        .get(format!("{}/_redactly/stats", proxy.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stats["requests"], 2);
    assert_eq!(stats["requests_masked"], 2);
    assert_eq!(stats["masked"]["tckn"], 2);
    assert_eq!(stats["masked"]["email"], 2);
    assert_eq!(stats["restored"], 14);
    assert!(
        up.requests().len() == 2,
        "internal endpoints are not forwarded"
    );

    // The `stats` command reads the same numbers from the audit log.
    let out = common::run(dir.path(), &["stats", "--json"], None);
    assert!(out.status.success(), "{}", common::stderr(&out));
    let s: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s["requests"], 2);
    assert_eq!(s["masked"]["iban"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn turkish_log_lines() {
    let up = start_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let proxy = Proxy::start(dir.path(), &config(&up.base, ""), Some("tr"));
    client()
        .post(format!("{}/openai/v1/chat/completions", proxy.base))
        .json(&openai_request(false))
        .send()
        .await
        .unwrap();
    let log = proxy.log();
    assert!(log.contains("dinliyor"), "{log}");
    assert!(log.contains("maskelendi: "), "{log}");
}
