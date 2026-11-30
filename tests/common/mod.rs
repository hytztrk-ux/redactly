//! Helpers shared by the integration tests: running the binary, a local
//! mock upstream, and a proxy process bound to an ephemeral port.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const BIN: &str = env!("CARGO_BIN_EXE_redactly");

/// A command for the binary with a clean, predictable environment.
pub fn cmd(dir: &Path) -> Command {
    let mut c = Command::new(BIN);
    c.current_dir(dir);
    for v in [
        "LANG",
        "LC_ALL",
        "LC_MESSAGES",
        "REDACTLY_LANG",
        "REDACTLY_CONFIG",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        c.env_remove(v);
    }
    c
}

pub fn run(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut c = cmd(dir);
    c.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().expect("spawn redactly");
    {
        let mut si = child.stdin.take().unwrap();
        if let Some(data) = stdin {
            si.write_all(data).unwrap();
        }
    }
    child.wait_with_output().unwrap()
}

pub fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

pub fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// One request as the mock upstream received it.
#[derive(Clone, Debug)]
pub struct Captured {
    pub method: String,
    pub uri: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Captured {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub type Log = Arc<Mutex<Vec<Captured>>>;

/// A running proxy process. Killed on drop.
pub struct Proxy {
    pub child: Child,
    pub base: String,
    pub stderr: Arc<Mutex<String>>,
}

impl Proxy {
    /// Starts `redactly proxy` in `dir` with `config`, on an ephemeral port.
    pub fn start(dir: &Path, config: &str, lang: Option<&str>) -> Proxy {
        std::fs::write(dir.join("redactly.toml"), config).unwrap();
        let mut c = cmd(dir);
        c.args(["proxy", "--listen", "127.0.0.1:0"]);
        if let Some(l) = lang {
            c.args(["--lang", l]);
        }
        c.stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().expect("spawn proxy");
        let err = child.stderr.take().unwrap();
        let mut reader = BufReader::new(err);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let addr = first
            .split("http://")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .unwrap_or_else(|| panic!("unexpected first line: {first:?}"))
            .to_string();
        let log = Arc::new(Mutex::new(first.clone()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            let mut rest = String::new();
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        rest.push_str(&String::from_utf8_lossy(&buf[..n]));
                        log2.lock()
                            .unwrap()
                            .push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            }
        });
        Proxy {
            child,
            base: format!("http://{addr}"),
            stderr: log,
        }
    }

    pub fn log(&self) -> String {
        // Give the reader thread a moment to catch up with the last lines.
        std::thread::sleep(Duration::from_millis(100));
        self.stderr.lock().unwrap().clone()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}
