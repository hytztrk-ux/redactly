//! Restoring placeholders in a server-sent events (SSE) stream.
//!
//! Streaming APIs send the answer as many small JSON events, so a
//! placeholder can arrive in pieces: `"Contact <EMA"` in one event and
//! `"IL_1> today"` in the next. The restorer works on whole events:
//!
//! 1. Bytes are buffered until an event is complete (blank line).
//! 2. Each string in the event's JSON is unmasked.
//! 3. If a string ends with something that could be the start of a known
//!    placeholder, that tail is cut off and the event is held back.
//! 4. When the next event arrives with a string at the same place (same
//!    JSON path and same `index` fields), the tail is moved to the front of
//!    that string and the held event is sent. If the next event belongs to
//!    a parallel stream (another choice with a different `index`), the
//!    tail keeps waiting and later events queue up behind it, so the order
//!    of events never changes. Otherwise the tail is put back where it was
//!    and the held event is sent as is.
//!
//! Events that need no change are forwarded byte for byte.

use std::collections::VecDeque;
use std::sync::Arc;

use serde_json::Value;

use crate::mask::Session;

/// Give up buffering (and pass bytes through) if a single event grows past this.
const MAX_EVENT: usize = 16 * 1024 * 1024;

struct Event {
    original: Vec<u8>,
    lines: Vec<String>,
    data_pos: usize,
    value: Value,
    crlf: bool,
    terminated: bool,
    modified: bool,
}

struct Queued {
    event: Event,
    /// (stream key, JSON pointer, cut-off tail)
    tails: Vec<(String, String, String)>,
}

/// More queued events than this and the oldest tails are given up on.
const MAX_QUEUED: usize = 64;

pub struct SseRestorer {
    session: Arc<Session>,
    buf: Vec<u8>,
    scanned: usize,
    queue: VecDeque<Queued>,
    passthrough: bool,
    /// Number of placeholders restored so far.
    pub restored: usize,
}

impl SseRestorer {
    pub fn new(session: Arc<Session>) -> SseRestorer {
        SseRestorer {
            session,
            buf: Vec::new(),
            scanned: 0,
            queue: VecDeque::new(),
            passthrough: false,
            restored: 0,
        }
    }

