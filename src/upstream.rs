use crate::config::Config;
use md5::Digest as Md5Digest;
use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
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
    /// Extracted auth token (userAccessToken), if any.
    pub token: Option<String>,
    /// User id returned in info (used by subsequent calls).
    pub user_id: Option<String>,
    /// Prepared user info (xiaoqu_info, ewmCode, floors) from the login response.
    pub info: UserInfo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

    /// Call the service-dispatch gateway with POST form parameters.
    /// All XiaoMenTong service calls use `@POST` + `@FormUrlEncoded`.
    pub async fn call(&self, service: &str, extra: &[(&str, String)]) -> anyhow::Result<Value> {
        let mut form: Vec<(String, String)> = Vec::new();
        form.push((self.cfg.p_service.clone(), service.to_string()));
        for (k, v) in extra {
            form.push((k.to_string(), v.clone()));
        }
        let resp = self.client.post(self.cfg.endpoint()).form(&form).send().await?;
        let text = resp.text().await?;
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => Ok(v),
            Err(_) => Ok(json!({"_non_json": text})),
        }
    }

    /// Login with account + password.
    /// The APP posts 8 fields; `login_device=1` is required for the response
    /// to include the full `info` object (token, ewmCode, xiaoqu_info).
    pub async fn login(&self, account: &str, password: &str) -> anyhow::Result<LoginResult> {
        let extra = vec![
            (self.cfg.p_username.as_str(), account.to_string()),
            (self.cfg.p_password.as_str(), password.to_string()),
            ("login_device", self.cfg.login_device.clone()),
            ("imei", self.cfg.imei.clone()),
            ("code", self.cfg.code.clone()),
            ("lan", self.cfg.lan.clone()),
            ("token", String::new()),
            ("timestamp", String::new()),
        ];
        let raw = self.call(&self.cfg.svc_login, &extra).await?;
        // Response: {"ret":200,"result":{"code":0,"info":{...,"userAccessToken","token",
        //   "xiaoqu_info":[{ewmCode,lcqx,...}]},"msg":"Successful landing"}}
        let (code, msg) = extract_code_msg(&raw);
        let info_val = raw.get("result").and_then(|r| r.get("info"))
            .or_else(|| raw.get("info"))
            .or_else(|| raw.get("data"));

        // Tokens: prefer userAccessToken (JWT) then token.
        let token = info_val.and_then(|i| extract_token(i, &self.cfg.p_token))
            .or_else(|| extract_token(&raw, &self.cfg.p_token));
        let user_id = info_val.and_then(|i| find_first_str(i, &["id", "user_id", "userid"]))
            .or_else(|| Some(account.to_string()));

        let info = info_val.map(build_user_info).unwrap_or_default();

        // code 0 = success. code 4 = MAC changed warning but info is still valid.
        let ok = matches!(code, Some(0) | Some(4)) || info_val.is_some();
        Ok(LoginResult {
            ok,
            code,
            msg,
            raw,
            token,
            user_id,
            info,
        })
    }

    pub async fn get_base_info(&self, _account: &str, _token: Option<&str>) -> anyhow::Result<UserInfo> {
        // Info is already obtained from the login response; see main.rs info_cache.
        Ok(UserInfo::default())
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

    /// APP flow for a visitor QR: `Version.GetVisitorIndex(xqId, yxq_time, lan, token, timestamp)`.
    /// `token` is `SortUtil.getToken`: parameters sorted by the first letter of
    /// their name, values concatenated, then timestamp (seconds) + secret, MD5'd.
    /// For our three params (lan=l, xqId=x, yxq_time=y) the sorted value order is
    /// lan, xqId, yxq_time.
    pub async fn get_visitor_index(
        &self,
        xq_id: &str,
        yxq_time: &str,
    ) -> anyhow::Result<Value> {
        let lan = self.cfg.lan.as_str();
        let ts = chrono::Utc::now().timestamp().to_string();
        let sign_input = format!("{}{}{}{}{}", lan, xq_id, yxq_time, ts, self.cfg.sign_secret);
        let mut hasher = md5::Md5::new();
        hasher.update(sign_input.as_bytes());
        let token = format!("{:x}", hasher.finalize());
        let extra = vec![
            ("xqId", xq_id.to_string()),
            ("yxq_time", yxq_time.to_string()),
            ("lan", lan.to_string()),
            ("token", token),
            ("timestamp", ts),
        ];
        self.call(&self.cfg.svc_visitor_index, &extra).await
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
    // userAccessToken is the JWT used by subsequent authenticated calls.
    for k in ["userAccessToken", "user_access_token", key, "token", "userToken",
              "accessToken", "access_token", "session", "sid"] {
        if let Some(s) = find_first_str(v, &[k]) { return Some(s); }
    }
    None
}

/// Build UserInfo from the `info` object of a successful login response.
fn build_user_info(info: &Value) -> UserInfo {
    // ewmCode lives in xiaoqu_info[].ewmCode as {"mj":"..","dy":".."}.
    // Prefer the elevator code (dy) then the door code (mj).
    let mut ewm_code: Option<String> = None;
    if let Some(xq) = info.get("xiaoqu_info").and_then(|x| x.as_array()) {
        for item in xq {
            if let Some(ec) = item.get("ewmCode") {
                let dy = ec.get("dy").and_then(|s| s.as_str()).unwrap_or("");
                let mj = ec.get("mj").and_then(|s| s.as_str()).unwrap_or("");
                let picked = if !dy.is_empty() { dy } else { mj };
                if !picked.is_empty() { ewm_code = Some(picked.to_string()); break; }
            }
        }
    }
    if ewm_code.is_none() {
        ewm_code = find_first_str(info, &["ewmCode", "ewmcode", "qrcode"]);
    }

    // Floor permissions: lcqx (current community floor right), rlcqx, room_number_lcqx.
    let mut floors = Vec::new();
    if let Some(xq) = info.get("xiaoqu_info").and_then(|x| x.as_array()) {
        for item in xq {
            for k in ["lcqx", "rlcqx", "room_number_lcqx", "menpai", "fangjian"] {
                if let Some(v) = item.get(k) {
                    let s = match v { Value::String(x) => x.clone(), Value::Number(n) => n.to_string(), _ => String::new() };
                    if !s.is_empty() { floors.push(format!("{}:{}", k, s)); }
                }
            }
        }
    }
    if floors.is_empty() { floors = extract_floors(info); }
    floors.sort(); floors.dedup();

    let display_name = find_first_str(info, &["true_name", "userName", "realName", "name", "nickName"])
        .unwrap_or_default();
    UserInfo { raw: info.clone(), ewm_code, floors, display_name }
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
