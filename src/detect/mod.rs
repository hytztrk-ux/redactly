//! Detection of personal data and secrets in text.
//!
//! Detection is two steps: cheap candidate search (hand-written scanners or
//! a regular expression), then validation (checksums, issuer prefixes,
//! registered lengths, word boundaries). A candidate that fails validation
//! is dropped, which is what keeps false positives low.

pub mod validate;

use std::collections::{BTreeMap, HashSet};

use regex::Regex;

/// The built-in detectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Builtin {
    Tckn,
    Vkn,
    Iban,
    Card,
    PhoneTr,
    PhoneIntl,
    Email,
    Ipv4,
    Ipv6,
    Secret,
}

impl Builtin {
    pub const ALL: [Builtin; 10] = [
        Builtin::Tckn,
        Builtin::Vkn,
        Builtin::Iban,
        Builtin::Card,
        Builtin::PhoneTr,
        Builtin::PhoneIntl,
        Builtin::Email,
        Builtin::Ipv4,
        Builtin::Ipv6,
        Builtin::Secret,
    ];

    /// Identifier used in the config, the audit log and reports.
    pub fn id(self) -> &'static str {
        match self {
            Builtin::Tckn => "tckn",
            Builtin::Vkn => "vkn",
            Builtin::Iban => "iban",
            Builtin::Card => "card",
            Builtin::PhoneTr => "phone_tr",
            Builtin::PhoneIntl => "phone_intl",
            Builtin::Email => "email",
            Builtin::Ipv4 => "ipv4",
            Builtin::Ipv6 => "ipv6",
            Builtin::Secret => "secret",
        }
    }

    /// Word used inside placeholders, e.g. `EMAIL` in `<EMAIL_1>`.
    pub fn label(self) -> &'static str {
        match self {
            Builtin::Tckn => "TCKN",
            Builtin::Vkn => "VKN",
            Builtin::Iban => "IBAN",
            Builtin::Card => "CARD",
            Builtin::PhoneTr | Builtin::PhoneIntl => "PHONE",
            Builtin::Email => "EMAIL",
            Builtin::Ipv4 | Builtin::Ipv6 => "IP",
            Builtin::Secret => "SECRET",
        }
    }

    pub fn from_id(id: &str) -> Option<Builtin> {
        Builtin::ALL.into_iter().find(|b| b.id() == id)
    }

    /// Tie-breaker when two candidates of the same length overlap; lower wins.
    fn priority(self) -> u8 {
        match self {
            Builtin::Secret => 1,
            Builtin::Email => 2,
            Builtin::Iban => 3,
            Builtin::Card => 4,
            Builtin::Ipv6 => 5,
            Builtin::PhoneTr => 6,
            Builtin::PhoneIntl => 7,
            Builtin::Tckn => 8,
            Builtin::Vkn => 9,
            Builtin::Ipv4 => 10,
        }
    }
}

/// What kind of value a match is: a built-in detector or a user rule
/// (index into the configured rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Builtin(Builtin),
    Rule(usize),
}

/// One detected value: byte range into the scanned text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

/// A user-defined rule as written in the config.
#[derive(Clone, Debug)]
pub struct RuleSpec {
    pub name: String,
    pub label: String,
    pub pattern: String,
}

/// Everything the engine needs, independent of the config file format.
#[derive(Clone, Debug)]
pub struct Settings {
    pub enabled: Vec<Builtin>,
    pub vkn_require_context: bool,
    pub rules: Vec<RuleSpec>,
    pub allow_values: Vec<String>,
    pub allow_patterns: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: Builtin::ALL.to_vec(),
            vkn_require_context: true,
            rules: Vec::new(),
            allow_values: Vec::new(),
            allow_patterns: Vec::new(),
        }
    }
}

struct Rule {
    name: String,
    label: String,
    regex: Regex,
}

/// Compiled detectors. Cheap to share between threads.
pub struct Engine {
    enabled: [bool; 10],
    vkn_require_context: bool,
    rules: Vec<Rule>,
    allow_values: HashSet<String>,
    allow_patterns: Vec<Regex>,
    groups_re: Regex,
    ipv4_re: Regex,
    ipv6_re: Regex,
    secret_re: Regex,
}

