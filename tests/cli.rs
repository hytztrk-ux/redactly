//! Tests that run the `redactly` binary: commands, output, exit codes.

mod common;

use common::{run, stderr, stdout};
use serde_json::Value;

const SAMPLE: &str = "Sayın Ayşe Yılmaz,\r\nTC: 10000000146\r\nE-posta: ayse@örnek.com.tr; tel (0532) 123 45 67.\r\nIBAN TR33 0006 1005 1978 6457 8413 26\r\nİyi günler — ğüşiöç";

#[test]
fn help_for_every_command() {
    let dir = tempfile::tempdir().unwrap();
    for cmd in ["proxy", "scan", "mask", "unmask", "init", "check", "stats"] {
        let out = run(dir.path(), &[cmd, "--help"], None);
        assert!(out.status.success(), "{cmd} --help failed");
        assert!(stdout(&out).contains("Usage: redactly"), "{cmd}");
    }
    let out = run(dir.path(), &["--version"], None);
    assert_eq!(stdout(&out).trim(), "redactly 0.1.0");
}

#[test]
fn init_then_check() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["init"], None);
    assert!(out.status.success(), "{}", stderr(&out));
    let written = std::fs::read_to_string(dir.path().join("redactly.toml")).unwrap();
    assert!(written.contains("[detectors]"));

    let again = run(dir.path(), &["init"], None);
    assert_eq!(again.status.code(), Some(2));
    assert!(stderr(&again).contains("--force"));
    assert!(run(dir.path(), &["init", "--force"], None).status.success());

    let check = run(dir.path(), &["check"], None);
    assert!(check.status.success(), "{}", stderr(&check));
    let s = stdout(&check);
    assert!(s.contains("Configuration OK: redactly.toml"), "{s}");
    assert!(
        s.contains("tckn, vkn, iban, card, phone_tr, phone_intl, email, ipv4, ipv6, secret"),
        "{s}"
    );
    assert!(s.contains("/anthropic"), "{s}");
}

#[test]
fn check_without_file_uses_defaults_and_explicit_missing_file_fails() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["check"], None);
    assert!(out.status.success());
    assert!(stdout(&out).contains("built-in defaults"));
    let out = run(dir.path(), &["--config", "nope.toml", "check"], None);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn check_lists_every_problem() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("redactly.toml"),
        "[proxy]\nlisten = \"x\"\n[[rule]]\nname = \"r\"\npattern = \"(\"\n",
    )
    .unwrap();
    let out = run(dir.path(), &["check"], None);
    assert_eq!(out.status.code(), Some(2));
    let e = stderr(&out);
    assert!(e.contains("2 problem(s)"), "{e}");
    assert!(
        e.contains("proxy.listen") && e.contains("invalid pattern"),
        "{e}"
    );
    // Other commands refuse to run with a broken config too.
    let out = run(dir.path(), &["scan"], Some(b"x"));
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn scan_reports_positions_and_hides_values() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["scan", "-"], Some(SAMPLE.as_bytes()));
    assert_eq!(out.status.code(), Some(1), "exit 1 when something is found");
    let s = stdout(&out);
    assert!(s.contains("2:5         tckn         11"), "{s}");
    assert!(s.contains("3:10        email        17"), "{s}");
    assert!(s.contains("3:33        phone_tr     16"), "{s}");
    assert!(s.contains("4:6         iban         32"), "{s}");
    assert!(s.contains("4 value(s) would be masked."), "{s}");
    assert!(
        !s.contains("10000000146"),
        "values must be hidden by default"
    );

    let out = run(
        dir.path(),
        &["scan", "--show-values"],
        Some(SAMPLE.as_bytes()),
    );
    assert!(stdout(&out).contains("ayse@örnek.com.tr"));
}

#[test]
fn scan_json_and_clean_input() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["scan", "--json"], Some(SAMPLE.as_bytes()));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["total"], 4);
    assert_eq!(v["counts"]["tckn"], 1);
    assert_eq!(v["files"][0]["path"], "stdin");
    assert_eq!(v["files"][0]["findings"][0]["line"], 2);
    assert!(v["files"][0]["findings"][0].get("value").is_none());

    let out = run(
        dir.path(),
        &["scan"],
        Some("Merhaba, sipariş 48213 hazır.".as_bytes()),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("No personal data"));
}

#[test]
fn scan_several_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x 10000000146").unwrap();
    std::fs::write(dir.path().join("b.txt"), "nothing").unwrap();
    std::fs::write(dir.path().join("c.txt"), "a@example.com").unwrap();
    let out = run(dir.path(), &["scan", "a.txt", "b.txt", "c.txt"], None);
    assert_eq!(out.status.code(), Some(1));
    let s = stdout(&out);
    assert!(s.contains("a.txt  1:3"), "{s}");
    assert!(s.contains("c.txt  1:1"), "{s}");
}

