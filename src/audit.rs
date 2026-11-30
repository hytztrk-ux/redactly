//! Local audit log and in-memory counters.
//!
//! The audit log is a JSON Lines file with one record per proxied request:
//! when, which route, the status, and how many values of each type were
//! masked. Values, placeholders, headers and query strings are never
//! written.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// One line of the audit log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub ts: String,
    pub route: String,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub masked: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub unmasked_body: bool,
    pub duration_ms: u64,
}

fn is_false(b: &bool) -> bool {
    !*b
}

pub struct AuditLog {
    file: Option<Mutex<File>>,
}

impl AuditLog {
    pub fn disabled() -> AuditLog {
        AuditLog { file: None }
    }

    pub fn open(path: &Path) -> std::io::Result<AuditLog> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(AuditLog {
            file: Some(Mutex::new(file)),
        })
    }

    /// Appends a record. Errors are returned so the caller can log them;
    /// a failing audit log never blocks a request.
    pub fn write(&self, rec: &Record) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut line = serde_json::to_vec(rec)?;
        line.push(b'\n');
        let mut f = file.lock().unwrap_or_else(|e| e.into_inner());
        f.write_all(&line)
    }
}

/// Counters since the proxy started, served at `/_redactly/stats`.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub started: String,
    pub requests: u64,
    pub requests_masked: u64,
    pub masked: BTreeMap<String, u64>,
    pub restored: u64,
    pub rejected: u64,
    pub upstream_errors: u64,
}

pub struct SharedStats(Mutex<Stats>);

impl SharedStats {
    pub fn new() -> SharedStats {
        SharedStats(Mutex::new(Stats {
            started: now_rfc3339(),
            ..Stats::default()
        }))
    }

    pub fn update(&self, f: impl FnOnce(&mut Stats)) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
    }

    pub fn snapshot(&self) -> Stats {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Default for SharedStats {
    fn default() -> Self {
        SharedStats::new()
    }
}

/// Totals read back from an audit log file.
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub requests: u64,
    pub requests_masked: u64,
    pub unmasked_bodies: u64,
    pub masked: BTreeMap<String, u64>,
    pub first: Option<String>,
    pub last: Option<String>,
    pub skipped_lines: u64,
}

pub fn summarize(path: &Path) -> std::io::Result<Summary> {
    let file = File::open(path)?;
    let mut s = Summary::default();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(rec) = serde_json::from_str::<Record>(&line) else {
            s.skipped_lines += 1;
            continue;
        };
        s.requests += 1;
        let total: u64 = rec.masked.values().sum();
        if total > 0 {
            s.requests_masked += 1;
        }
        if rec.unmasked_body {
            s.unmasked_bodies += 1;
        }
        for (k, v) in rec.masked {
            *s.masked.entry(k).or_insert(0) += v;
        }
        if s.first.is_none() {
            s.first = Some(rec.ts.clone());
        }
        s.last = Some(rec.ts);
    }
    Ok(s)
}

pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    rfc3339(secs)
}

/// Formats Unix seconds as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_795_380_911), "2026-11-22T20:55:11Z");
        assert_eq!(rfc3339(4_102_444_799), "2099-12-31T23:59:59Z");
    }

    #[test]
    fn write_and_summarize() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/audit.jsonl");
        let log = AuditLog::open(&path).unwrap();
        let mut masked = BTreeMap::new();
        masked.insert("email".to_string(), 2);
        masked.insert("tckn".to_string(), 1);
        let rec = Record {
            ts: "2026-11-30T10:00:00Z".into(),
            route: "/openai".into(),
            method: "POST".into(),
            path: "/openai/v1/chat/completions".into(),
            status: 200,
            masked,
            unmasked_body: false,
            duration_ms: 12,
        };
        log.write(&rec).unwrap();
        let mut rec2 = rec.clone();
        rec2.masked.clear();
        rec2.ts = "2026-11-30T11:00:00Z".into();
        rec2.unmasked_body = true;
        log.write(&rec2).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"not json\n\n")
            .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("unmasked_body\":false"));
        let s = summarize(&path).unwrap();
        assert_eq!(s.requests, 2);
        assert_eq!(s.requests_masked, 1);
        assert_eq!(s.unmasked_bodies, 1);
        assert_eq!(s.masked["email"], 2);
        assert_eq!(s.first.as_deref(), Some("2026-11-30T10:00:00Z"));
        assert_eq!(s.last.as_deref(), Some("2026-11-30T11:00:00Z"));
        assert_eq!(s.skipped_lines, 1);
    }
}