    /// Feeds a chunk from upstream; returns the bytes that can go to the
    /// client now.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        if self.passthrough {
            out.extend_from_slice(chunk);
            return out;
        }
        self.buf.extend_from_slice(chunk);
        while let Some(end) = find_event_end(&self.buf, self.scanned) {
            let raw: Vec<u8> = self.buf.drain(..end).collect();
            self.scanned = 0;
            self.process(raw, true, &mut out);
        }
        self.scanned = self.buf.len().saturating_sub(2);
        if self.buf.len() > MAX_EVENT {
            self.resolve(None);
            self.drain(&mut out);
            out.append(&mut self.buf);
            self.passthrough = true;
        }
        out
    }

    /// Called when upstream is done; returns everything still buffered.
    pub fn finish(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let raw = std::mem::take(&mut self.buf);
            self.process(raw, false, &mut out);
        }
        self.resolve(None);
        self.drain(&mut out);
        out
    }

    fn process(&mut self, raw: Vec<u8>, terminated: bool, out: &mut Vec<u8>) {
        let Some(mut event) = parse_event(raw.clone(), terminated) else {
            // Not a JSON event (comment, keep-alive, `[DONE]`, plain text):
            // every waiting tail goes back where it came from.
            self.resolve(None);
            self.drain(out);
            match std::str::from_utf8(&raw)
                .ok()
                .and_then(|t| self.session.unmask(t))
            {
                Some((text, n)) => {
                    self.restored += n;
                    out.extend_from_slice(text.as_bytes());
                }
                None => out.extend_from_slice(&raw),
            }
            return;
        };
        let strings = string_paths(&event.value);
        self.resolve(Some((&mut event, &strings)));

        let mut tails = Vec::new();
        for (key, ptr) in strings {
            let Some(Value::String(s)) = event.value.pointer_mut(&ptr) else {
                continue;
            };
            if let Some((text, n)) = self.session.unmask(s) {
                *s = text;
                self.restored += n;
                event.modified = true;
            }
            let k = self.session.pending_suffix_len(s);
            if k > 0 {
                let tail = s.split_off(s.len() - k);
                tails.push((key, ptr, tail));
            }
        }
        self.queue.push_back(Queued { event, tails });
        while self.queue.len() > MAX_QUEUED {
            if let Some(front) = self.queue.front_mut() {
                restore_in_place(front);
            }
            self.drain(out);
        }
        self.drain(out);
    }

    /// Settles waiting tails against the next event: a tail whose stream
    /// continues in `next` moves there; a tail whose stream has a parallel
    /// stream in `next` (another choice or candidate) keeps waiting; every
    /// other tail goes back into its own event.
    fn resolve(&mut self, mut next: Option<(&mut Event, &Vec<(String, String)>)>) {
        for q in self.queue.iter_mut() {
            let mut keep = Vec::new();
            for (key, ptr, tail) in q.tails.drain(..) {
                let mut moved = false;
                let mut parallel = false;
                if let Some((ev, strings)) = next.as_mut() {
                    if let Some((_, p)) = strings.iter().find(|(k, _)| *k == key) {
                        if let Some(Value::String(s)) = ev.value.pointer_mut(p) {
                            s.insert_str(0, &tail);
                            ev.modified = true;
                            q.event.modified = true;
                            moved = true;
                        }
                    } else {
                        let shape = key_shape(&key);
                        parallel = strings.iter().any(|(k, _)| key_shape(k) == shape);
                    }
                }
                if moved {
                    continue;
                }
                if parallel {
                    keep.push((key, ptr, tail));
                } else if let Some(Value::String(s)) = q.event.value.pointer_mut(&ptr) {
                    s.push_str(&tail);
                }
            }
            q.tails = keep;
        }
    }

    /// Sends every event at the front of the queue that is not waiting.
    fn drain(&mut self, out: &mut Vec<u8>) {
        while self.queue.front().is_some_and(|q| q.tails.is_empty()) {
            if let Some(q) = self.queue.pop_front() {
                emit(&q.event, out);
            }
        }
    }
}

fn restore_in_place(q: &mut Queued) {
    for (_, ptr, tail) in q.tails.drain(..) {
        if let Some(Value::String(s)) = q.event.value.pointer_mut(&ptr) {
            s.push_str(&tail);
        }
    }
}

/// A stream key without the values of its index fields:
/// `/choices/0[index=1]/delta/content` becomes `/choices/0[index]/delta/content`.
fn key_shape(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut skipping = false;
    for c in key.chars() {
        if skipping {
            if c == ']' {
                skipping = false;
                out.push(c);
            }
            continue;
        }
        if c == '=' {
            skipping = true;
            continue;
        }
        out.push(c);
    }
    out
}

fn find_event_end(buf: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while i < buf.len() {
        if buf[i] == b'\n' {
            if i + 1 < buf.len() && buf[i + 1] == b'\n' {
                return Some(i + 2);
            }
            if i + 2 < buf.len() && buf[i + 1] == b'\r' && buf[i + 2] == b'\n' {
                return Some(i + 3);
            }
        }
        i += 1;
    }
    None
}

