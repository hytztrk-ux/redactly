use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

use redactly::audit::{self, AuditLog};
use redactly::config::{Config, Source, EXAMPLE_CONFIG};
use redactly::detect::{Builtin, Engine};
use redactly::i18n::{fill, Lang, Texts};
use redactly::mask::{Entry, Session};
use redactly::proxy::{self, ProxyState};

const DEFAULT_CONFIG: &str = "redactly.toml";

/// Masks personal data before it reaches cloud AI APIs and puts it back in the answers.
#[derive(Parser)]
#[command(name = "redactly", version, about, long_about = None)]
struct Cli {
    /// Configuration file [default: redactly.toml; built-in defaults if it does not exist].
    #[arg(short, long, global = true, env = "REDACTLY_CONFIG")]
    config: Option<PathBuf>,

    /// Language of messages: en or tr [default: from the config, then LANG].
    #[arg(long, global = true, env = "REDACTLY_LANG")]
    lang: Option<String>,

    /// Do not print summaries to stderr (results and errors are still printed).
    #[arg(short, long, global = true)]
    quiet: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the local proxy in front of the AI APIs.
    Proxy {
        /// Listen address, overriding proxy.listen from the config.
        #[arg(long)]
        listen: Option<String>,
    },
    /// Report what would be masked in files or stdin. Exit code 1 if anything was found.
    Scan {
        /// Files to scan; `-` or nothing reads stdin.
        inputs: Vec<PathBuf>,
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
        /// Include the detected values in the report.
        #[arg(long)]
        show_values: bool,
    },
    /// Mask a file or stdin and save the placeholder mapping.
    Mask {
        /// Input file; `-` or nothing reads stdin.
        input: Option<PathBuf>,
        /// Mapping file. Created if missing; extended if it exists, so several
        /// files can share one mapping.
        #[arg(short, long)]
        mapping: PathBuf,
        /// Output file [default: stdout].
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Put the real values back using a mapping file.
    Unmask {
        /// Input file; `-` or nothing reads stdin.
        input: Option<PathBuf>,
        /// Mapping file written by `redactly mask`.
        #[arg(short, long)]
        mapping: PathBuf,
        /// Output file [default: stdout].
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Write a commented example configuration file.
    Init {
        /// Overwrite an existing file.
        #[arg(long)]
        force: bool,
    },
    /// Validate the configuration and show what is enabled.
    Check,
    /// Summarise the audit log: requests and masked values by type.
    Stats {
        /// Audit log to read [default: audit.path from the config].
        #[arg(long)]
        audit: Option<PathBuf>,
        /// Print the summary as JSON.
        #[arg(long)]
        json: bool,
    },
}

/// Exit codes, documented in docs/reference.md.
const EXIT_FOUND: u8 = 1;
const EXIT_ERROR: u8 = 2;

struct Ctx {
    lang: Lang,
    quiet: bool,
}

impl Ctx {
    fn t(&self) -> &'static Texts {
        self.lang.texts()
    }

    fn fail(&self, msg: impl AsRef<str>) -> ExitCode {
        eprintln!("redactly: {}: {}", self.t().error, msg.as_ref());
        ExitCode::from(EXIT_ERROR)
    }

    fn note(&self, msg: impl AsRef<str>) {
        if !self.quiet {
            eprintln!("{}", msg.as_ref());
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let cli_lang = match cli.lang.as_deref() {
        Some(l) => match Lang::parse(l) {
            Some(l) => Some(l),
            None => {
                eprintln!("redactly: error: --lang must be en or tr, got {l:?}");
                return ExitCode::from(EXIT_ERROR);
            }
        },
        None => None,
    };
    let mut ctx = Ctx {
        lang: cli_lang.unwrap_or_else(Lang::from_env),
        quiet: cli.quiet,
    };
    let (config_path, explicit) = match &cli.config {
        Some(p) => (p.clone(), true),
        None => (PathBuf::from(DEFAULT_CONFIG), false),
    };

    if let Command::Init { force } = cli.command {
        return init(&ctx, &config_path, force);
    }

    let (cfg, source) = match Config::load(&config_path, explicit) {
        Ok(x) => x,
        Err(errors) => {
            if matches!(cli.command, Command::Check) {
                eprintln!(
                    "{}",
                    fill(ctx.t().check_problems, &[("n", &errors.len().to_string())])
                );
                for e in &errors {
                    eprintln!("  - {e}");
                }
                return ExitCode::from(EXIT_ERROR);
            }
            return ctx.fail(errors.join("\n  "));
        }
    };
    if cli_lang.is_none() {
        if let Some(l) = cfg.language.as_deref().and_then(Lang::parse) {
            ctx.lang = l;
        }
    }
    let engine = match Engine::new(&cfg.settings()) {
        Ok(e) => Arc::new(e),
        Err(e) => return ctx.fail(e),
    };

    match cli.command {
        Command::Init { .. } => unreachable!(),
        Command::Check => check(&ctx, &cfg, &source, &engine),
        Command::Scan {
            inputs,
            json,
            show_values,
        } => scan(&ctx, &engine, &inputs, json, show_values),
        Command::Mask {
            input,
            mapping,
            output,
        } => mask(&ctx, &engine, input.as_deref(), &mapping, output.as_deref()),
        Command::Unmask {
            input,
            mapping,
            output,
        } => unmask(&ctx, input.as_deref(), &mapping, output.as_deref()),
        Command::Stats { audit, json } => stats(&ctx, &cfg, audit.as_deref(), json),
        Command::Proxy { listen } => run_proxy(&ctx, cfg, engine, listen),
    }
}

fn init(ctx: &Ctx, path: &Path, force: bool) -> ExitCode {
    if path.exists() && !force {
        return ctx.fail(fill(
            ctx.t().init_exists,
            &[("path", &path.display().to_string())],
        ));
    }
    if let Err(e) = std::fs::write(path, EXAMPLE_CONFIG) {
        return ctx.fail(format!("{}: {e}", path.display()));
    }
    println!(
        "{}",
        fill(ctx.t().init_wrote, &[("path", &path.display().to_string())])
    );
    ExitCode::SUCCESS
}

fn check(ctx: &Ctx, cfg: &Config, source: &Source, engine: &Engine) -> ExitCode {
    let t = ctx.t();
    let src = match source {
        Source::File(p) => p.display().to_string(),
        Source::Defaults => t.check_defaults.to_string(),
    };
    println!("{}", fill(t.check_ok, &[("source", &src)]));
    let on: Vec<&str> = Builtin::ALL
        .iter()
        .filter(|b| engine.is_enabled(**b))
        .map(|b| b.id())
        .collect();
    let off: Vec<&str> = Builtin::ALL
        .iter()
        .filter(|b| !engine.is_enabled(**b))
        .map(|b| b.id())
        .collect();
    println!(
        "{}",
        fill(t.check_on, &[("list", &or_dash(&on.join(", ")))])
    );
    if !off.is_empty() {
        println!("{}", fill(t.check_off, &[("list", &off.join(", "))]));
    }
    let rules: Vec<String> = cfg
        .rules
        .iter()
        .filter(|r| r.enabled)
        .map(|r| format!("{} <{}_n>", r.name, r.label()))
        .collect();
    println!(
        "{}",
        fill(t.check_rules, &[("list", &or_dash(&rules.join(", ")))])
    );
    println!("{}", t.check_routes);
    for r in &cfg.routes {
        println!(
            "{}",
            fill(
                t.proxy_route,
                &[("prefix", &r.prefix), ("upstream", &r.upstream)]
            )
        );
    }
    if cfg.audit.enabled {
        println!(
            "{}",
            fill(
                t.check_audit_on,
                &[("path", &cfg.audit.path.display().to_string())]
            )
        );
    } else {
        println!("{}", t.check_audit_off);
    }
    for w in cfg.warnings() {
        println!("{}: {w}", t.warning);
    }
    ExitCode::SUCCESS
}

fn or_dash(s: &str) -> String {
    if s.is_empty() {
        "-".into()
    } else {
        s.into()
    }
}

fn read_input(ctx: &Ctx, input: Option<&Path>) -> Result<(String, String), ExitCode> {
    let (name, bytes) = match input {
        None => ("stdin".to_string(), read_stdin()),
        Some(p) if p.as_os_str() == "-" => ("stdin".to_string(), read_stdin()),
        Some(p) => (p.display().to_string(), std::fs::read(p)),
    };
    let bytes = bytes.map_err(|e| ctx.fail(format!("{name}: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| ctx.fail(fill(ctx.t().not_utf8, &[("what", &name)])))?;
    Ok((name, text))
}

fn read_stdin() -> std::io::Result<Vec<u8>> {
    let mut v = Vec::new();
    std::io::stdin().read_to_end(&mut v)?;
    Ok(v)
}

fn write_output(ctx: &Ctx, output: Option<&Path>, data: &[u8]) -> Result<(), ExitCode> {
    let res = match output {
        Some(p) if p.as_os_str() != "-" => {
            std::fs::write(p, data).map_err(|e| format!("{}: {e}", p.display()))
        }
        _ => {
            let mut out = std::io::stdout().lock();
            out.write_all(data)
                .and_then(|_| out.flush())
                .map_err(|e| format!("stdout: {e}"))
        }
    };
    res.map_err(|e| ctx.fail(e))
}

#[derive(Serialize)]
struct JsonFinding {
    line: usize,
    column: usize,
    #[serde(rename = "type")]
    kind: String,
    label: String,
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
}

#[derive(Serialize)]
struct JsonFile {
    path: String,
    findings: Vec<JsonFinding>,
}

#[derive(Serialize)]
struct JsonScan {
    files: Vec<JsonFile>,
    counts: BTreeMap<String, u64>,
    total: u64,
}

fn scan(ctx: &Ctx, engine: &Engine, inputs: &[PathBuf], json: bool, show_values: bool) -> ExitCode {
    let t = ctx.t();
    let inputs: Vec<Option<&Path>> = if inputs.is_empty() {
        vec![None]
    } else {
        inputs.iter().map(|p| Some(p.as_path())).collect()
    };
    let mut report = JsonScan {
        files: Vec::new(),
        counts: BTreeMap::new(),
        total: 0,
    };
    for input in &inputs {
        let (name, text) = match read_input(ctx, *input) {
            Ok(x) => x,
            Err(code) => return code,
        };
        let line_starts: Vec<usize> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        let mut findings = Vec::new();
        for f in engine.find(&text) {
            let line_idx = line_starts.partition_point(|&s| s <= f.start) - 1;
            let column = text[line_starts[line_idx]..f.start].chars().count() + 1;
            let value = &text[f.start..f.end];
            let kind = engine.kind_id(f.kind).to_string();
            *report.counts.entry(kind.clone()).or_insert(0) += 1;
            report.total += 1;
            findings.push(JsonFinding {
                line: line_idx + 1,
                column,
                kind,
                label: engine.kind_label(f.kind).to_string(),
                length: value.chars().count(),
                value: show_values.then(|| value.to_string()),
            });
        }
        report.files.push(JsonFile {
            path: name,
            findings,
        });
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        let multi = report.files.len() > 1;
        if report.total > 0 {
            println!(
                "{}",
                if multi {
                    format!("FILE  {}", t.scan_header)
                } else {
                    t.scan_header.to_string()
                }
            );
        }
        for file in &report.files {
            for f in &file.findings {
                let pos = format!("{}:{}", f.line, f.column);
                let prefix = if multi {
                    format!("{}  ", file.path)
                } else {
                    String::new()
                };
                let mut line = format!("{prefix}{pos:<11} {:<12} {}", f.kind, f.length);
                if let Some(v) = &f.value {
                    line.push_str(&format!("  {}", v.escape_debug()));
                }
                println!("{line}");
            }
        }
        if report.total == 0 {
            println!("{}", t.scan_none);
        } else {
            println!();
            println!(
                "{}",
                fill(t.scan_found, &[("n", &report.total.to_string())])
            );
            println!("{}", t.scan_by_type);
            for (k, v) in &report.counts {
                println!("  {k:<12} {v}");
            }
            if !show_values {
                println!("{}", t.scan_hidden);
            }
        }
    }
    if report.total > 0 {
        ExitCode::from(EXIT_FOUND)
    } else {
        ExitCode::SUCCESS
    }
}

#[derive(Serialize, Deserialize)]
struct MappingFile {
    version: u32,
    entries: Vec<Entry>,
}

fn load_mapping(ctx: &Ctx, path: &Path, must_exist: bool) -> Result<Session, ExitCode> {
    let p = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if must_exist {
                return Err(ctx.fail(fill(ctx.t().mapping_missing, &[("path", &p)])));
            }
            return Ok(Session::new());
        }
        Err(e) => return Err(ctx.fail(format!("{p}: {e}"))),
    };
    let bad = |err: String| ctx.fail(fill(ctx.t().mapping_bad, &[("path", &p), ("err", &err)]));
    let file: MappingFile = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    if file.version != 1 {
        return Err(bad(format!("unsupported version {}", file.version)));
    }
    Session::from_entries(file.entries).map_err(bad)
}

fn save_mapping(ctx: &Ctx, path: &Path, session: &Session) -> Result<(), ExitCode> {
    let file = MappingFile {
        version: 1,
        entries: session.entries().to_vec(),
    };
    let mut data = serde_json::to_vec_pretty(&file).unwrap_or_default();
    data.push(b'\n');
    let tmp = path.with_extension("tmp-redactly");
    let res = (|| -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    res.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ctx.fail(format!("{}: {e}", path.display()))
    })
}

fn summary(counts: &BTreeMap<String, u64>) -> String {
    counts
        .iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn mask(
    ctx: &Ctx,
    engine: &Engine,
    input: Option<&Path>,
    mapping: &Path,
    output: Option<&Path>,
) -> ExitCode {
    let t = ctx.t();
    let (_, text) = match read_input(ctx, input) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let mut session = match load_mapping(ctx, mapping, false) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let conflicts = session.conflicts(&text);
    if !conflicts.is_empty() {
        return ctx.fail(fill(t.mask_conflict, &[("list", &conflicts.join(", "))]));
    }
    session.reserve(&text);
    let masked = session.mask(engine, &text);
    let out = masked.as_deref().unwrap_or(&text);
    if let Err(c) = write_output(ctx, output, out.as_bytes()) {
        return c;
    }
    if let Err(c) = save_mapping(ctx, mapping, &session) {
        return c;
    }
    if masked.is_some() {
        ctx.note(fill(
            t.mask_done,
            &[
                ("n", &session.total_masked().to_string()),
                ("list", &summary(&session.counts)),
            ],
        ));
    } else {
        ctx.note(t.mask_nothing);
    }
    ctx.note(fill(
        t.mapping_written,
        &[("path", &mapping.display().to_string())],
    ));
    ExitCode::SUCCESS
}

fn unmask(ctx: &Ctx, input: Option<&Path>, mapping: &Path, output: Option<&Path>) -> ExitCode {
    let t = ctx.t();
    let (_, text) = match read_input(ctx, input) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let session = match load_mapping(ctx, mapping, true) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let restored = session.unmask(&text);
    let out = restored.as_ref().map(|(s, _)| s.as_str()).unwrap_or(&text);
    if let Err(c) = write_output(ctx, output, out.as_bytes()) {
        return c;
    }
    match restored {
        Some((_, n)) => ctx.note(fill(t.unmask_done, &[("n", &n.to_string())])),
        None => ctx.note(t.unmask_nothing),
    }
    ExitCode::SUCCESS
}

fn stats(ctx: &Ctx, cfg: &Config, path: Option<&Path>, json: bool) -> ExitCode {
    let t = ctx.t();
    let path = path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cfg.audit.path.clone());
    let p = path.display().to_string();
    let s = match audit::summarize(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ctx.fail(fill(t.stats_missing, &[("path", &p)]));
        }
        Err(e) => return ctx.fail(format!("{p}: {e}")),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&s).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    println!("{}", fill(t.stats_file, &[("path", &p)]));
    if s.requests == 0 {
        println!("{}", t.stats_empty);
    } else {
        println!(
            "{}",
            fill(t.stats_requests, &[("n", &s.requests.to_string())])
        );
        println!(
            "{}",
            fill(
                t.stats_masked_requests,
                &[("n", &s.requests_masked.to_string())]
            )
        );
        if s.unmasked_bodies > 0 {
            println!(
                "{}",
                fill(t.stats_unmasked, &[("n", &s.unmasked_bodies.to_string())])
            );
        }
        if let (Some(a), Some(b)) = (&s.first, &s.last) {
            println!("{}", fill(t.stats_period, &[("first", a), ("last", b)]));
        }
        if !s.masked.is_empty() {
            println!("{}", t.stats_by_type);
            for (k, v) in &s.masked {
                println!("  {k:<12} {v}");
            }
        }
    }
    if s.skipped_lines > 0 {
        println!(
            "{}",
            fill(t.stats_skipped, &[("n", &s.skipped_lines.to_string())])
        );
    }
    ExitCode::SUCCESS
}

fn run_proxy(ctx: &Ctx, mut cfg: Config, engine: Arc<Engine>, listen: Option<String>) -> ExitCode {
    let t = ctx.t();
    if let Some(l) = listen {
        cfg.proxy.listen = l;
        let errs = cfg.validate();
        if !errs.is_empty() {
            return ctx.fail(errs.join("\n  "));
        }
    }
    let audit_log = if cfg.audit.enabled {
        match AuditLog::open(&cfg.audit.path) {
            Ok(a) => a,
            Err(e) => return ctx.fail(format!("{}: {e}", cfg.audit.path.display())),
        }
    } else {
        AuditLog::disabled()
    };
    let state = match ProxyState::new(&cfg, engine, audit_log, ctx.lang) {
        Ok(s) => Arc::new(s),
        Err(e) => return ctx.fail(e),
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return ctx.fail(e.to_string()),
    };
    rt.block_on(async {
        let listener = match tokio::net::TcpListener::bind(&cfg.proxy.listen).await {
            Ok(l) => l,
            Err(e) => {
                return ctx.fail(fill(
                    t.proxy_bind_failed,
                    &[("addr", &cfg.proxy.listen), ("err", &e.to_string())],
                ))
            }
        };
        let addr = listener
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| cfg.proxy.listen.clone());
        eprintln!(
            "{}",
            fill(
                t.proxy_listening,
                &[("version", env!("CARGO_PKG_VERSION")), ("addr", &addr)]
            )
        );
        for r in &cfg.routes {
            eprintln!(
                "{}",
                fill(
                    t.proxy_route,
                    &[("prefix", &r.prefix), ("upstream", &r.upstream)]
                )
            );
        }
        if cfg.audit.enabled {
            eprintln!(
                "{}",
                fill(
                    t.proxy_audit,
                    &[("path", &cfg.audit.path.display().to_string())]
                )
            );
        } else {
            eprintln!("{}", t.proxy_audit_off);
        }
        eprintln!("{}", fill(t.proxy_stats, &[("addr", &addr)]));
        for w in cfg.warnings() {
            eprintln!("{}: {w}", t.warning);
        }
        if let Err(e) = proxy::serve(listener, state, shutdown_signal()).await {
            return ctx.fail(e.to_string());
        }
        eprintln!("{}", t.proxy_stopped);
        ExitCode::SUCCESS
    })
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        let term = async {
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(mut s) => {
                    s.recv().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = term => {}
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}
