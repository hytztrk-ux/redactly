//! Configuration file: loading, defaults and validation.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::detect::{Builtin, RuleSpec, Settings};
use crate::json::DEFAULT_SKIP_KEYS;
use crate::mask::valid_label;

/// The commented example written by `redactly init`.
pub const EXAMPLE_CONFIG: &str = include_str!("../redactly.example.toml");

/// Prefix reserved for the proxy's own endpoints.
pub const INTERNAL_PREFIX: &str = "/_redactly";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub language: Option<String>,
    pub proxy: ProxyConfig,
    #[serde(rename = "route")]
    pub routes: Vec<RouteConfig>,
    pub detectors: DetectorsConfig,
    #[serde(rename = "rule")]
    pub rules: Vec<RuleConfig>,
    pub allow: AllowConfig,
    pub audit: AuditConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProxyConfig {
    pub listen: String,
    pub max_body_mb: u64,
    pub connect_timeout_secs: u64,
    pub read_timeout_secs: u64,
    pub non_json: String,
    pub skip_keys: Vec<String>,
    pub log_requests: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteConfig {
    pub prefix: String,
    pub upstream: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DetectorsConfig {
    pub tckn: bool,
    pub vkn: bool,
    pub iban: bool,
    pub card: bool,
    pub phone_tr: bool,
    pub phone_intl: bool,
    pub email: bool,
    pub ipv4: bool,
    pub ipv6: bool,
    pub secret: bool,
    pub vkn_require_context: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleConfig {
    pub name: String,
    pub pattern: String,
    pub label: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AllowConfig {
    pub values: Vec<String>,
    pub patterns: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AuditConfig {
    pub enabled: bool,
    pub path: PathBuf,
}

fn yes() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: None,
            proxy: ProxyConfig::default(),
            routes: default_routes(),
            detectors: DetectorsConfig::default(),
            rules: Vec::new(),
            allow: AllowConfig::default(),
            audit: AuditConfig::default(),
        }
    }
}

impl Default for ProxyConfig {
    fn default() -> Self {
        ProxyConfig {
            listen: "127.0.0.1:8790".into(),
            max_body_mb: 32,
            connect_timeout_secs: 10,
            read_timeout_secs: 300,
            non_json: "reject".into(),
            skip_keys: DEFAULT_SKIP_KEYS.iter().map(|s| s.to_string()).collect(),
            log_requests: true,
        }
    }
}

impl Default for DetectorsConfig {
    fn default() -> Self {
        DetectorsConfig {
            tckn: true,
            vkn: true,
            iban: true,
            card: true,
            phone_tr: true,
            phone_intl: true,
            email: true,
            ipv4: true,
            ipv6: true,
            secret: true,
            vkn_require_context: true,
        }
    }
}

impl Default for AuditConfig {
    fn default() -> Self {
        AuditConfig {
            enabled: true,
            path: PathBuf::from("redactly-audit.jsonl"),
        }
    }
}

pub fn default_routes() -> Vec<RouteConfig> {
    [
        ("/openai", "https://api.openai.com"),
        ("/anthropic", "https://api.anthropic.com"),
        ("/gemini", "https://generativelanguage.googleapis.com"),
    ]
    .into_iter()
    .map(|(p, u)| RouteConfig {
        prefix: p.into(),
        upstream: u.into(),
    })
    .collect()
}

/// Where the configuration came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Defaults,
}

impl Config {
    /// Loads `path`. When `explicit` is false and the file does not exist,
    /// the built-in defaults are used. All problems are returned together.
    pub fn load(path: &Path, explicit: bool) -> Result<(Config, Source), Vec<String>> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => {
                return Ok((Config::default(), Source::Defaults));
            }
            Err(e) => return Err(vec![format!("{}: {e}", path.display())]),
        };
        let cfg = Config::parse(&text).map_err(|errs| {
            errs.into_iter()
                .map(|e| format!("{}: {e}", path.display()))
                .collect::<Vec<_>>()
        })?;
        Ok((cfg, Source::File(path.to_path_buf())))
    }

    pub fn parse(text: &str) -> Result<Config, Vec<String>> {
        let cfg: Config =
            toml::from_str(text).map_err(|e| vec![e.to_string().trim().to_string()])?;
        let errors = cfg.validate();
        if errors.is_empty() {
            Ok(cfg)
        } else {
            Err(errors)
        }
    }

    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if let Some(l) = &self.language {
            if l != "en" && l != "tr" {
                errs.push(format!("language: expected \"en\" or \"tr\", got {l:?}"));
            }
        }
        let p = &self.proxy;
        if p.listen.parse::<SocketAddr>().is_err() {
            errs.push(format!(
                "proxy.listen: {:?} is not an address like \"127.0.0.1:8790\"",
                p.listen
            ));
        }
        if !(1..=1024).contains(&p.max_body_mb) {
            errs.push("proxy.max_body_mb: must be between 1 and 1024".into());
        }
        if p.connect_timeout_secs == 0 || p.read_timeout_secs == 0 {
            errs.push("proxy: timeouts must be at least 1 second".into());
        }
        if p.non_json != "reject" && p.non_json != "forward" {
            errs.push(format!(
                "proxy.non_json: expected \"reject\" or \"forward\", got {:?}",
                p.non_json
            ));
        }
        let mut prefixes = Vec::new();
        for (i, r) in self.routes.iter().enumerate() {
            let at = format!("route #{} ({})", i + 1, r.prefix);
            if !r.prefix.starts_with('/') {
                errs.push(format!("{at}: prefix must start with '/'"));
            }
            if r.prefix.len() > 1 && r.prefix.ends_with('/') {
                errs.push(format!("{at}: prefix must not end with '/'"));
            }
            if r.prefix == INTERNAL_PREFIX || r.prefix.starts_with(&format!("{INTERNAL_PREFIX}/")) {
                errs.push(format!(
                    "{at}: {INTERNAL_PREFIX} is reserved for redactly itself"
                ));
            }
            if prefixes.contains(&r.prefix) {
                errs.push(format!("{at}: prefix is used twice"));
            }
            prefixes.push(r.prefix.clone());
            match reqwest::Url::parse(&r.upstream) {
                Ok(u) if (u.scheme() == "http" || u.scheme() == "https") && u.host().is_some() => {
                    if u.query().is_some() || u.fragment().is_some() {
                        errs.push(format!("{at}: upstream must not have a query or fragment"));
                    }
                }
                _ => errs.push(format!(
                    "{at}: upstream {:?} is not an http:// or https:// URL",
                    r.upstream
                )),
            }
        }
        let mut names: Vec<&str> = Vec::new();
        for r in &self.rules {
            let at = format!("rule {:?}", r.name);
            let name_ok = !r.name.is_empty()
                && r.name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if !name_ok {
                errs.push(format!("{at}: name must use only a-z, 0-9 and _"));
            }
            if Builtin::from_id(&r.name).is_some() {
                errs.push(format!("{at}: name is already used by a built-in detector"));
            }
            if names.contains(&r.name.as_str()) {
                errs.push(format!("{at}: name is used twice"));
            }
            names.push(&r.name);
            let label = r.label();
            if !valid_label(&label) {
                errs.push(format!(
                    "{at}: label {label:?} must be upper-case letters, digits and _ (starting with a letter)"
                ));
            }
            match regex::Regex::new(&r.pattern) {
                Ok(re) => {
                    if re.is_match("") {
                        errs.push(format!("{at}: pattern matches the empty string"));
                    }
                }
                Err(e) => errs.push(format!("{at}: invalid pattern: {e}")),
            }
        }
        for pat in &self.allow.patterns {
            if let Err(e) = regex::Regex::new(pat) {
                errs.push(format!("allow.patterns: {pat:?} is invalid: {e}"));
            }
        }
        if self.audit.enabled && self.audit.path.as_os_str().is_empty() {
            errs.push("audit.path: must not be empty when audit is enabled".into());
        }
        errs
    }

    /// Non-fatal remarks shown by `redactly check`.
    pub fn warnings(&self) -> Vec<String> {
        let mut w = Vec::new();
        if let Ok(addr) = self.proxy.listen.parse::<SocketAddr>() {
            if !addr.ip().is_loopback() {
                w.push(format!(
                    "proxy.listen is {addr}: other machines can reach the proxy and use the API keys that pass through it"
                ));
            }
        }
        if self.proxy.non_json == "forward" {
            w.push(
                "proxy.non_json = \"forward\": non-JSON request bodies are sent unmasked".into(),
            );
        }
        for r in &self.routes {
            if r.upstream.starts_with("http://") {
                if let Ok(u) = reqwest::Url::parse(&r.upstream) {
                    let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
                    if !local {
                        w.push(format!("route {}: upstream uses plain http", r.prefix));
                    }
                }
            }
        }
        w
    }

    pub fn enabled_builtins(&self) -> Vec<Builtin> {
        let d = &self.detectors;
        Builtin::ALL
            .into_iter()
            .filter(|b| match b {
                Builtin::Tckn => d.tckn,
                Builtin::Vkn => d.vkn,
                Builtin::Iban => d.iban,
                Builtin::Card => d.card,
                Builtin::PhoneTr => d.phone_tr,
                Builtin::PhoneIntl => d.phone_intl,
                Builtin::Email => d.email,
                Builtin::Ipv4 => d.ipv4,
                Builtin::Ipv6 => d.ipv6,
                Builtin::Secret => d.secret,
            })
            .collect()
    }

    pub fn settings(&self) -> Settings {
        Settings {
            enabled: self.enabled_builtins(),
            vkn_require_context: self.detectors.vkn_require_context,
            rules: self
                .rules
                .iter()
                .filter(|r| r.enabled)
                .map(|r| RuleSpec {
                    name: r.name.clone(),
                    label: r.label(),
                    pattern: r.pattern.clone(),
                })
                .collect(),
            allow_values: self.allow.values.clone(),
            allow_patterns: self.allow.patterns.clone(),
        }
    }
}