const SECRET_PATTERN: &str = concat!(
    r"(?s:-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----)",
    r"|sk-ant-[A-Za-z0-9_\-]{20,}",
    r"|sk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{20,}",
    r"|(?:AKIA|ASIA)[0-9A-Z]{16}",
    r"|gh[pousr]_[A-Za-z0-9]{36,255}",
    r"|github_pat_[A-Za-z0-9_]{22,255}",
    r"|glpat-[A-Za-z0-9_\-]{20,}",
    r"|AIza[0-9A-Za-z_\-]{35}",
    r"|xox[abposr]-[A-Za-z0-9\-]{10,}",
    r"|(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
    r"|hf_[A-Za-z0-9]{30,}",
    r"|eyJ[A-Za-z0-9_\-]{5,}\.eyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{10,}",
);

impl Engine {
    pub fn new(settings: &Settings) -> Result<Engine, String> {
        let mut enabled = [false; 10];
        for b in &settings.enabled {
            enabled[Builtin::ALL.iter().position(|x| x == b).unwrap_or(0)] = true;
        }
        let mut rules = Vec::new();
        for spec in &settings.rules {
            let regex = Regex::new(&spec.pattern)
                .map_err(|e| format!("rule `{}`: invalid pattern: {e}", spec.name))?;
            rules.push(Rule {
                name: spec.name.clone(),
                label: spec.label.clone(),
                regex,
            });
        }
        let mut allow_patterns = Vec::new();
        for p in &settings.allow_patterns {
            allow_patterns
                .push(Regex::new(p).map_err(|e| format!("allow pattern `{p}` is invalid: {e}"))?);
        }
        Ok(Engine {
            enabled,
            vkn_require_context: settings.vkn_require_context,
            rules,
            allow_values: settings.allow_values.iter().cloned().collect(),
            allow_patterns,
            groups_re: Regex::new(r"\+?\(?[0-9]+\)?(?:[ \-]\(?[0-9]+\)?)*").unwrap(),
            ipv4_re: Regex::new(r"[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}").unwrap(),
            ipv6_re: Regex::new(
                r"(?:[0-9A-Fa-f]{0,4}:){2,7}(?:[0-9]{1,3}(?:\.[0-9]{1,3}){3}|[0-9A-Fa-f]{0,4})",
            )
            .unwrap(),
            secret_re: Regex::new(SECRET_PATTERN).unwrap(),
        })
    }

    fn on(&self, b: Builtin) -> bool {
        self.enabled[Builtin::ALL.iter().position(|x| *x == b).unwrap_or(0)]
    }

