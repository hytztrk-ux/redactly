use super::*;

fn engine() -> Engine {
    Engine::new(&Settings::default()).unwrap()
}

/// Returns (detector id, matched text) pairs.
fn hits(text: &str) -> Vec<(String, String)> {
    hits_with(&engine(), text)
}

fn hits_with(e: &Engine, text: &str) -> Vec<(String, String)> {
    e.find(text)
        .into_iter()
        .map(|f| {
            (
                e.kind_id(f.kind).to_string(),
                text[f.start..f.end].to_string(),
            )
        })
        .collect()
}

fn one(text: &str) -> (String, String) {
    let h = hits(text);
    assert_eq!(h.len(), 1, "expected one hit in {text:?}, got {h:?}");
    h.into_iter().next().unwrap()
}

fn none(text: &str) {
    let h = hits(text);
    assert!(h.is_empty(), "expected no hit in {text:?}, got {h:?}");
}

#[test]
fn tckn_in_turkish_text_and_next_to_punctuation() {
    for text in [
        "TC kimlik numaram 10000000146, lütfen kaydedin.",
        "Müşterinin T.C. No'su: 10000000146.",
        "(10000000146)",
        "\"10000000146\"",
        "kimlik=10000000146;",
        "Şahin İğdır 10000000146 Çağrı",
        "10000000146",
        "no:10000000146\n",
    ] {
        assert_eq!(one(text), ("tckn".into(), "10000000146".into()), "{text}");
    }
}

#[test]
fn tckn_rejected_inside_words_numbers_and_decimals() {
    none("10000000147"); // wrong check digit
    none("ID10000000146"); // glued to letters
    none("10000000146abc");
    none("110000000146"); // part of a longer number
    none("3.10000000146"); // decimal fraction
    none("10000000146.5");
    none("order_10000000146");
    none("ş10000000146"); // glued to a Turkish letter
}

#[test]
fn vkn_needs_context_by_default() {
    // 1234567890 is not valid; find a valid one by brute force.
    let vkn = (0..10)
        .map(|c| format!("123456789{c}"))
        .find(|s| validate::vkn(s))
        .unwrap();
    assert_eq!(
        one(&format!("Vergi No: {vkn}")),
        ("vkn".into(), vkn.clone())
    );
    assert_eq!(
        one(&format!("VERGİ KİMLİK NO {vkn}")),
        ("vkn".into(), vkn.clone())
    );
    assert_eq!(one(&format!("VKN={vkn}")), ("vkn".into(), vkn.clone()));
    assert_eq!(one(&format!("tax id {vkn}")), ("vkn".into(), vkn.clone()));
    none(&format!("Sipariş {vkn} hazır"));

    let e = Engine::new(&Settings {
        vkn_require_context: false,
        ..Settings::default()
    })
    .unwrap();
    assert_eq!(hits_with(&e, &format!("Sipariş {vkn} hazır")).len(), 1);
}

#[test]
fn iban_formats() {
    let compact = "TR330006100519786457841326";
    let spaced = "TR33 0006 1005 1978 6457 8413 26";
    assert_eq!(
        one(&format!("IBAN: {compact}.")),
        ("iban".into(), compact.into())
    );
    assert_eq!(
        one(&format!("IBAN: {spaced} TL ödenecek")),
        ("iban".into(), spaced.into())
    );
    assert_eq!(one(&format!("({spaced})")), ("iban".into(), spaced.into()));
    assert_eq!(
        one("Konto DE89 3704 0044 0532 0130 00, danke"),
        ("iban".into(), "DE89 3704 0044 0532 0130 00".into())
    );
    assert_eq!(
        one("gb82west12345698765432"),
        ("iban".into(), "gb82west12345698765432".into())
    );
    none("TR330006100519786457841327");
    none("TR3300061005197864578413261"); // one digit too many, glued
    none("XTR330006100519786457841326");
}

#[test]
fn two_ibans_next_to_each_other() {
    let text = "TR33 0006 1005 1978 6457 8413 26 DE89 3704 0044 0532 0130 00";
    let h = hits(text);
    assert_eq!(h.len(), 2, "{h:?}");
    assert_eq!(h[0].1, "TR33 0006 1005 1978 6457 8413 26");
    assert_eq!(h[1].1, "DE89 3704 0044 0532 0130 00");
}