#[test]
fn turkish_output_from_flag_and_from_lang() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        &["--lang", "tr", "scan"],
        Some(SAMPLE.as_bytes()),
    );
    assert!(
        stdout(&out).contains("4 değer maskelenecek."),
        "{}",
        stdout(&out)
    );
    let mut c = common::cmd(dir.path());
    let out = c
        .env("LANG", "tr_TR.UTF-8")
        .arg("scan")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(stdout(&out).contains("bulunmadı"), "{}", stdout(&out));
    let out = run(dir.path(), &["--lang", "de", "scan"], Some(b""));
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn mask_unmask_round_trip_is_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("in.txt"), SAMPLE).unwrap();
    let out = run(
        dir.path(),
        &["mask", "in.txt", "-m", "map.json", "-o", "masked.txt"],
        None,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("Masked 4 value(s)"),
        "{}",
        stderr(&out)
    );
    let masked = std::fs::read_to_string(dir.path().join("masked.txt")).unwrap();
    assert_eq!(
        masked,
        "Sayın Ayşe Yılmaz,\r\nTC: <TCKN_1>\r\nE-posta: <EMAIL_1>; tel <PHONE_1>.\r\nIBAN <IBAN_1>\r\nİyi günler — ğüşiöç"
    );
    let out = run(
        dir.path(),
        &["unmask", "masked.txt", "-m", "map.json"],
        None,
    );
    assert!(out.status.success());
    assert_eq!(out.stdout, SAMPLE.as_bytes());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("map.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "mapping holds real values and must be private"
        );
    }
    let map: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("map.json")).unwrap()).unwrap();
    assert_eq!(map["version"], 1);
    assert_eq!(map["entries"].as_array().unwrap().len(), 4);
}

#[test]
fn mask_via_stdin_and_shared_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        &["mask", "-m", "m.json"],
        Some(b"a@example.com b@example.com"),
    );
    assert_eq!(stdout(&out), "<EMAIL_1> <EMAIL_2>");
    // A second file continues the same mapping.
    let out = run(
        dir.path(),
        &["mask", "-m", "m.json"],
        Some(b"b@example.com c@example.com"),
    );
    assert_eq!(stdout(&out), "<EMAIL_2> <EMAIL_3>");
    let out = run(
        dir.path(),
        &["unmask", "-m", "m.json"],
        Some(b"<EMAIL_3>, <EMAIL_1>, <EMAIL_9>"),
    );
    assert_eq!(stdout(&out), "c@example.com, a@example.com, <EMAIL_9>");
    assert!(stderr(&out).contains("Restored 2"));
}

#[test]
fn mask_refuses_input_that_would_not_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    run(
        dir.path(),
        &["mask", "-m", "m.json"],
        Some(b"a@example.com"),
    );
    let out = run(
        dir.path(),
        &["mask", "-m", "m.json"],
        Some(b"see <EMAIL_1> and x@example.com"),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("<EMAIL_1>"));
    // A fresh mapping is fine: the literal placeholder is skipped.
    let out = run(
        dir.path(),
        &["mask", "-m", "new.json"],
        Some(b"see <EMAIL_1> and x@example.com"),
    );
    assert_eq!(stdout(&out), "see <EMAIL_1> and <EMAIL_2>");
    let back = run(dir.path(), &["unmask", "-m", "new.json"], Some(&out.stdout));
    assert_eq!(stdout(&back), "see <EMAIL_1> and x@example.com");
}

#[test]
fn input_and_mapping_errors() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["unmask", "-m", "missing.json"], Some(b"x"));
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("missing.json"));
    std::fs::write(dir.path().join("bad.json"), "{\"version\": 1, \"entries\": [{\"placeholder\": \"x\", \"value\": \"y\", \"type\": \"z\"}]}").unwrap();
    let out = run(dir.path(), &["unmask", "-m", "bad.json"], Some(b"x"));
    assert_eq!(out.status.code(), Some(2));
    let out = run(dir.path(), &["scan"], Some(&[0xff, 0xfe, 0x00]));
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("UTF-8"));
    let out = run(dir.path(), &["scan", "no-such-file.txt"], None);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn config_rules_allow_list_and_switches() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("redactly.toml"),
        r#"
[detectors]
ipv4 = false
[allow]
values = ["destek@ornek.com.tr"]
[[rule]]
name = "customer_no"
pattern = 'MUS-[0-9]{6}'
label = "CUSTOMER"
"#,
    )
    .unwrap();
    let text = "MUS-123456 destek@ornek.com.tr ali@example.com 10.0.0.1";
    let out = run(dir.path(), &["mask", "-m", "m.json"], Some(text.as_bytes()));
    assert_eq!(
        stdout(&out),
        "<CUSTOMER_1> destek@ornek.com.tr <EMAIL_1> 10.0.0.1"
    );
    let check = run(dir.path(), &["check"], None);
    let s = stdout(&check);
    assert!(
        s.contains("ipv4") && s.contains("customer_no <CUSTOMER_n>"),
        "{s}"
    );
}

#[test]
fn stats_without_audit_log() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["stats"], None);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("redactly-audit.jsonl"));
}
