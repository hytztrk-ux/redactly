//! Placeholders: masking values, remembering the mapping, restoring them.
//!
//! A placeholder looks like `<EMAIL_1>`: `<`, an upper-case label, `_`, a
//! number, `>`. The same value always gets the same placeholder within one
//! session. Before masking, call [`Session::reserve`] on the input so that
//! placeholder-shaped text that is already there (a user pasting `<EMAIL_1>`
//! literally) is never reused; that keeps mask then unmask byte-identical.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::detect::{Engine, Found};

/// Longest placeholder we will ever produce or recognise.
pub const MAX_PLACEHOLDER_LEN: usize = 48;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub placeholder: String,
    pub value: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// One masking session: a request in the proxy, or a mapping file on the
/// command line.
#[derive(Default, Debug)]
pub struct Session {
    by_value: HashMap<String, usize>,
    by_placeholder: HashMap<String, usize>,
    entries: Vec<Entry>,
    next: HashMap<String, u64>,
    reserved: HashSet<String>,
    /// Number of masked occurrences per detector id.
    pub counts: BTreeMap<String, u64>,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Rebuilds a session from saved entries (a mapping file).
    pub fn from_entries(entries: Vec<Entry>) -> Result<Session, String> {
        let mut s = Session::new();
        for e in entries {
            let Some((label, n)) = parse_placeholder(&e.placeholder) else {
                return Err(format!("`{}` is not a placeholder", e.placeholder));
            };
            if s.by_placeholder.contains_key(&e.placeholder) {
                return Err(format!("placeholder `{}` appears twice", e.placeholder));
            }
            let next = s.next.entry(label.to_string()).or_insert(0);
            *next = (*next).max(n);
            let idx = s.entries.len();
            s.by_value.entry(e.value.clone()).or_insert(idx);
            s.by_placeholder.insert(e.placeholder.clone(), idx);
            s.entries.push(e);
        }
        Ok(s)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn total_masked(&self) -> u64 {
        self.counts.values().sum()
    }

    /// Marks every placeholder-shaped token in `text` as taken.
    pub fn reserve(&mut self, text: &str) {
        for (s, e) in placeholder_tokens(text) {
            self.reserved.insert(text[s..e].to_string());
        }
    }

    /// Placeholder-shaped tokens in `text` that this session would restore.
    /// Masking such a text would not round-trip, so callers can refuse.
    pub fn conflicts(&self, text: &str) -> Vec<String> {
        placeholder_tokens(text)
            .into_iter()
            .map(|(s, e)| &text[s..e])
            .filter(|p| self.by_placeholder.contains_key(*p))
            .map(str::to_string)
            .collect()
    }

    fn placeholder_for(&mut self, value: &str, label: &str, kind: &str) -> String {
        if let Some(&idx) = self.by_value.get(value) {
            return self.entries[idx].placeholder.clone();
        }
        let n = self.next.entry(label.to_string()).or_insert(0);
        let placeholder = loop {
            *n += 1;
            let p = format!("<{label}_{n}>");
            if !self.reserved.contains(&p) {
                break p;
            }
        };
        let idx = self.entries.len();
        self.entries.push(Entry {
            placeholder: placeholder.clone(),
            value: value.to_string(),
            kind: kind.to_string(),
        });
        self.by_value.insert(value.to_string(), idx);
        self.by_placeholder.insert(placeholder.clone(), idx);
        placeholder
    }

    /// Masks `text`. Returns `None` when nothing was found (so callers can
    /// keep the original bytes).
    pub fn mask(&mut self, engine: &Engine, text: &str) -> Option<String> {
        let found = engine.find(text);
        self.mask_found(engine, text, &found)
    }

    pub fn mask_found(&mut self, engine: &Engine, text: &str, found: &[Found]) -> Option<String> {
        if found.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for f in found {
            out.push_str(&text[last..f.start]);
            let kind = engine.kind_id(f.kind).to_string();
            let p = self.placeholder_for(&text[f.start..f.end], engine.kind_label(f.kind), &kind);
            out.push_str(&p);
            *self.counts.entry(kind).or_insert(0) += 1;
            last = f.end;
        }
        out.push_str(&text[last..]);
        Some(out)
    }

    /// Replaces known placeholders in `text` with their values. Unknown
    /// placeholder-shaped tokens are left alone. Returns `None` when there
    /// was nothing to replace.
    pub fn unmask(&self, text: &str) -> Option<(String, usize)> {
        if self.entries.is_empty() {
            return None;
        }
        let mut out = String::new();
        let mut last = 0;
        let mut n = 0;
        for (s, e) in placeholder_tokens(text) {
            if let Some(&idx) = self.by_placeholder.get(&text[s..e]) {
                out.push_str(&text[last..s]);
                out.push_str(&self.entries[idx].value);
                last = e;
                n += 1;
            }
        }
        if n == 0 {
            return None;
        }
        out.push_str(&text[last..]);
        Some((out, n))
    }

    /// Length in bytes of the end of `text` that could be the start of one
    /// of this session's placeholders (`<EMA` of `<EMAIL_1>`). In a stream,
    /// that part has to wait for the next chunk before it can be restored.
    pub fn pending_suffix_len(&self, text: &str) -> usize {
        if self.entries.is_empty() {
            return 0;
        }
        let Some(lt) = text.rfind('<') else {
            return 0;
        };
        let tail = &text[lt..];
        if tail.len() >= MAX_PLACEHOLDER_LEN
            || !tail[1..]
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return 0;
        }
        if self.by_placeholder.keys().any(|p| p.starts_with(tail)) {
            tail.len()
        } else {
            0
        }
    }
}

