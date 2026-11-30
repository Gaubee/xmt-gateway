use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
pub struct Session {
    pub account: String,
    pub token: Option<String>,
    pub exp: i64,
    pub is_admin: bool,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn sign(payload: &str, secret: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Serialize session into a signed cookie value: base64(json).signature
pub fn encode(s: &Session, secret: &str) -> String {
    let json = serde_json::json!({
        "account": s.account,
        "token": s.token,
        "exp": s.exp,
        "admin": s.is_admin,
    }).to_string();
    let payload = URL_SAFE_NO_PAD.encode(json.as_bytes());
    format!("{}.{}", payload, sign(&payload, secret))
}

pub fn decode(cookie: &str, secret: &str) -> Option<Session> {
    let (payload, sig) = cookie.split_once('.')?;
    if sign(payload, secret) != sig { return None; }
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exp = v.get("exp")?.as_i64()?;
    if exp < now() { return None; }
    Some(Session {
        account: v.get("account")?.as_str()?.to_string(),
        token: v.get("token").and_then(|t| t.as_str()).map(|s| s.to_string()),
        exp,
        is_admin: v.get("admin").and_then(|b| b.as_bool()).unwrap_or(false),
    })
}

pub fn new_session(account: String, token: Option<String>, hours: i64, is_admin: bool) -> Session {
    Session { account, token, exp: now() + hours * 3600, is_admin }
}