#[test]
fn turkish_phone_formats() {
    for (text, want) in [
        ("Ara: +90 532 123 45 67.", "+90 532 123 45 67"),
        ("+905321234567", "+905321234567"),
        ("tel 0532 123 45 67", "0532 123 45 67"),
        ("05321234567", "05321234567"),
        ("(0532) 123 45 67", "(0532) 123 45 67"),
        ("+90 (532) 123-45-67", "+90 (532) 123-45-67"),
        ("0090 532 123 4567", "0090 532 123 4567"),
        ("Ofis: 0212 555 01 01", "0212 555 01 01"),
        ("532 123 45 67'yi arayın", "532 123 45 67"),
        ("0850 222 33 44", "0850 222 33 44"),
    ] {
        assert_eq!(one(text), ("phone_tr".into(), want.into()), "{text}");
    }
}

#[test]
fn turkish_phone_rejections() {
    none("5321234567"); // bare ten digits: ambiguous
    none("0512 123 45 67"); // 51x is not mobile
    none("0213 555 01 01"); // not an area code
    none("+90 532 123 45 6"); // too short
    none("2026-11-30");
}

#[test]
fn international_phone() {
    assert_eq!(
        one("call +1 415 555 2671 now"),
        ("phone_intl".into(), "+1 415 555 2671".into())
    );
    assert_eq!(
        one("+44 20 7946 0958"),
        ("phone_intl".into(), "+44 20 7946 0958".into())
    );
    assert_eq!(
        one("+4915112345678,"),
        ("phone_intl".into(), "+4915112345678".into())
    );
    none("+123"); // too short
    none("+0 123 456 789"); // country code cannot start with 0
}

#[test]
fn email_samples() {
    for (text, want) in [
        (
            "Mail: ayse.yilmaz@example.com.tr.",
            "ayse.yilmaz@example.com.tr",
        ),
        ("<ali+test@sub.example.org>", "ali+test@sub.example.org"),
        ("(veli_42@example.io)", "veli_42@example.io"),
        ("ayşe@örnek.com.tr adresine", "ayşe@örnek.com.tr"),
        ("mailto:x@y.co", "x@y.co"),
        ("\"first.last@example.com\",", "first.last@example.com"),
    ] {
        assert_eq!(one(text), ("email".into(), want.into()), "{text}");
    }
    none("not an email: a@b");
    none("user@localhost");
    none("@example.com");
    none("a..b@example.com");
    none("x@example.c0m");
}

#[test]
fn card_samples() {
    for (text, want) in [
        ("Kart: 4111 1111 1111 1111.", "4111 1111 1111 1111"),
        ("4111-1111-1111-1111", "4111-1111-1111-1111"),
        ("card=4111111111111111;", "4111111111111111"),
        ("Amex 3782 822463 10005", "3782 822463 10005"),
        ("Troy 9792 0000 0000 0003", "9792 0000 0000 0003"),
    ] {
        assert_eq!(one(text), ("card".into(), want.into()), "{text}");
    }
    none("4111 1111 1111 1112"); // Luhn fails
    none("1234 5678 1234 5670"); // Luhn ok, no issuer
    none("41111111111111110"); // 17 digits, Visa never uses 17
    none("x4111111111111111");
}

#[test]
fn ipv4_samples() {
    assert_eq!(
        one("host 192.168.1.10:8080"),
        ("ipv4".into(), "192.168.1.10".into())
    );
    assert_eq!(one("(10.0.0.1)"), ("ipv4".into(), "10.0.0.1".into()));
    assert_eq!(one("from 8.8.8.8."), ("ipv4".into(), "8.8.8.8".into()));
    assert_eq!(one("10.1.2.0/24"), ("ipv4".into(), "10.1.2.0".into()));
    none("256.1.1.1");
    none("1.2.3.4.5");
    none("v1.2.3.4");
    none("01.2.3.4");
}

#[test]
fn ipv6_samples() {
    assert_eq!(
        one("addr 2001:db8::1 up"),
        ("ipv6".into(), "2001:db8::1".into())
    );
    assert_eq!(one("[fe80::1]"), ("ipv6".into(), "fe80::1".into()));
    assert_eq!(
        one("2001:0db8:85a3:0000:0000:8a2e:0370:7334"),
        (
            "ipv6".into(),
            "2001:0db8:85a3:0000:0000:8a2e:0370:7334".into()
        )
    );
    assert_eq!(
        one("::ffff:192.0.2.128"),
        ("ipv6".into(), "::ffff:192.0.2.128".into())
    );
    none("12:30:45");
    none("std::vec::Vec");
    none("00:1A:2B:3C:4D:5E");
    none("a::b");
}