/// Splits a placeholder into label and number.
pub fn parse_placeholder(p: &str) -> Option<(&str, u64)> {
    let inner = p.strip_prefix('<')?.strip_suffix('>')?;
    let (label, num) = inner.rsplit_once('_')?;
    let first = label.bytes().next()?;
    if !first.is_ascii_uppercase()
        || !label
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        || num.is_empty()
        || !num.bytes().all(|b| b.is_ascii_digit())
        || num.starts_with('0')
        || p.len() > MAX_PLACEHOLDER_LEN
    {
        return None;
    }
    Some((label, num.parse().ok()?))
}

/// Whether `label` can be used inside a placeholder.
pub fn valid_label(label: &str) -> bool {
    parse_placeholder(&format!("<{label}_1>")).is_some()
}

/// Byte ranges of every placeholder-shaped token in `text`.
pub fn placeholder_tokens(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        let s = i + off;
        let limit = (s + MAX_PLACEHOLDER_LEN).min(b.len());
        let mut e = s + 1;
        while e < limit && (b[e].is_ascii_uppercase() || b[e].is_ascii_digit() || b[e] == b'_') {
            e += 1;
        }
        if e < limit && b[e] == b'>' && parse_placeholder(&text[s..=e]).is_some() {
            out.push((s, e + 1));
            i = e + 1;
        } else {
            i = s + 1;
        }
        if i >= b.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Settings;

    fn engine() -> Engine {
        Engine::new(&Settings::default()).unwrap()
    }

    fn roundtrip(text: &str) -> String {
        let e = engine();
        let mut s = Session::new();
        s.reserve(text);
        let masked = s.mask(&e, text).unwrap_or_else(|| text.to_string());
        let back = s.unmask(&masked).map(|x| x.0).unwrap_or(masked.clone());
        assert_eq!(back, text, "round trip changed the text");
        masked
    }

    #[test]
    fn same_value_same_placeholder() {
        let e = engine();
        let mut s = Session::new();
        let out = s
            .mask(&e, "a@example.com, b@example.com, a@example.com")
            .unwrap();
        assert_eq!(out, "<EMAIL_1>, <EMAIL_2>, <EMAIL_1>");
        assert_eq!(s.counts["email"], 3);
        assert_eq!(s.entries().len(), 2);
    }

    #[test]
    fn numbering_is_per_label_and_shared_by_phone_types() {
        let masked = roundtrip("+90 532 123 45 67 / +1 415 555 2671 / 10000000146");
        assert_eq!(masked, "<PHONE_1> / <PHONE_2> / <TCKN_1>");
    }

    #[test]
    fn existing_placeholder_text_is_not_reused() {
        let text = "Template says <EMAIL_1> but the real one is ali@example.com";
        let masked = roundtrip(text);
        assert_eq!(
            masked,
            "Template says <EMAIL_1> but the real one is <EMAIL_2>"
        );
    }

    #[test]
    fn round_trip_is_byte_identical_on_mixed_text() {
        for text in [
            "",
            "nothing here",
            "Ayşe Yılmaz, TC 10000000146, ayse@örnek.com.tr, IBAN TR33 0006 1005 1978 6457 8413 26.",
            "line1\r\nline2 10.0.0.1\r\n\ttab +90 532 123 45 67\u{0}",
            "<<EMAIL_1>> <EMAIL_> <EMAIL_01> <email_1> a@b.co",
            "🙂 a@b.co 🙂",
        ] {
            roundtrip(text);
        }
    }

    #[test]
    fn unmask_leaves_unknown_tokens() {
        let e = engine();
        let mut s = Session::new();
        let m = s.mask(&e, "x@example.com").unwrap();
        let (out, n) = s
            .unmask(&format!("{m} and <EMAIL_9> and <PHONE_1>"))
            .unwrap();
        assert_eq!(out, "x@example.com and <EMAIL_9> and <PHONE_1>");
        assert_eq!(n, 1);
    }

    #[test]
    fn pending_suffix() {
        let e = engine();
        let mut s = Session::new();
        s.mask(&e, "x@example.com").unwrap();
        assert_eq!(s.pending_suffix_len("Hello <"), 1);
        assert_eq!(s.pending_suffix_len("Hello <EM"), 3);
        assert_eq!(s.pending_suffix_len("Hello <EMAIL_"), 7);
        assert_eq!(s.pending_suffix_len("Hello <EMAIL_1"), 8);
        assert_eq!(s.pending_suffix_len("Hello <EMAIL_1>"), 0);
        assert_eq!(s.pending_suffix_len("Hello <PH"), 0); // no such placeholder
        assert_eq!(s.pending_suffix_len("a < b"), 0);
        assert_eq!(Session::new().pending_suffix_len("<"), 0);
    }

    #[test]
    fn placeholder_parsing() {
        assert_eq!(parse_placeholder("<EMAIL_1>"), Some(("EMAIL", 1)));
        assert_eq!(parse_placeholder("<MY_RULE_12>"), Some(("MY_RULE", 12)));
        assert!(parse_placeholder("<EMAIL_01>").is_none());
        assert!(parse_placeholder("<email_1>").is_none());
        assert!(parse_placeholder("<_1>").is_none());
        assert!(parse_placeholder("<1_1>").is_none());
        assert!(valid_label("CUSTOMER"));
        assert!(!valid_label("customer"));
        assert!(!valid_label("A B"));
    }

    #[test]
    fn mapping_entries_round_trip() {
        let e = engine();
        let mut s = Session::new();
        let m = s.mask(&e, "a@example.com 10000000146").unwrap();
        let s2 = Session::from_entries(s.entries().to_vec()).unwrap();
        assert_eq!(s2.unmask(&m).unwrap().0, "a@example.com 10000000146");
        // Continuing a loaded session keeps numbering going.
        let mut s3 = Session::from_entries(s.entries().to_vec()).unwrap();
        assert_eq!(
            s3.mask(&e, "b@example.com a@example.com").unwrap(),
            "<EMAIL_2> <EMAIL_1>"
        );
        assert!(Session::from_entries(vec![Entry {
            placeholder: "nope".into(),
            value: "x".into(),
            kind: "email".into()
        }])
        .is_err());
    }

    #[test]
    fn conflicts_are_detected() {
        let e = engine();
        let mut s = Session::new();
        s.mask(&e, "a@example.com").unwrap();
        assert_eq!(s.conflicts("see <EMAIL_1>"), vec!["<EMAIL_1>".to_string()]);
        assert!(s.conflicts("see <EMAIL_2>").is_empty());
    }
}