impl RuleConfig {
    pub fn label(&self) -> String {
        self.label
            .clone()
            .unwrap_or_else(|| self.name.to_ascii_uppercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_equals_defaults() {
        let cfg = Config::parse(EXAMPLE_CONFIG).unwrap();
        let def = Config::default();
        assert_eq!(cfg.proxy.listen, def.proxy.listen);
        assert_eq!(cfg.proxy.skip_keys, def.proxy.skip_keys);
        assert_eq!(cfg.proxy.max_body_mb, def.proxy.max_body_mb);
        assert_eq!(cfg.proxy.non_json, def.proxy.non_json);
        assert_eq!(cfg.routes.len(), 3);
        for (a, b) in cfg.routes.iter().zip(def.routes.iter()) {
            assert_eq!((&a.prefix, &a.upstream), (&b.prefix, &b.upstream));
        }
        assert_eq!(cfg.enabled_builtins(), Builtin::ALL.to_vec());
        assert!(cfg.audit.enabled);
        assert!(cfg.warnings().is_empty());
    }

    #[test]
    fn empty_file_is_valid_and_uses_defaults() {
        let cfg = Config::parse("").unwrap();
        assert_eq!(cfg.routes.len(), 3);
    }

    #[test]
    fn own_routes_replace_defaults() {
        let cfg = Config::parse("[[route]]\nprefix = \"/\"\nupstream = \"http://127.0.0.1:9\"\n")
            .unwrap();
        assert_eq!(cfg.routes.len(), 1);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let err = Config::parse("[detectors]\nemial = true\n").unwrap_err();
        assert!(err[0].contains("emial"), "{err:?}");
    }

    #[test]
    fn all_errors_are_reported_together() {
        let text = r#"
language = "de"
[proxy]
listen = "nope"
non_json = "maybe"
[[route]]
prefix = "openai"
upstream = "ftp://x"
[[route]]
prefix = "/_redactly"
upstream = "https://x.example"
[[rule]]
name = "Bad Name"
pattern = "("
label = "lower"
[[rule]]
name = "email"
pattern = "x*"
[allow]
patterns = ["["]
"#;
        let errs = Config::parse(text).unwrap_err();
        let all = errs.join("\n");
        for needle in [
            "language",
            "proxy.listen",
            "proxy.non_json",
            "must start with '/'",
            "not an http",
            "reserved",
            "a-z, 0-9",
            "invalid pattern",
            "label \"lower\"",
            "built-in detector",
            "empty string",
            "allow.patterns",
        ] {
            assert!(all.contains(needle), "missing {needle:?} in:\n{all}");
        }
    }

    #[test]
    fn rules_and_switches_reach_the_engine_settings() {
        let cfg = Config::parse(
            "[detectors]\nemail = false\nvkn_require_context = false\n[[rule]]\nname = \"order\"\npattern = 'ORD-[0-9]+'\n[[rule]]\nname = \"off\"\npattern = 'X[0-9]'\nenabled = false\n",
        )
        .unwrap();
        let s = cfg.settings();
        assert!(!s.enabled.contains(&Builtin::Email));
        assert!(!s.vkn_require_context);
        assert_eq!(s.rules.len(), 1);
        assert_eq!(s.rules[0].label, "ORDER");
    }

    #[test]
    fn warnings_for_exposed_listen_address() {
        let cfg =
            Config::parse("[proxy]\nlisten = \"0.0.0.0:8790\"\nnon_json = \"forward\"\n").unwrap();
        assert_eq!(cfg.warnings().len(), 2);
    }

    #[test]
    fn missing_default_file_uses_defaults_but_explicit_file_must_exist() {
        let p = Path::new("/definitely/not/here/redactly.toml");
        assert_eq!(Config::load(p, false).unwrap().1, Source::Defaults);
        assert!(Config::load(p, true).is_err());
    }
}
