mod config;
mod upstream;
mod session;
mod qr_payload;

use axum::{
    extract::{Form, State},
    http::{header::SET_COOKIE, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{get, post},
    Router,
};
use config::Config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use session::Session;
use std::collections::HashMap;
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
        info_cache: Arc::new(Mutex::new(HashMap::new())),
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
        .fallback(serve_spa);

    info!("listening on {}", listen);
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> &'static str { "ok" }

/// Serve the compiled frontend (dist/) with SPA fallback. In dev, Vite handles this.
async fn serve_spa(uri: axum::http::Uri) -> Response {
    let path = uri.path();
    let dist = std::path::Path::new("dist");
    let candidate = if path == "/" || !path.contains('.') {
        dist.join("index.html")
    } else {
        dist.join(path.trim_start_matches('/'))
    };
    match tokio::fs::read(&candidate).await {
        Ok(bytes) => {
            let content_type = if candidate.to_string_lossy().ends_with(".js") {
                "application/javascript"
            } else if candidate.to_string_lossy().ends_with(".css") {
                "text/css"
            } else if candidate.to_string_lossy().ends_with(".svg") {
                "image/svg+xml"
            } else { "text/html; charset=utf-8" };
            ([(axum::http::header::CONTENT_TYPE, content_type)], bytes).into_response()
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
    cookies.add(
        Cookie::build((COOKIE, val))
            .http_only(true)
            .path("/")
            .same_site(SameSite::Lax)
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

    // Cache user info for the /qr endpoint.
    if let Some(ui) = user_info {
        if let Ok(mut c) = st.info_cache.lock() {
            c.insert(account.clone(), ui);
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
                minutes: 30, // APP popup uses a fixed 30-minute validity
            };
            let now = chrono::Local::now();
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

    let mut extra: Vec<(&str, String)> = vec![
        (st.cfg.p_username.as_str(), sess.account.clone()),
        ("hour", hours.to_string()),
        ("validTime", hours.to_string()),
        ("uses", uses.to_string()),
        ("num", uses.to_string()),
    ];
    if let Some(t) = sess.token.as_deref() {
        extra.push((st.cfg.p_token.as_str(), t.to_string()));
    }
    let upstream = match st.api.call(&st.cfg.svc_visitor_save, &extra).await {
        Ok(v) => v,
        Err(e) => {
            warn!("visitor submit failed: {}", e);
            json!({"error": e.to_string()})
        }
    };
    let msg = if upstream.get("result").is_some() || upstream.get("code").and_then(|c| c.as_i64()).map(|c| c == 0 || c == 200).unwrap_or(false) {
        "已提交上游".to_string()
    } else {
        "上游未确认，请抓包核对 Version.SaveVisitorQr 参数".to_string()
    };
    ok(VisitorResult { ok: true, msg, hours, uses, upstream }).into_response()
}
