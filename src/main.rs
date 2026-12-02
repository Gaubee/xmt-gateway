mod config;
mod upstream;
mod session;
mod qr_payload;

use axum::{
    extract::State,
    http::{header::CACHE_CONTROL, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{get, post},
    Router,
};
use config::Config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use session::Session;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tower_cookies::{cookie::SameSite, Cookie, CookieManagerLayer, Cookies};
use tracing::{info, warn};
use upstream::Upstream;

const COOKIE: &str = "xmt_sid";

#[derive(Clone)]
struct AppState {
    cfg: Arc<Config>,
    api: Arc<Upstream>,
    secret: Arc<String>,
    /// Caches the user info returned at login (keyed by account) so /qr does
    /// not need to re-fetch from upstream (those endpoints return 2001).
    info_cache: Arc<Mutex<HashMap<String, upstream::UserInfo>>>,
    /// Path to the on-disk cache. Persisting it lets a valid session cookie
    /// keep working after a server restart (auto-login recovers the QR too).
    cache_path: PathBuf,
}

/// Persist the whole info cache to a JSON file. Called after each login and
/// on startup load. The file holds sensitive data (encrypted CardPwd + token),
/// so it is written with 0600 permissions and must live outside version control.
fn save_info_cache(path: &PathBuf, cache: &HashMap<String, upstream::UserInfo>) {
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            warn!("create cache dir failed: {}", e);
            return;
        }
    }
    match serde_json::to_vec(cache) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(path, bytes) {
                warn!("write info cache failed: {}", e);
                return;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
        }
        Err(e) => warn!("serialize info cache failed: {}", e),
    }
}

fn load_info_cache(path: &PathBuf) -> HashMap<String, upstream::UserInfo> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            warn!("parse info cache failed, starting empty: {}", e);
            HashMap::new()
        }),
        Err(_) => HashMap::new(),
    }
}

#[derive(Serialize)]
struct ApiResp<T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    msg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
}