    pub fn is_enabled(&self, b: Builtin) -> bool {
        self.on(b)
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// Identifier of a kind, as used in reports and the audit log.
    pub fn kind_id(&self, kind: Kind) -> &str {
        match kind {
            Kind::Builtin(b) => b.id(),
            Kind::Rule(i) => &self.rules[i].name,
        }
    }

    /// Placeholder word of a kind.
    pub fn kind_label(&self, kind: Kind) -> &str {
        match kind {
            Kind::Builtin(b) => b.label(),
            Kind::Rule(i) => &self.rules[i].label,
        }
    }

    /// Finds every value to mask, non-overlapping, sorted by position.
    pub fn find(&self, text: &str) -> Vec<Found> {
        let mut cands: Vec<Found> = Vec::new();
        if self.on(Builtin::Tckn) || self.on(Builtin::Vkn) {
            self.scan_digit_runs(text, &mut cands);
        }
        if self.on(Builtin::Card) || self.on(Builtin::PhoneTr) || self.on(Builtin::PhoneIntl) {
            self.scan_groups(text, &mut cands);
        }
        if self.on(Builtin::Iban) {
            scan_iban(text, &mut cands);
        }
        if self.on(Builtin::Email) {
            scan_email(text, &mut cands);
        }
        if self.on(Builtin::Ipv4) {
            self.scan_ipv4(text, &mut cands);
        }
        if self.on(Builtin::Ipv6) {
            self.scan_ipv6(text, &mut cands);
        }
        if self.on(Builtin::Secret) {
            self.scan_secrets(text, &mut cands);
        }
        for (i, rule) in self.rules.iter().enumerate() {
            for m in rule.regex.find_iter(text) {
                if m.start() < m.end() {
                    cands.push(Found {
                        start: m.start(),
                        end: m.end(),
                        kind: Kind::Rule(i),
                    });
                }
            }
        }
        cands.retain(|f| !self.is_allowed(&text[f.start..f.end]));
        resolve(cands)
    }

    fn is_allowed(&self, value: &str) -> bool {
        self.allow_values.contains(value) || self.allow_patterns.iter().any(|r| r.is_match(value))
    }

    fn scan_digit_runs(&self, text: &str, out: &mut Vec<Found>) {
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if !b[i].is_ascii_digit() {
                i += 1;
                continue;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let end = i;
            let len = end - start;
            if (len != 10 && len != 11)
                || !word_bounded(text, start, end)
                || decimal_adjacent(b, start, end)
            {
                continue;
            }
            let s = &text[start..end];
            if len == 11 && self.on(Builtin::Tckn) && validate::tckn(s) {
                out.push(found(start, end, Builtin::Tckn));
            } else if len == 10
                && self.on(Builtin::Vkn)
                && validate::vkn(s)
                && (!self.vkn_require_context || vkn_context(text, start, end))
            {
                out.push(found(start, end, Builtin::Vkn));
            }
        }
    }

    /// Cards and phone numbers: runs of digit groups separated by a single
    /// space or hyphen, optionally with parentheses and a leading `+`.
    fn scan_groups(&self, text: &str, out: &mut Vec<Found>) {
        let b = text.as_bytes();
        for m in self.groups_re.find_iter(text) {
            let (ms, me) = (m.start(), m.end());
            if !word_bounded(text, ms, me) || decimal_adjacent(b, ms, me) {
                continue;
            }
            let plus = b[ms] == b'+';
            let groups = split_groups(&text[ms..me], ms);
            if groups.is_empty() {
                continue;
            }
            if self.on(Builtin::Card) {
                find_cards(&groups, out);
            }
            if self.on(Builtin::PhoneTr) || self.on(Builtin::PhoneIntl) {
                self.find_phones(&groups, plus, ms, out);
            }
        }
    }

    fn find_phones(&self, groups: &[Group], plus: bool, span_start: usize, out: &mut Vec<Found>) {
        let mut i = 0;
        'outer: while i < groups.len() {
            for j in (i..groups.len()).rev() {
                let digits: String = groups[i..=j].iter().map(|g| g.digits.as_str()).collect();
                let has_plus = plus && i == 0;
                let multi = j > i;
                if let Some(kind) = classify_phone(&digits, has_plus, multi) {
                    if self.on(kind) {
                        let start = if has_plus {
                            span_start
                        } else {
                            groups[i].start
                        };
                        out.push(found(start, groups[j].end, kind));
                        i = j + 1;
                        continue 'outer;
                    }
                }
            }
            i += 1;
        }
    }

    fn scan_ipv4(&self, text: &str, out: &mut Vec<Found>) {
        let b = text.as_bytes();
        for m in self.ipv4_re.find_iter(text) {
            let (s, e) = (m.start(), m.end());
            if !word_bounded(text, s, e) {
                continue;
            }
            if s > 0 && b[s - 1] == b'.' {
                continue;
            }
            if e + 1 < b.len() && b[e] == b'.' && b[e + 1].is_ascii_digit() {
                continue;
            }
            let ok = m.as_str().split('.').all(|o| {
                o.parse::<u16>().is_ok_and(|v| v <= 255) && (o.len() == 1 || !o.starts_with('0'))
            });
            if ok {
                out.push(found(s, e, Builtin::Ipv4));
            }
        }
    }

    fn scan_ipv6(&self, text: &str, out: &mut Vec<Found>) {
        let b = text.as_bytes();
        for m in self.ipv6_re.find_iter(text) {
            let s = m.start();
            let mut e = m.end();
            if s > 0 && (is_word_byte_or_char(text, s, true) || b[s - 1] == b':') {
                continue;
            }
            let mut cand = &text[s..e];
            if cand.ends_with(':') && !cand.ends_with("::") {
                cand = &cand[..cand.len() - 1];
                e -= 1;
            }
            if e < b.len()
                && (is_word_byte_or_char(text, e, false) || (b[e] == b':' && e == m.end()))
            {
                continue;
            }
            if cand.parse::<std::net::Ipv6Addr>().is_err() {
                continue;
            }
            let parts: Vec<&str> = cand.split(':').filter(|p| !p.is_empty()).collect();
            let plausible = parts.len() >= 3 || (parts.len() == 2 && parts[0].len() == 4);
            if plausible {
                out.push(found(s, e, Builtin::Ipv6));
            }
        }
    }

