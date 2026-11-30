//! The local reverse proxy.
//!
//! For each request: pick the route by path prefix, mask the JSON body,
//! forward it with the original headers (auth included, never logged),
//! then restore placeholders in the response. Streams (SSE) are restored
//! event by event; other JSON and text responses are buffered and
//! restored as a whole; anything else passes through untouched.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use futures_util::StreamExt;
use serde_json::{json, Value};

use crate::audit::{now_rfc3339, AuditLog, Record, SharedStats};
use crate::config::{Config, INTERNAL_PREFIX};
use crate::detect::Engine;
use crate::i18n::{fill, Lang};
use crate::json::{mask_value, unmask_value};
use crate::mask::Session;
use crate::sse::SseRestorer;

pub struct Route {
    pub prefix: String,
    pub upstream: String,
}

pub struct ProxyState {
    engine: Arc<Engine>,
    client: reqwest::Client,
    routes: Vec<Route>,
    skip_keys: Vec<String>,
    max_body: usize,
    forward_non_json: bool,
    log_requests: bool,
    lang: Lang,
    audit: AuditLog,
    pub stats: SharedStats,
}

impl ProxyState {
    pub fn new(
        cfg: &Config,
        engine: Arc<Engine>,
        audit: AuditLog,
        lang: Lang,
    ) -> Result<ProxyState, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(cfg.proxy.connect_timeout_secs))
            .read_timeout(Duration::from_secs(cfg.proxy.read_timeout_secs))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("redactly/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?;
        let mut routes: Vec<Route> = cfg
            .routes
            .iter()
            .map(|r| Route {
                prefix: r.prefix.clone(),
                upstream: r.upstream.trim_end_matches('/').to_string(),
            })
            .collect();
        // Longest prefix first so that "/openai/v2" wins over "/openai".
        routes.sort_by_key(|r| std::cmp::Reverse(r.prefix.len()));
        Ok(ProxyState {
            engine,
            client,
            routes,
            skip_keys: cfg.proxy.skip_keys.clone(),
            max_body: (cfg.proxy.max_body_mb as usize) * 1024 * 1024,
            forward_non_json: cfg.proxy.non_json == "forward",
            log_requests: cfg.proxy.log_requests,
            lang,
            audit,
            stats: SharedStats::new(),
        })
    }

    fn route_for(&self, path: &str) -> Option<&Route> {
        self.routes.iter().find(|r| {
            r.prefix == "/"
                || path == r.prefix
                || (path.starts_with(&r.prefix)
                    && path.as_bytes().get(r.prefix.len()) == Some(&b'/'))
        })
    }
}

pub fn router(state: Arc<ProxyState>) -> Router {
    Router::new().fallback(handle).with_state(state)
}

/// Serves until `shutdown` completes.
pub async fn serve(
    listener: tokio::net::TcpListener,
    state: Arc<ProxyState>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    use axum::serve::ListenerExt;
    // Streamed answers are many small writes; without TCP_NODELAY they can
    // wait for delayed ACKs (about 40 ms each on Linux).
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
}

fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    let body = json!({"error": {"type": "redactly_error", "message": msg.into()}});
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn is_hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-connection"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

