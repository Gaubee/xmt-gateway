use serde::{Deserialize, Serialize};
use std::path::Path;

/// Upstream API configuration. Every field name is configurable so that
/// values discovered from a packet capture can be applied without recompiling.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Base URL of the XiaoMenTong JSON gateway (ThinkPHP style, ret/result/msg)
    pub api_base: String,
    /// Path appended to api_base for service-dispatch calls
    pub api_path: String,
    /// Public QR page base URL (ewm.php)
    pub ewm_url: String,
    /// HTTP User-Agent sent to upstream
    pub user_agent: String,

    // ---- Login parameter names ----
    /// Parameter carrying the service name, e.g. "User.Login"
    pub p_service: String,
    /// Parameter carrying the account (phone number)
    pub p_username: String,
    /// Parameter carrying the password
    pub p_password: String,
    /// Login device type. "1" returns full user info including token/ewmCode.
    pub login_device: String,
    /// Device identifier sent with login and info calls
    pub imei: String,
    /// Verification-code field (empty for normal login; not a real captcha)
    pub code: String,
    /// Language field
    pub lan: String,
    /// Service name used for login
    pub svc_login: String,
    /// Service name used to fetch user base info (contains ewmCode, floors)
    pub svc_base_info: String,
    /// Service name used to fetch the resident QR code
    pub svc_qrcode: String,
    /// Service name used to save a visitor QR code
    pub svc_visitor_save: String,
    /// Service used to obtain a visitor index (returns indexes/circle)
    pub svc_visitor_index: String,
    /// Secret suffix used by the APP's request signature (SortUtil.getToken)
    pub sign_secret: String,

    // ---- Auth token handling ----
    /// Parameter used to pass the session/token back upstream
    pub p_token: String,
    /// If true, use the "manual token" fallback mode (no upstream login)
    pub manual_token_mode: bool,
    /// Pre-seeded token (from packet capture). Leave empty to require login.
    pub seed_token: String,

    // ---- Web server ----
    pub listen: String,
    /// Shared secret required to access the web UI. Set a strong value.
    pub access_password: String,
    /// Session cookie lifetime in hours
    pub session_hours: i64,

    // ---- Visitor QR constraints ----
    pub visitor_max_hours: i64,
    pub visitor_max_uses: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_base: "https://xmtapi.xiaomentong.cc".to_string(),
            api_path: "/xiaomentong/server/Main/tikong/".to_string(),
            ewm_url: "https://xmtapi.xiaomentong.cc/xiaomentong/ewm.php?p=".to_string(),
            user_agent: "okhttp/3.12.0".to_string(),

            p_service: "service".to_string(),
            p_username: "userName".to_string(),
            p_password: "passWd".to_string(),
            login_device: "1".to_string(),
            imei: "864153051234567".to_string(),
            code: String::new(),
            lan: "zh".to_string(),
            svc_login: "User.Login".to_string(),
            svc_base_info: "User.GetBaseInfo".to_string(),
            svc_qrcode: "Ajb.GetAjbQrCode".to_string(),
            svc_visitor_save: "Version.SaveVisitorQr".to_string(),
            svc_visitor_index: "Version.GetVisitorIndex".to_string(),
            sign_secret: "xiaomentong@AAbbCCddEEff1123".to_string(),

            p_token: "userToken".to_string(),
            manual_token_mode: false,
            seed_token: String::new(),

            listen: "0.0.0.0:3000".to_string(),
            access_password: String::new(),
            session_hours: 24,
            visitor_max_hours: 24,
            visitor_max_uses: 6,
        }
    }
}

impl Config {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let p = Path::new(path);
        if !p.exists() {
            return Ok(Self::default());
        }
        let txt = std::fs::read_to_string(p)?;
        let cfg: Config = toml::from_str(&txt)?;
        Ok(cfg)
    }

    pub fn endpoint(&self) -> String {
        format!("{}{}", self.api_base.trim_end_matches('/'), self.api_path)
    }
}