    fn scan_secrets(&self, text: &str, out: &mut Vec<Found>) {
        let b = text.as_bytes();
        for m in self.secret_re.find_iter(text) {
            let (s, e) = (m.start(), m.end());
            if b[s] != b'-' && s > 0 && (b[s - 1] == b'-' || is_word_byte_or_char(text, s, true)) {
                continue;
            }
            if b[e - 1] != b'-' && is_word_byte_or_char(text, e, false) {
                continue;
            }
            out.push(found(s, e, Builtin::Secret));
        }
    }
}

fn found(start: usize, end: usize, b: Builtin) -> Found {
    Found {
        start,
        end,
        kind: Kind::Builtin(b),
    }
}

fn priority(kind: Kind) -> u8 {
    match kind {
        // User rules win ties: they express what the user asked for.
        Kind::Rule(_) => 0,
        Kind::Builtin(b) => b.priority(),
    }
}

/// Picks non-overlapping matches: longer first, then by priority.
fn resolve(mut cands: Vec<Found>) -> Vec<Found> {
    cands.sort_by(|a, b| {
        (b.end - b.start)
            .cmp(&(a.end - a.start))
            .then(priority(a.kind).cmp(&priority(b.kind)))
            .then(a.start.cmp(&b.start))
    });
    let mut chosen: BTreeMap<usize, Found> = BTreeMap::new();
    for c in cands {
        let overlaps_before = chosen
            .range(..c.end)
            .next_back()
            .is_some_and(|(_, f)| f.end > c.start);
        if !overlaps_before {
            chosen.insert(c.start, c);
        }
    }
    chosen.into_values().collect()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether the character just before (`before = true`) or at `idx` is a
/// word character.
fn is_word_byte_or_char(text: &str, idx: usize, before: bool) -> bool {
    if before {
        text[..idx].chars().next_back().is_some_and(is_word)
    } else {
        text[idx..].chars().next().is_some_and(is_word)
    }
}

/// Neither neighbour of the range is a letter, digit or underscore
/// (Unicode-aware, so `ş` or `İ` count as letters).
fn word_bounded(text: &str, start: usize, end: usize) -> bool {
    !is_word_byte_or_char(text, start, true) && !is_word_byte_or_char(text, end, false)
}

/// The range looks like part of a decimal number such as `3.14159265358`.
fn decimal_adjacent(b: &[u8], start: usize, end: usize) -> bool {
    (start >= 2 && matches!(b[start - 1], b'.' | b',') && b[start - 2].is_ascii_digit())
        || (end + 1 < b.len() && matches!(b[end], b'.' | b',') && b[end + 1].is_ascii_digit())
}

fn vkn_context(text: &str, start: usize, end: usize) -> bool {
    const WINDOW: usize = 40;
    let before: String = {
        let chars: Vec<char> = text[..start].chars().rev().take(WINDOW).collect();
        chars.into_iter().rev().collect()
    };
    let after: String = text[end..].chars().take(WINDOW / 2).collect();
    let hay = format!("{before} {after}").to_lowercase();
    ["vkn", "verg", "tax", "v.k.n"]
        .iter()
        .any(|k| hay.contains(k))
}

struct Group {
    start: usize,
    end: usize,
    digits: String,
    paren: bool,
}

fn split_groups(span: &str, offset: usize) -> Vec<Group> {
    let b = span.as_bytes();
    let mut groups = Vec::new();
    let mut i = 0;
    if i < b.len() && b[i] == b'+' {
        i += 1;
    }
    while i < b.len() {
        if b[i] == b' ' || b[i] == b'-' {
            i += 1;
            continue;
        }
        let start = i;
        let mut paren = false;
        if b[i] == b'(' {
            paren = true;
            i += 1;
        }
        let ds = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let de = i;
        if i < b.len() && b[i] == b')' {
            paren = true;
            i += 1;
        }
        if de == ds {
            // A stray parenthesis without digits: stop here.
            break;
        }
        groups.push(Group {
            start: offset + start,
            end: offset + i,
            digits: span[ds..de].to_string(),
            paren,
        });
    }
    groups
}

fn find_cards(groups: &[Group], out: &mut Vec<Found>) {
    let mut i = 0;
    'outer: while i < groups.len() {
        for j in (i..groups.len()).rev() {
            let gs = &groups[i..=j];
            if gs.iter().any(|g| g.paren) || (gs.len() > 1 && gs.iter().any(|g| g.digits.len() < 3))
            {
                continue;
            }
            let digits: String = gs.iter().map(|g| g.digits.as_str()).collect();
            if (13..=19).contains(&digits.len()) && validate::card(&digits) {
                out.push(found(groups[i].start, groups[j].end, Builtin::Card));
                i = j + 1;
                continue 'outer;
            }
        }
        i += 1;
    }
}

