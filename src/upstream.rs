use crate::config::Config;
use reqwest::{Client, Proxy};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Upstream {
    client: Client,
    cfg: Config,
}

#[derive(Debug, Clone)]
pub struct LoginResult {
    pub ok: bool,
    pub code: Option<i64>,
    pub msg: String,
    /// Raw upstream response, kept so the UI can show what came back.
    pub raw: Value,
    /// Extracted auth token, if any.
    pub token: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UserInfo {
    pub raw: Value,
    pub ewm_code: Option<String>,
    pub floors: Vec<String>,
    pub display_name: String,
}

impl Upstream {
    pub fn new(cfg: Config) -> Self {
        let mut builder = Client::builder()
            .user_agent(&cfg.user_agent)
            .danger_accept_invalid_certs(true) // upstream uses a self-signed cert in some networks
            .timeout(std::time::Duration::from_secs(20));

        // Respect HTTP(S)_PROXY when present (needed on some dev networks).
        // reqwest does not read proxy env vars automatically.
        if let Ok(proxy) = std::env::var("HTTPS_PROXY").or_else(|_| std::env::var("https_proxy")) {
            if !proxy.trim().is_empty() {
                if let Ok(p) = Proxy::all(&proxy) {
                    builder = builder.proxy(p);
                }
            }
        }

        let client = builder.build().expect("build http client");
        Self { client, cfg }
    }

    /// Call the service-dispatch gateway with an arbitrary set of parameters.
    pub async fn call(&self, service: &str, extra: &[(&str, String)]) -> anyhow::Result<Value> {
        let mut q: Vec<(String, String)> = Vec::new();
        q.push((self.cfg.p_service.clone(), service.to_string()));
        for (k, v) in extra {
            q.push((k.to_string(), v.clone()));
        }
        let resp = self.client.get(self.cfg.endpoint()).query(&q).send().await?;
        let text = resp.text().await?;
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => Ok(v),
            Err(_) => Ok(json!({"_non_json": text})),
        }
    }

    pub async fn login(&self, account: &str, password: &str) -> anyhow::Result<LoginResult> {
        let extra = vec![
            (self.cfg.p_username.as_str(), account.to_string()),
            (self.cfg.p_password.as_str(), password.to_string()),
        ];
        let raw = self.call(&self.cfg.svc_login, &extra).await?;
        // ThinkPHP-style response: {"ret":200,"result":{"code":0/7/...,"msg":...},...}
        // Alternative response: {"code":0,"msg":...,"data":{...}}
        let (code, msg) = extract_code_msg(&raw);
        let token = extract_token(&raw, &self.cfg.p_token);
        Ok(LoginResult {
            ok: code.map(|c| c == 0).unwrap_or(false) || raw.get("token").is_some(),
            code,
            msg,
            raw,
            token,
        })
    }

    pub async fn get_base_info(&self, account: &str, token: Option<&str>) -> anyhow::Result<UserInfo> {
        let mut extra = vec![(self.cfg.p_username.as_str(), account.to_string())];
        if let Some(t) = token {
            extra.push((self.cfg.p_token.as_str(), t.to_string()));
        }
        let raw = self.call(&self.cfg.svc_base_info, &extra).await?;
        let ewm_code = find_first_str(&raw, &["ewmCode", "ewmcode", "EwmCode", "qrcode", "code"]);
        let floors = extract_floors(&raw);
        let display_name = find_first_str(&raw, &["userName", "realName", "name", "nickName"])
            .unwrap_or_else(|| account.to_string());
        Ok(UserInfo { raw, ewm_code, floors, display_name })
    }

    /// Request a resident QR code. Different builds expose this either as a
    /// service call or as the ewm.php page keyed by the ewmCode.
    pub async fn get_qrcode(&self, account: &str, token: Option<&str>) -> anyhow::Result<Value> {
        let mut extra = vec![(self.cfg.p_username.as_str(), account.to_string())];
        if let Some(t) = token {
            extra.push((self.cfg.p_token.as_str(), t.to_string()));
        }
        self.call(&self.cfg.svc_qrcode, &extra).await
    }

    pub fn qr_page_url(&self, code: &str) -> String {
        format!("{}{}", self.cfg.ewm_url, urlencoding::encode(code))
    }
}

/// Walk a JSON tree looking for the first string field whose key matches any candidate.
fn find_first_str(v: &Value, keys: &[&str]) -> Option<String> {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                if keys.iter().any(|cand| k.eq_ignore_ascii_case(cand)) {
                    if let Value::String(s) = val {
                        if !s.is_empty() { return Some(s.clone()); }
                    }
                }
            }
            for val in m.values() {
                if let Some(f) = find_first_str(val, keys) { return Some(f); }
            }
            None
        }
        Value::Array(a) => {
            for val in a {
                if let Some(f) = find_first_str(val, keys) { return Some(f); }
            }
            None
        }
        _ => None,
    }
}

fn extract_code_msg(v: &Value) -> (Option<i64>, String) {
    let mut code = v.get("code").and_then(|x| x.as_i64());
    let mut msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("").to_string();

    if let Some(r) = v.get("result") {
        if r.is_object() {
            if let Some(c) = r.get("code").and_then(|x| x.as_i64()) { code = Some(c); }
            if let Some(m) = r.get("msg").and_then(|x| x.as_str()) { msg = m.to_string(); }
        }
    }
    if msg.is_empty() {
        msg = find_first_str(v, &["message", "error", "errmsg"]).unwrap_or_default();
    }
    (code, msg)
}

fn extract_token(v: &Value, key: &str) -> Option<String> {
    for k in [key, "token", "userToken", "accessToken", "access_token", "session", "sid"] {
        if let Some(s) = find_first_str(v, &[k]) { return Some(s); }
    }
    None
}

fn extract_floors(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_strings_by_key(v, &["floor", "floorName", "floorNo", "louCeng", "lc"], &mut out);
    out.sort();
    out.dedup();
    out
}

fn collect_strings_by_key(v: &Value, keys: &[&str], out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                if keys.iter().any(|c| k.eq_ignore_ascii_case(c)) {
                    match val {
                        Value::String(s) => out.push(s.clone()),
                        Value::Number(n) => out.push(n.to_string()),
                        Value::Array(a) => {
                            for x in a {
                                match x {
                                    Value::String(s) => out.push(s.clone()),
                                    Value::Number(n) => out.push(n.to_string()),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                collect_strings_by_key(val, keys, out);
            }
        }
        Value::Array(a) => {
            for val in a { collect_strings_by_key(val, keys, out); }
        }
        _ => {}
    }
}
