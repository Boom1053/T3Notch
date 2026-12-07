//! Independent browser-authorized device flow. No other application's credentials are accessed.
use super::{connect_config::ConnectConfig, crypt, data_dir};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const SCOPES: &str = "openid profile email offline_access";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

#[derive(Deserialize)]
struct DeviceResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    interval: Option<u64>,
}
#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    token_type: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Credential {
    pub access: String,
    refresh: String,
    expires_at: i64,
    binding: String,
}
pub struct Pending {
    device_code: String,
    user_code: String,
    uri: String,
    complete: Option<String>,
    expires: Instant,
    next: Instant,
    interval: Duration,
    binding: String,
}
pub enum Progress {
    Waiting,
    Granted(Credential),
}
fn binding(c: &ConnectConfig) -> String {
    format!("{}|{}|{}", c.clerk_frontend, c.oauth_client_id, c.relay_url)
}
fn safe_uri(s: &str) -> Result<String, String> {
    let u = Url::parse(s).map_err(|_| "Invalid authorization URL")?;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err("Authorization requires a secure HTTPS URL".into());
    }
    Ok(u.to_string())
}
fn credential(
    t: TokenResponse,
    c: &ConnectConfig,
    previous: Option<&Credential>,
) -> Result<Credential, String> {
    if !t.token_type.eq_ignore_ascii_case("bearer")
        || t.access_token.is_empty()
        || t.expires_in == 0
        || t.expires_in > 31_536_000
    {
        return Err("Invalid authorization token response".into());
    }
    Ok(Credential {
        access: t.access_token,
        refresh: t
            .refresh_token
            .or_else(|| previous.map(|x| x.refresh.clone()))
            .unwrap_or_default(),
        expires_at: chrono::Utc::now().timestamp() + t.expires_in as i64,
        binding: binding(c),
    })
}
impl Credential {
    pub fn expired(&self) -> bool {
        self.expires_at <= chrono::Utc::now().timestamp()
    }
    pub async fn ensure(&mut self, client: &Client, c: &ConnectConfig) -> Result<(), String> {
        if self.binding != binding(c) {
            return Err("Authorization configuration changed; sign in again".into());
        }
        if self.expires_at > chrono::Utc::now().timestamp() + 60 {
            return Ok(());
        }
        if self.refresh.is_empty() {
            return Err("Authorization expired; sign in again".into());
        }
        let r = client
            .post(c.clerk_frontend.join("oauth/token").unwrap())
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", self.refresh.as_str()),
                ("client_id", c.oauth_client_id.as_str()),
            ])
            .send()
            .await
            .map_err(|_| "Cannot refresh authorization")?;
        if !r.status().is_success() {
            return Err("Authorization refresh rejected; sign in again".into());
        }
        let t = r.json().await.map_err(|_| "Invalid refresh response")?;
        *self = credential(t, c, Some(self))?;
        save(self)
    }
}
impl Pending {
    pub async fn begin(client: &Client, c: &ConnectConfig) -> Result<Self, String> {
        if c.oauth_client_id.is_empty() {
            return Err("OAuth client ID is not configured".into());
        }
        let r = client
            .post(c.clerk_frontend.join("oauth/device_authorization").unwrap())
            .form(&[("client_id", c.oauth_client_id.as_str()), ("scope", SCOPES)])
            .send()
            .await
            .map_err(|_| "Cannot reach authorization provider")?;
        if !r.status().is_success() {
            return Err(format!(
                "Authorization provider returned HTTP {}",
                r.status().as_u16()
            ));
        }
        let t: DeviceResponse = r
            .json()
            .await
            .map_err(|_| "Invalid device authorization response")?;
        if t.device_code.is_empty()
            || t.user_code.is_empty()
            || t.expires_in == 0
            || t.expires_in > 3600
        {
            return Err("Invalid device authorization lifetime".into());
        }
        let interval = Duration::from_secs(t.interval.unwrap_or(5).clamp(1, 60));
        let now = Instant::now();
        Ok(Self {
            device_code: t.device_code,
            user_code: t.user_code,
            uri: safe_uri(&t.verification_uri)?,
            complete: t
                .verification_uri_complete
                .as_deref()
                .map(safe_uri)
                .transpose()?,
            expires: now + Duration::from_secs(t.expires_in),
            next: now + interval,
            interval,
            binding: binding(c),
        })
    }
    pub fn public(&self) -> Value {
        json!({"pending":true,"userCode":self.user_code,"verificationUri":self.uri,"verificationUriComplete":self.complete,"expiresIn":self.expires.saturating_duration_since(Instant::now()).as_secs(),"retryAfter":self.next.saturating_duration_since(Instant::now()).as_secs()+1})
    }
    pub async fn poll(&mut self, client: &Client, c: &ConnectConfig) -> Result<Progress, String> {
        let now = Instant::now();
        if now >= self.expires {
            return Err("Sign-in code expired".into());
        }
        if self.binding != binding(c) {
            return Err("Authorization configuration changed".into());
        }
        if now < self.next {
            return Ok(Progress::Waiting);
        }
        self.next = now + self.interval;
        let r = match client
            .post(c.clerk_frontend.join("oauth/token").unwrap())
            .form(&[
                ("grant_type", GRANT),
                ("device_code", self.device_code.as_str()),
                ("client_id", c.oauth_client_id.as_str()),
            ])
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => {
                self.interval =
                    (self.interval + Duration::from_secs(5)).min(Duration::from_secs(60));
                self.next = Instant::now() + self.interval;
                return Ok(Progress::Waiting);
            }
        };
        if r.status().is_success() {
            let t = r.json().await.map_err(|_| "Invalid token response")?;
            return Ok(Progress::Granted(credential(t, c, None)?));
        }
        let status = r.status();
        if status.is_server_error() || status.as_u16() == 429 {
            self.interval = (self.interval + Duration::from_secs(5)).min(Duration::from_secs(60));
            self.next = Instant::now() + self.interval;
            return Ok(Progress::Waiting);
        }
        let v: Value = r
            .json()
            .await
            .map_err(|_| "Invalid authorization response")?;
        match v["error"].as_str() {
            Some("authorization_pending") => Ok(Progress::Waiting),
            Some("slow_down") => {
                self.interval =
                    (self.interval + Duration::from_secs(5)).min(Duration::from_secs(60));
                self.next = Instant::now() + self.interval;
                Ok(Progress::Waiting)
            }
            Some("expired_token") => Err("Sign-in code expired".into()),
            Some("access_denied") => Err("Sign-in was denied".into()),
            _ => Err("Authorization provider rejected sign-in".into()),
        }
    }
}
pub fn save(c: &Credential) -> Result<(), String> {
    let p = data_dir()?.join("connect-account.dpapi");
    let temp = p.with_extension("tmp");
    let bytes = crypt(
        &serde_json::to_vec(c).map_err(|_| "Cannot encode account")?,
        true,
    )?;
    std::fs::write(&temp, bytes).map_err(|_| "Cannot save account")?;
    std::fs::rename(&temp, &p).map_err(|_| "Cannot replace account".into())
}
pub fn load() -> Result<Option<Credential>, String> {
    let p = data_dir()?.join("connect-account.dpapi");
    match std::fs::read(p) {
        Ok(v) => {
            let c: Credential =
                serde_json::from_slice(&crypt(&v, false)?).map_err(|_| "Invalid account vault")?;
            if c.binding != binding(&ConnectConfig::from_environment()?) {
                return Err("Authorization configuration changed; sign in again".into());
            }
            Ok(Some(c))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("Cannot read account vault".into()),
    }
}
pub fn clear() -> Result<(), String> {
    match std::fs::remove_file(data_dir()?.join("connect-account.dpapi")) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Cannot remove account vault".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_device_authorization_start() {
        if std::env::var_os("T3NOTCH_OAUTH_SMOKE").is_none() {
            return;
        }
        tauri::async_runtime::block_on(async {
            let config = ConnectConfig::from_environment().unwrap();
            let client = Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap();
            let mut flow = Pending::begin(&client, &config)
                .await
                .expect("Device authorization start failed");
            let view = flow.public();
            assert_eq!(view["pending"], true);
            assert!(view["userCode"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(!view.to_string().contains(&flow.device_code));
            assert!(matches!(
                flow.poll(&client, &config).await.unwrap(),
                Progress::Waiting
            ));
        });
    }
    #[test]
    fn secure_urls() {
        assert!(safe_uri("https://example.com/device").is_ok());
        assert!(safe_uri("http://example.com/device").is_err());
        assert!(safe_uri("https://user@example.com/device").is_err());
        assert!(safe_uri("javascript:alert(1)").is_err());
    }
    #[test]
    fn credential_binding_and_expiry() {
        let mut c = ConnectConfig::parse(
            "pk_test_Y2xlcmsuZXhhbXBsZS5jb20k",
            "t3",
            "https://relay.example.com",
        )
        .unwrap();
        c.oauth_client_id = "client".into();
        let t = credential(
            TokenResponse {
                access_token: "synthetic".into(),
                refresh_token: Some("refresh".into()),
                expires_in: 3600,
                token_type: "Bearer".into(),
            },
            &c,
            None,
        )
        .unwrap();
        assert!(!t.expired());
        assert_eq!(t.binding, binding(&c));
        let renewed = credential(
            TokenResponse {
                access_token: "new".into(),
                refresh_token: None,
                expires_in: 3600,
                token_type: "bearer".into(),
            },
            &c,
            Some(&t),
        )
        .unwrap();
        assert_eq!(renewed.refresh, "refresh");
    }
}