fn content_type(h: &HeaderMap) -> String {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn is_json_type(ct: &str) -> bool {
    let mime = ct.split(';').next().unwrap_or("").trim();
    mime == "application/json" || mime.ends_with("+json")
}

fn is_text_type(ct: &str) -> bool {
    ct.starts_with("text/") && !ct.starts_with("text/event-stream")
}

fn counts_list(counts: &BTreeMap<String, u64>) -> String {
    counts
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

async fn handle(State(st): State<Arc<ProxyState>>, req: Request) -> Response {
    let started = Instant::now();
    let (parts, body) = req.into_parts();
    let path = parts.uri.path().to_string();

    if path == INTERNAL_PREFIX || path.starts_with(&format!("{INTERNAL_PREFIX}/")) {
        return internal(&st, &path);
    }
    let Some(route) = st.route_for(&path) else {
        return error(
            StatusCode::NOT_FOUND,
            format!(
                "no route for {path}; configured prefixes: {}",
                st.routes
                    .iter()
                    .map(|r| r.prefix.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    };
    let rest = if route.prefix == "/" {
        &path[..]
    } else {
        &path[route.prefix.len()..]
    };
    let mut url = format!("{}{}", route.upstream, rest);
    if let Some(q) = parts.uri.query() {
        url.push('?');
        url.push_str(q);
    }

    let bytes = match axum::body::to_bytes(body, st.max_body).await {
        Ok(b) => b,
        Err(_) => {
            st.stats.update(|s| s.rejected += 1);
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body is larger than proxy.max_body_mb",
            );
        }
    };

    // Mask the request body.
    let mut session = Session::new();
    let mut unmasked_body = false;
    let ct = content_type(&parts.headers);
    let out_body: Bytes = if bytes.is_empty() {
        bytes
    } else if is_json_type(&ct) || (ct.is_empty() && looks_like_json(&bytes)) {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(mut v) => {
                if mask_value(&mut v, &st.engine, &mut session, &st.skip_keys) {
                    match serde_json::to_vec(&v) {
                        Ok(b) => Bytes::from(b),
                        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
                    }
                } else {
                    bytes
                }
            }
            Err(e) => {
                st.stats.update(|s| s.rejected += 1);
                return error(
                    StatusCode::BAD_REQUEST,
                    format!("request body is not valid JSON ({e}); nothing was sent upstream"),
                );
            }
        }
    } else if is_text_type(&ct) && std::str::from_utf8(&bytes).is_ok() {
        let text = std::str::from_utf8(&bytes).unwrap_or_default();
        session.reserve(text);
        match session.mask(&st.engine, text) {
            Some(m) => Bytes::from(m),
            None => bytes,
        }
    } else if st.forward_non_json {
        unmasked_body = true;
        bytes
    } else {
        st.stats.update(|s| s.rejected += 1);
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!(
                "request body of type {:?} cannot be scanned, so it was not sent upstream (set proxy.non_json = \"forward\" to allow it)",
                if ct.is_empty() { "unknown" } else { ct.as_str() }
            ),
        );
    };

    // Forward.
    let mut headers = HeaderMap::new();
    for (name, value) in parts.headers.iter() {
        if is_hop_by_hop(name)
            || name == header::HOST
            || name == header::CONTENT_LENGTH
            || name == header::ACCEPT_ENCODING
            || name == header::EXPECT
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    // Responses must arrive uncompressed so placeholders can be restored.
    headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );

    let upstream = st
        .client
        .request(parts.method.clone(), &url)
        .headers(headers)
        .body(out_body)
        .send()
        .await;
    let resp = match upstream {
        Ok(r) => r,
        Err(e) => {
            st.stats.update(|s| s.upstream_errors += 1);
            let msg = format!(
                "upstream {} unreachable: {}",
                route.upstream,
                error_chain(&e)
            );
            log_line(
                &st,
                &parts.method,
                &path,
                502,
                &session,
                unmasked_body,
                started,
            );
            return error(StatusCode::BAD_GATEWAY, msg);
        }
    };

    let status = resp.status();
    let total = session.total_masked();
    let counts = session.counts.clone();
    st.stats.update(|s| {
        s.requests += 1;
        if total > 0 {
            s.requests_masked += 1;
        }
        for (k, v) in &counts {
            *s.masked.entry(k.clone()).or_insert(0) += v;
        }
    });
    let rec = Record {
        ts: now_rfc3339(),
        route: route.prefix.clone(),
        method: parts.method.to_string(),
        path: path.clone(),
        status: status.as_u16(),
        masked: counts,
        unmasked_body,
        duration_ms: started.elapsed().as_millis() as u64,
    };
    if let Err(e) = st.audit.write(&rec) {
        eprintln!("redactly: audit log write failed: {e}");
    }
    log_line(
        &st,
        &parts.method,
        &path,
        status.as_u16(),
        &session,
        unmasked_body,
        started,
    );

    let mut out_headers = HeaderMap::new();
    for (name, value) in resp.headers().iter() {
        if is_hop_by_hop(name) || name == header::CONTENT_LENGTH {
            continue;
        }
        out_headers.append(name.clone(), value.clone());
    }
    let resp_ct = content_type(resp.headers());
    let encoded = resp
        .headers()
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"));

    let session = Arc::new(session);
    let body = if session.is_empty() || encoded {
        if encoded && !session.is_empty() {
            eprintln!("redactly: upstream sent a compressed response; placeholders in it cannot be restored");
        }
        Body::from_stream(resp.bytes_stream())
    } else if resp_ct.starts_with("text/event-stream") {
        sse_body(resp, session, st.clone())
    } else if is_json_type(&resp_ct) || is_text_type(&resp_ct) {
        match read_limited(resp, st.max_body).await {
            Ok(bytes) => {
                let (out, n) = restore_buffered(&bytes, &session, is_json_type(&resp_ct));
                st.stats.update(|s| s.restored += n as u64);
                Body::from(out)
            }
            Err(msg) => {
                st.stats.update(|s| s.upstream_errors += 1);
                return error(StatusCode::BAD_GATEWAY, msg);
            }
        }
    } else {
        Body::from_stream(resp.bytes_stream())
    };

    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = out_headers;
    response
}

fn internal(st: &ProxyState, path: &str) -> Response {
    match path {
        "/_redactly/stats" => {
            let body = serde_json::to_string_pretty(&st.stats.snapshot()).unwrap_or_default();
            ([(header::CONTENT_TYPE, "application/json")], body).into_response()
        }
        "/_redactly/health" => (
            [(header::CONTENT_TYPE, "application/json")],
            "{\"status\":\"ok\"}",
        )
            .into_response(),
        _ => error(
            StatusCode::NOT_FOUND,
            "unknown redactly endpoint; try /_redactly/stats",
        ),
    }
}

fn looks_like_json(b: &[u8]) -> bool {
    matches!(
        b.iter().find(|c| !c.is_ascii_whitespace()),
        Some(b'{') | Some(b'[')
    )
}

fn error_chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(inner) = src {
        s.push_str(": ");
        s.push_str(&inner.to_string());
        src = inner.source();
    }
    s
}

fn log_line(
    st: &ProxyState,
    method: &axum::http::Method,
    path: &str,
    status: u16,
    session: &Session,
    unmasked_body: bool,
    started: Instant,
) {
    if !st.log_requests {
        return;
    }
    let t = st.lang.texts();
    let mut what = if session.counts.is_empty() {
        t.log_nothing.to_string()
    } else {
        fill(t.log_masked, &[("list", &counts_list(&session.counts))])
    };
    if unmasked_body {
        what.push_str("; ");
        what.push_str(t.log_unmasked_body);
    }
    eprintln!(
        "{} {method} {path} -> {status} | {what} | {} ms",
        now_rfc3339(),
        started.elapsed().as_millis()
    );
}

async fn read_limited(resp: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| format!("reading upstream response failed: {}", error_chain(&e)))?;
        if out.len() + chunk.len() > limit {
            return Err("upstream response is larger than proxy.max_body_mb".into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Restores a complete response body. JSON is restored value by value (so
/// escaped placeholders such as `<EMAIL_1>` are found too and the
/// result stays valid JSON); anything else as plain text.
pub fn restore_buffered(bytes: &[u8], session: &Session, json: bool) -> (Vec<u8>, usize) {
    if json {
        if let Ok(mut v) = serde_json::from_slice::<Value>(bytes) {
            let n = unmask_value(&mut v, session);
            if n == 0 {
                return (bytes.to_vec(), 0);
            }
            if let Ok(out) = serde_json::to_vec(&v) {
                return (out, n);
            }
        }
    }
    match std::str::from_utf8(bytes)
        .ok()
        .and_then(|t| session.unmask(t))
    {
        Some((text, n)) => (text.into_bytes(), n),
        None => (bytes.to_vec(), 0),
    }
}

fn sse_body(resp: reqwest::Response, session: Arc<Session>, st: Arc<ProxyState>) -> Body {
    struct S {
        upstream: futures_util::stream::BoxStream<'static, reqwest::Result<Bytes>>,
        restorer: SseRestorer,
        done: bool,
        st: Arc<ProxyState>,
    }
    let state = S {
        upstream: resp.bytes_stream().boxed(),
        restorer: SseRestorer::new(session),
        done: false,
        st,
    };
    let stream = futures_util::stream::unfold(state, |mut s| async move {
        if s.done {
            return None;
        }
        loop {
            match s.upstream.next().await {
                Some(Ok(chunk)) => {
                    let out = s.restorer.push(&chunk);
                    if !out.is_empty() {
                        return Some((Ok::<Bytes, std::io::Error>(Bytes::from(out)), s));
                    }
                }
                Some(Err(e)) => {
                    s.done = true;
                    let msg = error_chain(&e);
                    return Some((Err(std::io::Error::other(msg)), s));
                }
                None => {
                    s.done = true;
                    let out = s.restorer.finish();
                    let n = s.restorer.restored as u64;
                    s.st.stats.update(|x| x.restored += n);
                    return if out.is_empty() {
                        None
                    } else {
                        Some((Ok(Bytes::from(out)), s))
                    };
                }
            }
        }
    });
    Body::from_stream(stream)
}