fn parse_event(raw: Vec<u8>, terminated: bool) -> Option<Event> {
    let text = std::str::from_utf8(&raw).ok()?;
    let crlf = text.contains("\r\n");
    let body = text.trim_end_matches(['\r', '\n']);
    let mut lines = Vec::new();
    let mut data = Vec::new();
    let mut data_pos = None;
    for line in body.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line == "data" || line.starts_with("data:") {
            let v = line.strip_prefix("data").unwrap_or("");
            let v = v.strip_prefix(':').unwrap_or(v);
            data.push(v.strip_prefix(' ').unwrap_or(v).to_string());
            if data_pos.is_none() {
                data_pos = Some(lines.len());
                lines.push(String::new());
            }
        } else {
            lines.push(line.to_string());
        }
    }
    let data_pos = data_pos?;
    let joined = data.join("\n");
    let value: Value = serde_json::from_str(&joined).ok()?;
    if !matches!(value, Value::Object(_) | Value::Array(_)) {
        return None;
    }
    Some(Event {
        original: raw,
        lines,
        data_pos,
        value,
        crlf,
        terminated,
        modified: false,
    })
}

fn emit(ev: &Event, out: &mut Vec<u8>) {
    if !ev.modified {
        out.extend_from_slice(&ev.original);
        return;
    }
    let eol = if ev.crlf { "\r\n" } else { "\n" };
    for (i, line) in ev.lines.iter().enumerate() {
        if i == ev.data_pos {
            out.extend_from_slice(b"data: ");
            out.extend_from_slice(
                serde_json::to_string(&ev.value)
                    .unwrap_or_default()
                    .as_bytes(),
            );
        } else {
            out.extend_from_slice(line.as_bytes());
        }
        out.extend_from_slice(eol.as_bytes());
    }
    if ev.terminated {
        out.extend_from_slice(eol.as_bytes());
    }
}

/// Every string in the document as (stream key, JSON pointer). The key is
/// the pointer plus the values of any `index` / `*_index` fields on the way,
/// so that text from different choices or content blocks never mixes.
fn string_paths(v: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk(v, &mut String::new(), &mut String::new(), &mut out);
    out
}