fn classify_phone(digits: &str, plus: bool, multi: bool) -> Option<Builtin> {
    if plus {
        if let Some(nsn) = digits.strip_prefix("90") {
            return validate::tr_phone_nsn(nsn).then_some(Builtin::PhoneTr);
        }
        return validate::e164(digits).then_some(Builtin::PhoneIntl);
    }
    if let Some(nsn) = digits.strip_prefix("0090") {
        return validate::tr_phone_nsn(nsn).then_some(Builtin::PhoneTr);
    }
    if digits.len() == 11 {
        if let Some(nsn) = digits.strip_prefix('0') {
            return validate::tr_phone_nsn(nsn).then_some(Builtin::PhoneTr);
        }
    }
    // Ten digits without a prefix only when written in groups
    // ("532 123 45 67"); a bare ten-digit run is too ambiguous.
    if digits.len() == 10 && multi && validate::tr_phone_nsn(digits) {
        return Some(Builtin::PhoneTr);
    }
    None
}

fn scan_iban(text: &str, out: &mut Vec<Found>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        let starts = b[i].is_ascii_alphabetic()
            && b[i + 1].is_ascii_alphabetic()
            && b[i + 2].is_ascii_digit()
            && b[i + 3].is_ascii_digit()
            && !is_word_byte_or_char(text, i, true);
        if !starts {
            i += 1;
            continue;
        }
        let country = text[i..i + 2].to_ascii_uppercase();
        let Some(len) = validate::iban_length(&country) else {
            i += 1;
            continue;
        };
        // Collect `len` alphanumerics, allowing single spaces between them.
        let mut compact = String::with_capacity(len);
        let mut j = i;
        while j < b.len() && compact.len() < len {
            if b[j].is_ascii_alphanumeric() {
                compact.push(b[j] as char);
                j += 1;
            } else if b[j] == b' ' && j + 1 < b.len() && b[j + 1].is_ascii_alphanumeric() && j > i {
                j += 1;
            } else {
                break;
            }
        }
        if compact.len() == len && !is_word_byte_or_char(text, j, false) && validate::iban(&compact)
        {
            out.push(found(i, j, Builtin::Iban));
            i = j;
        } else {
            i += 1;
        }
    }
}

fn is_local_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

fn scan_email(text: &str, out: &mut Vec<Found>) {
    let mut last_end = 0;
    for (at, _) in text.match_indices('@') {
        if at < last_end {
            continue;
        }
        // Local part, walking backwards.
        let mut ls = at;
        for (idx, c) in text[..at].char_indices().rev() {
            if is_local_char(c) {
                ls = idx;
            } else {
                break;
            }
        }
        while ls < at && text.as_bytes()[ls] == b'.' {
            ls += 1;
        }
        let local = &text[ls..at];
        if local.is_empty() || local.len() > 64 || local.contains("..") || local.ends_with('.') {
            continue;
        }
        // Domain, walking forwards.
        let mut de = at + 1;
        for (idx, c) in text[at + 1..].char_indices() {
            if c.is_alphanumeric() || c == '-' || c == '.' {
                de = at + 1 + idx + c.len_utf8();
            } else {
                break;
            }
        }
        while de > at + 1 && matches!(text.as_bytes()[de - 1], b'.' | b'-') {
            de -= 1;
        }
        let domain = &text[at + 1..de];
        let labels: Vec<&str> = domain.split('.').collect();
        let ok = labels.len() >= 2
            && domain.len() <= 253
            && labels.iter().all(|l| {
                !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-')
            })
            && labels
                .last()
                .is_some_and(|t| t.chars().count() >= 2 && t.chars().all(char::is_alphabetic));
        if ok {
            out.push(found(ls, de, Builtin::Email));
            last_end = de;
        }
    }
}

#[cfg(test)]
mod tests;