#[test]
fn secrets() {
    for s in [
        "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789",
        "sk-ant-api03-abcdefghijklmnopqrstuvwxyz_0123456789",
        "AKIAIOSFODNN7EXAMPLE",
        "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        "AIzaSyA1234567890abcdefghijklmnopqrstuv",
        "xoxb-1234567890-abcdefghij",
        "sk_live_abcdefghijklmnop1234",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    ] {
        let text = format!("key: {s}\n");
        assert_eq!(one(&text), ("secret".into(), s.into()), "{s}");
    }
    let pem =
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\nabc\n-----END RSA PRIVATE KEY-----";
    assert_eq!(one(&format!("x\n{pem}\ny")), ("secret".into(), pem.into()));
    none("task-abcdefghijklmnopqrstuvwxyz0123"); // "sk-" inside a word
    none("sk-short");
}

#[test]
fn overlap_resolution_prefers_the_longer_match() {
    // The TCKN shape inside the e-mail must not be matched separately.
    assert_eq!(
        one("10000000146@example.com"),
        ("email".into(), "10000000146@example.com".into())
    );
    // An IPv4 tail inside an IPv6 address.
    assert_eq!(
        one("::ffff:10.0.0.1"),
        ("ipv6".into(), "::ffff:10.0.0.1".into())
    );
}

#[test]
fn many_values_in_one_text_keep_order() {
    let text = "Ad: Ayşe, TC 10000000146, tel +90 532 123 45 67, e-posta ayse@example.com, \
                IBAN TR33 0006 1005 1978 6457 8413 26, kart 4111 1111 1111 1111, ip 10.0.0.5";
    let ids: Vec<String> = hits(text).into_iter().map(|h| h.0).collect();
    assert_eq!(ids, ["tckn", "phone_tr", "email", "iban", "card", "ipv4"]);
}

#[test]
fn disabled_detectors_are_skipped() {
    let mut s = Settings::default();
    s.enabled.retain(|b| *b != Builtin::Email);
    let e = Engine::new(&s).unwrap();
    assert!(hits_with(&e, "a@example.com").is_empty());
    assert_eq!(hits_with(&e, "10000000146").len(), 1);
}

#[test]
fn allow_list_values_and_patterns() {
    let e = Engine::new(&Settings {
        allow_values: vec!["support@example.com".into()],
        allow_patterns: vec![r"@ourcompany\.com$".into(), r"^127\.".into()],
        ..Settings::default()
    })
    .unwrap();
    let h = hits_with(
        &e,
        "support@example.com ali@ourcompany.com veli@example.com 127.0.0.1 10.0.0.1",
    );
    let vals: Vec<&str> = h.iter().map(|x| x.1.as_str()).collect();
    assert_eq!(vals, ["veli@example.com", "10.0.0.1"]);
}

#[test]
fn custom_rules_win_ties_and_use_their_label() {
    let mut s = Settings::default();
    s.rules.push(RuleSpec {
        name: "customer_no".into(),
        label: "CUSTOMER".into(),
        pattern: r"MUS-\d{6}".into(),
    });
    let e = Engine::new(&s).unwrap();
    let f = e.find("Müşteri MUS-123456 aradı");
    assert_eq!(f.len(), 1);
    assert_eq!(e.kind_id(f[0].kind), "customer_no");
    assert_eq!(e.kind_label(f[0].kind), "CUSTOMER");
}

#[test]
fn invalid_rule_pattern_is_reported() {
    let mut s = Settings::default();
    s.rules.push(RuleSpec {
        name: "broken".into(),
        label: "X".into(),
        pattern: "(".into(),
    });
    let err = Engine::new(&s).err().unwrap();
    assert!(err.contains("broken"), "{err}");
}

#[test]
fn ranges_are_char_boundaries_in_multibyte_text() {
    let text = "ğüşıöç İĞÜŞÖÇ 10000000146 çok güzel ayşe@örnek.com.tr ✓ 8.8.8.8 🙂";
    for f in engine().find(text) {
        assert!(text.is_char_boundary(f.start) && text.is_char_boundary(f.end));
    }
    assert_eq!(engine().find(text).len(), 3);
}

#[test]
fn no_false_positives_on_ordinary_text() {
    let text = "Toplantı 30.11.2026 saat 14:30'da. Sipariş #48213, tutar 1.234,56 TL. \
                Version 1.2.3, build 20261130. Kod: std::io::Result. Oda 1204, kat 12. \
                Fiyat 12345678 TL. Hash a3f5c2e1b4d6. UUID 123e4567-e89b-12d3-a456-426614174000.";
    none(text);
}