fn walk(v: &Value, ptr: &mut String, key: &mut String, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(_) => out.push((key.clone(), ptr.clone())),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let (pl, kl) = (ptr.len(), key.len());
                ptr.push_str(&format!("/{i}"));
                key.push_str(&format!("/{i}"));
                walk(item, ptr, key, out);
                ptr.truncate(pl);
                key.truncate(kl);
            }
        }
        Value::Object(map) => {
            let mut ann = String::new();
            for (k, val) in map {
                if (k == "index" || k.ends_with("_index")) && val.is_number() {
                    ann.push_str(&format!("[{k}={val}]"));
                }
            }
            for (k, item) in map {
                let (pl, kl) = (ptr.len(), key.len());
                let esc = k.replace('~', "~0").replace('/', "~1");
                ptr.push('/');
                ptr.push_str(&esc);
                key.push_str(&ann);
                key.push('/');
                key.push_str(&esc);
                walk(item, ptr, key, out);
                ptr.truncate(pl);
                key.truncate(kl);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{Engine, Settings};

    fn session(text: &str) -> (Arc<Session>, String) {
        let e = Engine::new(&Settings::default()).unwrap();
        let mut s = Session::new();
        let masked = s.mask(&e, text).unwrap();
        (Arc::new(s), masked)
    }

    /// Runs `input` through a restorer, split into chunks at `cuts`.
    fn run(session: &Arc<Session>, input: &[u8], cuts: &[usize]) -> Vec<u8> {
        let mut r = SseRestorer::new(session.clone());
        let mut out = Vec::new();
        let mut last = 0;
        for &c in cuts {
            out.extend(r.push(&input[last..c]));
            last = c;
        }
        out.extend(r.push(&input[last..]));
        out.extend(r.finish());
        out
    }

    /// Concatenates the text deltas of an OpenAI-style stream per choice index.
    fn openai_text(out: &[u8], choice: u64) -> String {
        let text = String::from_utf8(out.to_vec()).unwrap();
        let mut acc = String::new();
        for line in text.lines() {
            if let Some(d) = line.strip_prefix("data: ") {
                if let Ok(v) = serde_json::from_str::<Value>(d) {
                    for c in v["choices"].as_array().unwrap() {
                        if c["index"] == choice {
                            acc.push_str(c["delta"]["content"].as_str().unwrap_or(""));
                        }
                    }
                }
            }
        }
        acc
    }

    fn openai_stream(pieces: &[(u64, &str)]) -> Vec<u8> {
        let mut s = String::new();
        for (idx, p) in pieces {
            let ev = serde_json::json!({"id": "c1", "object": "chat.completion.chunk",
                "choices": [{"index": idx, "delta": {"content": p}, "finish_reason": null}]});
            s.push_str(&format!("data: {ev}\n\n"));
        }
        s.push_str("data: {\"id\":\"c1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n");
        s.push_str("data: [DONE]\n\n");
        s.into_bytes()
    }

    #[test]
    fn placeholder_split_across_events_every_way() {
        let (sess, masked) = session("ali@example.com");
        assert_eq!(masked, "<EMAIL_1>");
        let answer = "Write to <EMAIL_1> today, or <EMAIL_1>.";
        // Split the answer text into two events at every character.
        for cut in 0..=answer.len() {
            let input = openai_stream(&[(0, &answer[..cut]), (0, &answer[cut..])]);
            let out = run(&sess, &input, &[]);
            assert_eq!(
                openai_text(&out, 0),
                "Write to ali@example.com today, or ali@example.com.",
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn placeholder_one_character_per_event() {
        let (sess, _) = session("ali@example.com");
        let answer = "a<EMAIL_1>b<EM<EMAIL_1>";
        let pieces: Vec<(u64, String)> = answer.chars().map(|c| (0, c.to_string())).collect();
        let refs: Vec<(u64, &str)> = pieces.iter().map(|(i, s)| (*i, s.as_str())).collect();
        let input = openai_stream(&refs);
        let out = run(&sess, &input, &[]);
        assert_eq!(openai_text(&out, 0), "aali@example.comb<EMali@example.com");
    }

    #[test]
    fn arbitrary_byte_chunking_gives_same_result() {
        let (sess, _) = session("ali@example.com +90 532 123 45 67");
        let input = openai_stream(&[
            (0, "Hi <EMA"),
            (0, "IL_1>, call <PHO"),
            (0, "NE_1> ğüş"),
            (0, " done"),
        ]);
        let whole = run(&sess, &input, &[]);
        assert_eq!(
            openai_text(&whole, 0),
            "Hi ali@example.com, call +90 532 123 45 67 ğüş done"
        );
        for cut in 1..input.len() {
            assert_eq!(run(&sess, &input, &[cut]), whole, "cut at byte {cut}");
        }
        let all: Vec<usize> = (1..input.len()).collect();
        assert_eq!(run(&sess, &input, &all), whole, "one byte at a time");
    }

    #[test]
    fn choices_do_not_mix() {
        let (sess, _) = session("ali@example.com");
        let input = openai_stream(&[(0, "A <EMAIL"), (1, "B <EMAIL"), (0, "_1>"), (1, "_1>")]);
        let out = run(&sess, &input, &[]);
        assert_eq!(openai_text(&out, 0), "A ali@example.com");
        assert_eq!(openai_text(&out, 1), "B ali@example.com");
    }

    #[test]
    fn interleaved_choices_with_a_dangling_tail_keep_event_order() {
        let (sess, _) = session("ali@example.com");
        // Choice 0 ends with "<EM" that never completes; choice 1 keeps going.
        let input = openai_stream(&[(0, "A <EM"), (1, "B <EMAIL"), (1, "_1>"), (0, "!")]);
        let out = run(&sess, &input, &[]);
        assert_eq!(openai_text(&out, 0), "A <EM!");
        assert_eq!(openai_text(&out, 1), "B ali@example.com");
        // Events come out in the order they went in.
        let text = String::from_utf8(out).unwrap();
        let order: Vec<u64> = text
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .filter_map(|d| serde_json::from_str::<Value>(d).ok())
            .filter_map(|v| {
                v["choices"][0]["delta"]["content"]
                    .as_str()
                    .map(|_| v["choices"][0]["index"].as_u64().unwrap())
            })
            .collect();
        assert_eq!(order, [0, 1, 1, 0]);
    }

    #[test]
    fn key_shape_drops_index_values() {
        assert_eq!(
            key_shape("/choices/0[index=1]/delta/content"),
            "/choices/0[index]/delta/content"
        );
        assert_eq!(
            key_shape("[index=0][content_index=2]/delta"),
            "[index][content_index]/delta"
        );
    }

    #[test]
    fn dangling_prefix_is_returned_unchanged() {
        let (sess, _) = session("ali@example.com");
        let input = openai_stream(&[(0, "x < y and <EM")]);
        let out = run(&sess, &input, &[]);
        assert_eq!(openai_text(&out, 0), "x < y and <EM");
    }

    #[test]
    fn untouched_stream_is_byte_identical() {
        let (sess, _) = session("ali@example.com");
        let input = openai_stream(&[(0, "Hello"), (0, " world")]);
        let mut with_comments = b": keep-alive\n\nevent: ping\ndata: {}\n\n".to_vec();
        with_comments.extend(input);
        with_comments.extend(b"data: {\"partial\":"); // unterminated trailing data
        assert_eq!(run(&sess, &with_comments, &[7, 30]), with_comments);
    }

    #[test]
    fn anthropic_stream_with_crlf_and_event_lines() {
        let (sess, _) = session("10000000146");
        let ev = |t: &str, d: &str| format!("event: {t}\r\ndata: {d}\r\n\r\n");
        let mut s = String::new();
        s += &ev(
            "message_start",
            r#"{"type":"message_start","message":{"id":"m1","content":[]}}"#,
        );
        s += &ev(
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        );
        s += &ev(
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Kimlik <TC"}}"#,
        );
        s += &ev(
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"KN_1> doğrulandı"}}"#,
        );
        s += &ev(
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#,
        );
        s += &ev("message_stop", r#"{"type":"message_stop"}"#);
        let out = String::from_utf8(run(&sess, s.as_bytes(), &[])).unwrap();
        let mut text = String::new();
        for block in out.split("\r\n\r\n").filter(|b| !b.is_empty()) {
            let mut lines = block.split("\r\n");
            assert!(lines.next().unwrap().starts_with("event: "), "{block}");
            let data = lines.next().unwrap().strip_prefix("data: ").unwrap();
            let v: Value = serde_json::from_str(data).unwrap();
            if let Some(t) = v["delta"]["text"].as_str() {
                text.push_str(t);
            }
        }
        assert_eq!(text, "Kimlik 10000000146 doğrulandı");
    }

    #[test]
    fn gemini_stream_and_value_with_quotes() {
        // A custom value with characters that need JSON escaping.
        let e = Engine::new(&Settings {
            rules: vec![crate::detect::RuleSpec {
                name: "code".into(),
                label: "CODE".into(),
                pattern: r#"Q"\\[0-9]+"#.into(),
            }],
            ..Settings::default()
        })
        .unwrap();
        let mut s = Session::new();
        assert_eq!(s.mask(&e, r#"Q"\42"#).unwrap(), "<CODE_1>");
        let sess = Arc::new(s);
        let ev = |t: &str| {
            let v = serde_json::json!({"candidates":[{"content":{"parts":[{"text": t}],"role":"model"},"index":0}]});
            format!("data: {v}\r\n\r\n")
        };
        let input = format!("{}{}", ev("code <CO"), ev("DE_1>!"));
        let out = String::from_utf8(run(&sess, input.as_bytes(), &[])).unwrap();
        let mut text = String::new();
        for block in out.split("\r\n\r\n").filter(|b| !b.is_empty()) {
            let v: Value = serde_json::from_str(block.strip_prefix("data: ").unwrap()).unwrap();
            text.push_str(
                v["candidates"][0]["content"]["parts"][0]["text"]
                    .as_str()
                    .unwrap(),
            );
        }
        assert_eq!(text, r#"code Q"\42!"#);
    }
}
