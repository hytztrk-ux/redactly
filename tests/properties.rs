//! Randomised checks with a fixed seed (no extra dependencies): mask then
//! unmask is byte-identical, masked JSON stays valid JSON, and a stream
//! restores to the same text however it is chunked.

use std::sync::Arc;

use redactly::detect::{Engine, Settings};
use redactly::json::{mask_value, unmask_value, DEFAULT_SKIP_KEYS};
use redactly::mask::Session;
use redactly::sse::SseRestorer;
use serde_json::{json, Value};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const VALUES: &[&str] = &[
    "10000000146",
    "ayse@örnek.com.tr",
    "ali.veli+42@example.com",
    "+90 532 123 45 67",
    "0212 555 01 01",
    "+1 415 555 2671",
    "TR33 0006 1005 1978 6457 8413 26",
    "DE89370400440532013000",
    "4111 1111 1111 1111",
    "378282246310005",
    "192.168.10.20",
    "2001:db8::1",
    "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789",
    "AKIAIOSFODNN7EXAMPLE",
];

const FILLER: &[&str] = &[
    " ",
    ", ",
    ". ",
    "\n",
    "\r\n",
    "\t",
    "(",
    ")",
    "\"",
    "'",
    ":",
    ";",
    "<",
    ">",
    "<EMAIL_1>",
    "<PHONE_",
    "<TCKN_7>",
    "merhaba",
    "dünya",
    "İstanbul",
    "ğüşıöç",
    "Çağrı",
    "—",
    "🙂",
    "12",
    "3.5",
    "x",
    "_",
    "-",
    "\\",
    "{",
    "}",
    "[",
    "]",
    "2026-11-30",
    "14:30",
];

fn random_text(rng: &mut Rng, parts: usize) -> String {
    let mut s = String::new();
    for _ in 0..parts {
        if rng.below(4) == 0 {
            s.push_str(rng.pick(VALUES));
        } else {
            s.push_str(rng.pick(FILLER));
        }
    }
    s
}

#[test]
fn mask_unmask_round_trip_random_texts() {
    let engine = Engine::new(&Settings::default()).unwrap();
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut masked_total = 0;
    for _ in 0..3000 {
        let parts = 1 + rng.below(30);
        let text = random_text(&mut rng, parts);
        let mut s = Session::new();
        s.reserve(&text);
        let masked = s.mask(&engine, &text).unwrap_or_else(|| text.clone());
        masked_total += s.total_masked();
        let back = s
            .unmask(&masked)
            .map(|x| x.0)
            .unwrap_or_else(|| masked.clone());
        assert_eq!(back, text, "masked was {masked:?}");
    }
    assert!(
        masked_total > 1000,
        "the generator should produce plenty of values"
    );
}

#[test]
fn every_planted_value_is_masked() {
    let engine = Engine::new(&Settings::default()).unwrap();
    let mut rng = Rng(42);
    let safe = [
        " ",
        ", ",
        "\n",
        " (",
        ") ",
        " \"",
        "\" ",
        " merhaba ",
        " ğüş ",
        ": ",
    ];
    for _ in 0..2000 {
        let v = rng.pick(VALUES);
        let text = format!("{}{v}{}", rng.pick(&safe), rng.pick(&safe));
        let mut s = Session::new();
        let masked = s.mask(&engine, &text).unwrap_or_default();
        assert!(!masked.contains(v), "{v:?} not masked in {text:?}");
    }
}

#[test]
fn masked_json_stays_valid_and_restores() {
    let engine = Engine::new(&Settings::default()).unwrap();
    let skip: Vec<String> = DEFAULT_SKIP_KEYS.iter().map(|s| s.to_string()).collect();
    let mut rng = Rng(7);
    for _ in 0..500 {
        let doc = json!({
            "model": "m",
            "messages": [
                {"role": "user", "content": random_text(&mut rng, 20)},
                {"role": "assistant", "content": [{"type": "text", "text": random_text(&mut rng, 10)}]}
            ],
            "n": 1.5e3,
            "tools": [{"function": {"arguments": format!("{{\"q\":\"{}\"}}", rng.pick(VALUES))}}]
        });
        let original = serde_json::to_string(&doc).unwrap();
        let mut v = doc.clone();
        let mut s = Session::new();
        mask_value(&mut v, &engine, &mut s, &skip);
        let wire = serde_json::to_string(&v).unwrap();
        let mut parsed: Value = serde_json::from_str(&wire).expect("masked body is valid JSON");
        unmask_value(&mut parsed, &s);
        assert_eq!(serde_json::to_string(&parsed).unwrap(), original);
    }
}

#[test]
fn streams_restore_identically_under_random_chunking() {
    let engine = Engine::new(&Settings::default()).unwrap();
    let mut rng = Rng(99);
    for round in 0..200 {
        let text = random_text(&mut rng, 25);
        let mut s = Session::new();
        s.reserve(&text);
        let masked = s.mask(&engine, &text).unwrap_or_else(|| text.clone());
        let session = Arc::new(s);

        // The "model" echoes the masked text in random-size pieces.
        let chars: Vec<char> = masked.chars().collect();
        let mut stream = String::new();
        let mut i = 0;
        while i < chars.len() {
            let n = 1 + rng.below(6);
            let piece: String = chars[i..(i + n).min(chars.len())].iter().collect();
            i += n;
            let ev = json!({"choices": [{"index": 0, "delta": {"content": piece}}]});
            stream.push_str(&format!("data: {ev}\n\n"));
        }
        stream.push_str("data: [DONE]\n\n");
        let bytes = stream.as_bytes();

        let mut r = SseRestorer::new(session.clone());
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < bytes.len() {
            let n = (1 + rng.below(40)).min(bytes.len() - pos);
            out.extend(r.push(&bytes[pos..pos + n]));
            pos += n;
        }
        out.extend(r.finish());

        let out = String::from_utf8(out).unwrap();
        let mut got = String::new();
        for line in out.lines() {
            if let Some(d) = line.strip_prefix("data: ") {
                if let Ok(v) = serde_json::from_str::<Value>(d) {
                    got.push_str(v["choices"][0]["delta"]["content"].as_str().unwrap_or(""));
                }
            }
        }
        assert_eq!(got, text, "round {round}, masked {masked:?}");
        assert!(out.ends_with("data: [DONE]\n\n"));
    }
}