fn ok<T: Serialize>(data: T) -> Json<ApiResp<T>> {
    Json(ApiResp { ok: true, msg: None, data: Some(data) })
}
fn ok_msg(msg: &str) -> Json<ApiResp<Value>> {
    Json(ApiResp { ok: true, msg: Some(msg.to_string()), data: None })
}
fn err(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"ok": false, "msg": msg}))).into_response()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cfg_path = std::env::var("CONFIG").unwrap_or_else(|_| "config.toml".to_string());
    let cfg = Config::load(&cfg_path)?;
    let listen = cfg.listen.clone();
    // Where to persist the login info cache. Override via CACHE_PATH so the
    // container can bind-mount a durable volume (single shared user store).
    let cache_path = std::env::var("CACHE_PATH").map(PathBuf::from).unwrap_or_else(|_| {
        Path::new(&cfg_path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("data")
            .join("info_cache.json")
    });
    let info_cache = load_info_cache(&cache_path);
    info!("loaded {} cached user session(s)", info_cache.len());

    let secret = {
        let mut s = cfg.access_password.clone();
        if s.is_empty() {
            warn!("access_password is empty — set a strong password in config.toml");
            s = "change-me-in-config".to_string();
        }
        format!("xmt-gateway::{}", s)
    };

    let state = AppState {
        cfg: Arc::new(cfg),
        api: Arc::new(Upstream::new(Config::load(&cfg_path)?)),
        secret: Arc::new(secret),
        info_cache: Arc::new(Mutex::new(info_cache)),
        cache_path,
    };

    // Frontend is served from the same origin (Rust serves dist/), and the Vite
    // dev server proxies /api, so no CORS layer is required.
    let api_routes = Router::new()
        .route("/health", get(health))
        .route("/login", post(login).get(login_info))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/qr", get(qr))
        .route("/visitor", post(visitor))
        .with_state(state.clone());

    let app = Router::new()
        .nest("/api", api_routes)
        .layer(CookieManagerLayer::new())
        .layer(axum::middleware::from_fn(no_cache_api))
        .fallback(serve_spa);

    info!("listening on {}", listen);
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> &'static str { "ok" }

/// Ensure API responses are never cached by browsers/proxies — sessions and
/// QR payloads are time-sensitive.
async fn no_cache_api(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut resp = next.run(req).await;
    if is_api {
        resp.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

/// Serve the compiled frontend (dist/) with SPA fallback. In dev, Vite handles this.
async fn serve_spa(uri: axum::http::Uri) -> Response {
    let path = uri.path();
    let dist = std::path::Path::new("dist");
    let is_spa = path == "/" || !path.contains('.');
    let candidate = if is_spa {
        dist.join("index.html")
    } else {
        dist.join(path.trim_start_matches('/'))
    };
    match tokio::fs::read(&candidate).await {
        Ok(bytes) => {
            let name = candidate.to_string_lossy().to_lowercase();
            let content_type = if name.ends_with(".js") {
                "application/javascript"
            } else if name.ends_with(".css") {
                "text/css"
            } else if name.ends_with(".svg") {
                "image/svg+xml"
            } else if name.ends_with(".woff2") {
                "font/woff2"
            } else if name.ends_with(".png") {
                "image/png"
            } else if name.ends_with(".webmanifest") {
                "application/manifest+json"
            } else { "text/html; charset=utf-8" };

            // Cache policy is set HERE (not via nginx add_header, which is
            // skipped when the server block uses `if`). This is authoritative
            // regardless of the reverse proxy layer.
            //  - sw.js / manifest / app shell must revalidate so new deploys
            //    are discovered and stale service-worker caches never stick;
            //  - hashed /assets/ files can be cached forever (content hash in
            //    the filename changes on every build).
            let cache = if path.contains("/assets/") && !is_spa {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache, no-store, must-revalidate"
            };
            let mut headers = HeaderMap::new();
            headers.insert(axum::http::header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            headers.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
            (headers, bytes).into_response()
        }
        Err(_) => (StatusCode::NOT_FOUND, "Frontend not built. Run `npm run build` in xmt-web, or use Vite dev server.").into_response(),
    }
}

fn current_session(st: &AppState, cookies: &Cookies) -> Option<Session> {
    cookies.get(COOKIE).and_then(|c| session::decode(c.value(), &st.secret))
}
fn require_auth(st: &AppState, cookies: &Cookies) -> Result<Session, Response> {
    current_session(st, cookies).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "未登录或会话已过期"))
}

fn set_cookie(cookies: &Cookies, st: &AppState, sess: &Session) {
    let val = session::encode(sess, &st.secret);
    // Persistent cookie (max-age): survives browser restarts so auto-login can
    // restore the session without asking for the account/password again.
    let max_age = time::Duration::seconds(st.cfg.session_hours * 3600);
    cookies.add(
        Cookie::build((COOKIE, val))
            .http_only(true)
            .path("/")
            .same_site(SameSite::Lax)
            .max_age(max_age)
            .into(),
    );
}

#[derive(Debug, Deserialize)]
struct LoginBody {
    account: String,
    password: String,
}

#[derive(Serialize)]
struct LoginInfo {
    manual_token_mode: bool,
    need_access_password: bool,
    visitor_max_hours: i64,
    visitor_max_uses: i64,
}

async fn login_info(State(st): State<AppState>) -> Json<ApiResp<LoginInfo>> {
    ok(LoginInfo {
        manual_token_mode: st.cfg.manual_token_mode,
        need_access_password: !st.cfg.access_password.is_empty(),
        visitor_max_hours: st.cfg.visitor_max_hours,
        visitor_max_uses: st.cfg.visitor_max_uses,
    })
}

async fn login(
    State(st): State<AppState>,
    cookies: Cookies,
    axum::Json(body): axum::Json<LoginBody>,
) -> Response {
    let account = body.account.trim().to_string();
    let password = body.password.trim().to_string();
    if account.is_empty() || password.is_empty() {
        return err(StatusCode::BAD_REQUEST, "账号和密码不能为空");
    }

    // The shared access password is NOT a substitute for the upstream account.
    // Signing in with it used to create an admin session with no token and no
    // cached user info, which made /api/qr return an empty result (no QR code).
    if !st.cfg.access_password.is_empty() && password == st.cfg.access_password {
        return err(
            StatusCode::UNAUTHORIZED,
            "访问密码不是登录密码，请使用小门童 APP 的账号和密码登录",
        );
    }

    let (token, login_ok, msg, user_info) = if st.cfg.manual_token_mode {
        (Some(password.clone()), true, "已使用手动 Token 模式".to_string(), None)
    } else {
        match st.api.login(&account, &password).await {
            Ok(res) => {
                info!("upstream login code={:?} msg={} has_info={}", res.code, res.msg,
                      res.info.ewm_code.is_some());
                (res.token.clone(), res.ok, res.msg, Some(res.info))
            }
            Err(e) => {
                warn!("login request failed: {}", e);
                (None, false, format!("上游请求失败：{}", e), None)
            }
        }
    };

    if !(login_ok || st.cfg.manual_token_mode) {
        return err(StatusCode::UNAUTHORIZED, &format!("登录失败：{}", msg));
    }

    // Cache user info for the /qr endpoint, and persist it so a valid cookie
    // still yields a QR code after a server/container restart.
    if let Some(ui) = user_info {
        if let Ok(mut c) = st.info_cache.lock() {
            c.insert(account.clone(), ui);
            save_info_cache(&st.cache_path, &c);
        }
    }

    let sess = session::new_session(account.clone(), token, st.cfg.session_hours, false);
    set_cookie(&cookies, &st, &sess);
    ok(json!({"admin": false, "account": account})).into_response()
}

async fn logout(cookies: Cookies) -> Response {
    cookies.remove(Cookie::from(COOKIE));
    ok_msg("已退出").into_response()
}

#[derive(Serialize)]
struct MeInfo {
    account: String,
    expires_at: String,
    is_admin: bool,
}

async fn me(State(st): State<AppState>, cookies: Cookies) -> Response {
    let sess = match require_auth(&st, &cookies) { Ok(s) => s, Err(e) => return e };
    ok(MeInfo {
        account: sess.account,
        expires_at: chrono::DateTime::<chrono::Local>::from(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(sess.exp as u64)
        ).format("%Y-%m-%d %H:%M").to_string(),
        is_admin: sess.is_admin,
    }).into_response()
}

#[derive(Serialize)]
struct QrInfo {
    ewm_code: Option<String>,
    /// The raw payload that the frontend encodes into a QR image.
    qr_content: Option<String>,
    /// When this payload was generated (Unix seconds) and how long it stays valid.
    /// The APP regenerates the payload each time the QR popup opens (30 min validity),
    /// so the browser must refresh before `generated_at + valid_seconds`.
    generated_at: i64,
    valid_seconds: i64,
    qr_url: Option<String>,
    floors: Vec<String>,
    /// Display name (true_name).
    display_name: String,
    /// Sanitized community summary — never expose token / id-card / raw fields.
    communities: Vec<Value>,
}

/// Build a safe, minimal community summary for the browser.
fn community_summary(info: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(xq) = info.get("xiaoqu_info").and_then(|x| x.as_array()) {
        for item in xq {
            let pick = |k: &str| item.get(k).cloned().unwrap_or(Value::Null);
            out.push(json!({
                "name": pick("xiaoqu_name"),
                "menpai": pick("menpai"),
                "fangjian": pick("fangjian"),
                "lcqx": pick("lcqx"),
                "rlcqx": pick("rlcqx"),
                "qrcodetime": pick("qrcodetime"),
                "qrcodenumber": pick("qrcodenumber"),
            }));
        }
    }
    out
}

async fn qr(State(st): State<AppState>, cookies: Cookies) -> Response {
    let sess = match require_auth(&st, &cookies) { Ok(s) => s, Err(e) => return e };

    // Prefer info captured at login (upstream GetBaseInfo returns code 2001).
    let cached = st.info_cache.lock().ok()
        .and_then(|c| c.get(&sess.account).cloned());
    let info = match cached {
        Some(i) => i,
        None => match st.api.get_base_info(&sess.account, sess.token.as_deref()).await {
            Ok(i) => i,
            Err(e) => {
                warn!("get_base_info failed: {}", e);
                return err(StatusCode::BAD_GATEWAY, &format!("获取用户信息失败：{}", e));
            }
        }
    };
    let ewm_code = info.ewm_code.clone();
    let qr_url = ewm_code.as_ref().map(|c| st.api.qr_page_url(c));
    let communities = community_summary(&info.raw);

    // Build the exact APP QR payload server-side and hand the raw text to the SPA,
    // which only renders it into a QR image.
    // The APP regenerates the payload every time the QR popup opens, with a
    // fixed 30-minute validity (MyQRcodePop: getEndDateTime(now, "30")).
    // We generate a fresh payload on EVERY /api/qr call so the browser can
    // simply re-request to refresh, and tell the client when it expires.
    let validity_minutes = 30i64;
    let now = chrono::Local::now();
    let generated_at = now.timestamp();
    let valid_seconds = validity_minutes * 60;
    let first = info.raw.get("xiaoqu_info").and_then(|x| x.as_array())
        .and_then(|a| a.first());
    let qr_content = match first {
        Some(x) => {
            let s = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let fields = qr_payload::QrFields {
                card_pwd: s("CardPwd"),
                lcqx: s("lcqx"),
                ewm_dy: x.get("ewmCode").and_then(|e| e.get("dy")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                ewm_mj: x.get("ewmCode").and_then(|e| e.get("mj")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                fangjian: s("fangjian"),
                user_id: s("user_id"),
                call_method: s("call_method"),
                minutes: validity_minutes,
            };
            match qr_payload::build_payload(&fields, &now) {
                Ok(p) => Some(p),
                Err(e) => {
                    warn!("build QR payload failed: {}", e);
                    None
                }
            }
        }
        None => None,
    };

    ok(QrInfo {
        ewm_code,
        qr_content,
        generated_at,
        valid_seconds,
        qr_url,
        floors: info.floors,
        display_name: info.display_name,
        communities,
    }).into_response()
}

#[derive(Debug, Deserialize)]
struct VisitorBody {
    hours: i64,
    uses: i64,
    note: Option<String>,
}

#[derive(Serialize)]
struct VisitorResult {
    ok: bool,
    msg: String,
    hours: i64,
    uses: i64,
    /// Raw payload the frontend encodes into a QR image (same $OPEN protocol).
    qr_content: Option<String>,
    /// Human-readable validity window.
    valid_until: Option<String>,
    /// Raw upstream response (for diagnostics).
    upstream: Value,
}

async fn visitor(
    State(st): State<AppState>,
    cookies: Cookies,
    axum::Json(body): axum::Json<VisitorBody>,
) -> Response {
    let sess = match require_auth(&st, &cookies) { Ok(s) => s, Err(e) => return e };
    let hours = body.hours.clamp(1, st.cfg.visitor_max_hours);
    let uses = body.uses.clamp(1, st.cfg.visitor_max_uses);

    // Get the cached login info (contains xiaoqu_id, CardPwd, floors, etc.).
    let info = st.info_cache.lock().ok()
        .and_then(|c| c.get(&sess.account).cloned())
        .unwrap_or_default();
    let xq = info.raw.get("xiaoqu_info").and_then(|x| x.as_array())
        .and_then(|a| a.first());
    let xq_id = xq.and_then(|x| x.get("xiaoqu_id").and_then(|v| v.as_str()))
        .or_else(|| xq.and_then(|x| x.get("id").and_then(|v| v.as_str())))
        .unwrap_or("").to_string();

    let now = chrono::Local::now();
    // APP: getVisitorIndex uses yxq_time = now + (hours*60) minutes, "yyyy-MM-dd HH:mm:ss".
    let end_dt = now + chrono::Duration::hours(hours);
    let yxq_time = end_dt.format("%Y-%m-%d %H:%M:%S").to_string();

    let upstream = if xq_id.is_empty() {
        json!({"ret": 0, "msg": "未找到小区ID (xiaoqu_id)"})
    } else {
        match st.api.get_visitor_index(&xq_id, &yxq_time).await {
            Ok(v) => v,
            Err(e) => {
                warn!("get_visitor_index failed: {}", e);
                json!({"ret": 0, "msg": format!("获取访客索引失败：{}", e)})
            }
        }
    };

    // Parse ret/code. APP expects ret==200 && result.code==0 with info.{indexes,circle}.
    let ret = upstream.get("ret").and_then(|v| v.as_i64()).unwrap_or(0);
    let code = upstream.get("result").and_then(|r| r.get("code")).and_then(|v| v.as_i64()).unwrap_or(-1);
    let success = ret == 200 && code == 0;

    let mut qr_content = None;
    let mut msg = if success {
        "访客二维码已生成".to_string()
    } else {
        upstream.get("msg").and_then(|v| v.as_str()).unwrap_or("上游未确认").to_string()
    };

    if success {
        let info_val = upstream.get("result").and_then(|r| r.get("info"));
        let indexes = info_val.and_then(|i| i.get("indexes")).and_then(|v| v.as_i64()).unwrap_or(0);
        let circle = info_val.and_then(|i| i.get("circle")).and_then(|v| v.as_i64()).unwrap_or(1);
        // APP: index = circle + "" + indexes  (string concatenation)
        let index = format!("{}{}", circle, indexes);

        // start_time = end_time - 10 minutes, "yyyyMMddHHmmss" (QRCodeUtil.createNewQRcode)
        let start_dt = end_dt - chrono::Duration::minutes(10);
        let start_time = start_dt.format("%Y%m%d%H%M%S").to_string();

        if let Some(x) = xq {
            let s = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let base = qr_payload::QrFields {
                card_pwd: s("CardPwd"),
                lcqx: s("lcqx"),
                ewm_dy: x.get("ewmCode").and_then(|e| e.get("dy")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                ewm_mj: x.get("ewmCode").and_then(|e| e.get("mj")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                fangjian: s("fangjian"),
                user_id: s("user_id"),
                call_method: s("call_method"),
                minutes: hours * 60, // visitor validity = N hours
            };
            let vf = qr_payload::VisitorFields {
                base,
                index,
                times: uses.to_string(),
                start_time,
            };
            match qr_payload::build_visitor_payload(&vf, &now) {
                Ok(p) => qr_content = Some(p),
                Err(e) => {
                    warn!("build visitor payload failed: {}", e);
                    msg = format!("二维码生成失败：{}", e);
                }
            }
        }
    }

    ok(VisitorResult {
        ok: success,
        msg,
        hours,
        uses,
        qr_content,
        valid_until: Some(yxq_time),
        upstream,
    }).into_response()
}
