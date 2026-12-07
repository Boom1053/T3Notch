// Relay protocol layer. A future sign-in provider supplies the Clerk template JWT.
use super::{canonical, pair_with_key, proof, Remote, B64};
use base64::Engine;
use p256::{ecdsa::SigningKey, elliptic_curve::rand_core::OsRng};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const SCOPES: &str = "environment:status environment:connect";
const ACCESS_TYPE: &str = "urn:ietf:params:oauth:token-type:access_token";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub environment_id: String,
    pub label: String,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    issued_token_type: String,
    token_type: String,
    expires_in: f64,
    scope: String,
}

fn valid_token(t: &Token) -> bool {
    let mut scopes: Vec<_> = t.scope.split_whitespace().collect();
    scopes.sort_unstable();
    t.token_type == "DPoP"
        && t.issued_token_type == ACCESS_TYPE
        && scopes == ["environment:connect", "environment:status"]
        && t.expires_in.is_finite()
        && t.expires_in > 0.0
        && !t.access_token.is_empty()
}

fn thumbprint(key: &SigningKey) -> String {
    let point = key.verifying_key().to_encoded_point(false);
    let jwk = json!({"crv":"P-256","kty":"EC","x":B64.encode(point.x().unwrap()),"y":B64.encode(point.y().unwrap())});
    B64.encode(Sha256::digest(jwk.to_string().as_bytes()))
}

struct CachedToken {
    token: String,
    subject_hash: [u8; 32],
    expires: Instant,
}
impl CachedToken {
    fn usable(&self, now: Instant, subject_hash: &[u8; 32]) -> bool {
        &self.subject_hash == subject_hash
            && self.expires.saturating_duration_since(now) > Duration::from_secs(30)
    }
}

pub struct Relay {
    client: Client,
    base: Url,
    key: SigningKey,
    cache: Mutex<Option<CachedToken>>,
}

impl Relay {
    pub fn new(client: &Client, raw: &str) -> Result<Self, String> {
        let base = Url::parse(raw).map_err(|_| "Invalid relay URL")?;
        if base.scheme() != "https"
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("Relay requires a trusted HTTPS URL".into());
        }
        Ok(Self {
            client: client.clone(),
            base,
            key: SigningKey::random(&mut OsRng),
            cache: Mutex::new(None),
        })
    }

    fn route(&self, segments: &[&str]) -> Result<Url, String> {
        if segments
            .iter()
            .any(|s| s.is_empty() || *s == "." || *s == "..")
        {
            return Err("Invalid relay route".into());
        }
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| "Invalid relay URL")?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    async fn response(req: reqwest::RequestBuilder) -> Result<Value, String> {
        let res = req.send().await.map_err(|_| "T3 Connect request failed")?;
        if matches!(res.status().as_u16(), 401 | 403) {
            return Err("T3 Connect sign-in expired or unauthorized".into());
        }
        if !res.status().is_success() {
            return Err("T3 Connect rejected the request".into());
        }
        res.json()
            .await
            .map_err(|_| "Invalid T3 Connect response".into())
    }

    pub async fn list(&self, clerk_jwt: &str) -> Result<Vec<Environment>, String> {
        let url = self.route(&["v1", "environments"])?;
        let data = Self::response(
            self.client
                .get(url)
                .bearer_auth(clerk_jwt)
                .header("Accept", "application/json"),
        )
        .await?;
        serde_json::from_value(
            data.get("environments")
                .cloned()
                .ok_or("Missing environments")?,
        )
        .map_err(|_| "Invalid environment list".into())
    }

    async fn exchange(&self, clerk_jwt: &str, force: bool) -> Result<String, String> {
        let subject_hash: [u8; 32] = Sha256::digest(clerk_jwt.as_bytes()).into();
        let mut cache = self.cache.lock().await;
        if !force {
            if let Some(cached) = cache
                .as_ref()
                .filter(|c| c.usable(Instant::now(), &subject_hash))
            {
                return Ok(cached.token.clone());
            }
        }
        *cache = None;
        let started = Instant::now();
        let url = self.route(&["v1", "client", "dpop-token"])?;
        let fields = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("subject_token", clerk_jwt),
            ("subject_token_type", "urn:ietf:params:oauth:token-type:jwt"),
            ("requested_token_type", ACCESS_TYPE),
            ("resource", self.base.as_str().trim_end_matches('/')),
            ("scope", SCOPES),
            ("client_id", "t3-web"),
        ];
        let data = Self::response(
            self.client
                .post(url.clone())
                .header("DPoP", proof(&self.key, "POST", &url, None))
                .form(&fields),
        )
        .await
        .map_err(|e| format!("Relay token exchange: {e}"))?;
        let t: Token = serde_json::from_value(data).map_err(|_| "Invalid relay token")?;
        if !valid_token(&t) {
            return Err("Unexpected relay token permissions or type".into());
        }
        let duration = Duration::try_from_secs_f64(t.expires_in)
            .map_err(|_| "Invalid relay token lifetime")?;
        let expires = started
            .checked_add(duration)
            .ok_or("Invalid relay token lifetime")?;
        *cache = Some(CachedToken {
            token: t.access_token.clone(),
            subject_hash,
            expires,
        });
        Ok(t.access_token)
    }

    async fn authorized(
        &self,
        id: &str,
        action: &str,
        token: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let url = self.route(&["v1", "environments", id, action])?;
        let req = self
            .client
            .post(url.clone())
            .header("Accept", "application/json")
            .header("Authorization", format!("DPoP {token}"))
            .header("DPoP", proof(&self.key, "POST", &url, Some(token)));
        Self::response(match body {
            Some(b) => req.json(&b),
            None => req,
        })
        .await
    }

    async fn with_refresh(
        &self,
        clerk_jwt: &str,
        id: &str,
        action: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let token = self.exchange(clerk_jwt, false).await?;
        match self.authorized(id, action, &token, body.clone()).await {
            Err(e) if e == "T3 Connect sign-in expired or unauthorized" => {
                let renewed = self.exchange(clerk_jwt, true).await?;
                self.authorized(id, action, &renewed, body).await
            }
            result => result,
        }
    }

    pub async fn connect(&self, clerk_jwt: &str, id: &str, device: &str) -> Result<Remote, String> {
        let status = self
            .with_refresh(clerk_jwt, id, "status", None)
            .await
            .map_err(|e| format!("Relay status: {e}"))?;
        if status["environmentId"] != id {
            return Err("Relay environment identity mismatch".into());
        }
        if status["status"] != "online" {
            return Err("T3 Connect environment is offline".into());
        }
        let data = self
            .with_refresh(
                clerk_jwt,
                id,
                "connect",
                Some(json!({"deviceId":device,"clientProofKeyThumbprint":thumbprint(&self.key)})),
            )
            .await
            .map_err(|e| format!("Relay connect: {e}"))?;
        if data["environmentId"] != id {
            return Err("Relay environment identity mismatch".into());
        }
        let raw = data
            .pointer("/endpoint/httpBaseUrl")
            .and_then(Value::as_str)
            .ok_or("Missing relay endpoint")?;
        if Url::parse(raw)
            .map_err(|_| "Invalid relay endpoint")?
            .scheme()
            != "https"
        {
            return Err("Relay endpoint must use HTTPS".into());
        }
        let endpoint = canonical(raw)?;
        let code = data["credential"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing bootstrap credential")?;
        pair_with_key(
            &self.client,
            endpoint,
            code,
            false,
            self.key.clone(),
            Some(id),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_is_bound_to_subject_and_refresh_window() {
        let now = Instant::now();
        let c = CachedToken {
            token: "fake".into(),
            subject_hash: [1; 32],
            expires: now + Duration::from_secs(90),
        };
        assert!(c.usable(now, &[1; 32]));
        assert!(!c.usable(now, &[2; 32]));
        assert!(!c.usable(now + Duration::from_secs(60), &[1; 32]));
        assert!(!c.usable(now + Duration::from_secs(100), &[1; 32]));
    }

    #[test]
    fn refresh_retries_once_after_unauthorized() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for (i, expected) in [
                "/v1/client/dpop-token",
                "/v1/environments/machine/status",
                "/v1/client/dpop-token",
                "/v1/environments/machine/status",
            ]
            .iter()
            .enumerate()
            {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.split_whitespace().nth(1), Some(*expected));
                let mut headers = String::new();
                let mut len = 0;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    headers.push_str(&lower);
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                drop(reader);
                assert!(headers.contains("dpop:"));
                let (status, payload) = match i {
                    0 | 2 => (
                        "200 OK",
                        json!({"access_token":format!("token-{i}"),"issued_token_type":ACCESS_TYPE,"token_type":"DPoP","scope":SCOPES,"expires_in":120}),
                    ),
                    1 => {
                        assert!(headers.contains("authorization: dpop token-0"));
                        ("401 Unauthorized", json!({}))
                    }
                    _ => {
                        assert!(headers.contains("authorization: dpop token-2"));
                        (
                            "200 OK",
                            json!({"environmentId":"machine","status":"online"}),
                        )
                    }
                };
                let data = payload.to_string();
                write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
            }
        });
        tauri::async_runtime::block_on(async {
            let client = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap();
            // Loopback HTTP is deliberately confined to the test harness.
            let r = Relay {
                client: client.clone(),
                base: Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap(),
                key: SigningKey::random(&mut OsRng),
                cache: Mutex::new(None),
            };
            let status = r
                .with_refresh("synthetic-jwt", "machine", "status", None)
                .await
                .unwrap();
            assert_eq!(status["status"], "online");
            assert_eq!(r.exchange("synthetic-jwt", false).await.unwrap(), "token-2");
        });
        server.join().unwrap();
    }

    #[test]
    fn relay_routes_preserve_base_and_encode_identity() {
        let c = Client::new();
        let r = Relay::new(&c, "https://relay.example.test/base/").unwrap();
        assert_eq!(
            r.route(&["v1", "environments", "a/b", "status"])
                .unwrap()
                .as_str(),
            "https://relay.example.test/base/v1/environments/a%2Fb/status"
        );
        assert!(r.route(&[".."]).is_err());
        assert!(Relay::new(&c, "http://relay.example.test").is_err());
        assert!(Relay::new(&c, "https://name@relay.example.test").is_err());
    }
    #[test]
    fn relay_rejects_wrong_scopes_and_expired_tokens() {
        let mut t = Token {
            access_token: "test".into(),
            issued_token_type: ACCESS_TYPE.into(),
            token_type: "DPoP".into(),
            expires_in: 60.,
            scope: SCOPES.into(),
        };
        assert!(valid_token(&t));
        t.scope.push_str(" extra");
        assert!(!valid_token(&t));
        t.scope = SCOPES.into();
        t.expires_in = 0.;
        assert!(!valid_token(&t));
    }
    #[test]
    fn thumbprint_matches_proof_key() {
        let k = SigningKey::random(&mut OsRng);
        let p = proof(
            &k,
            "POST",
            &Url::parse("https://relay.example.test").unwrap(),
            None,
        );
        let h: Value =
            serde_json::from_slice(&B64.decode(p.split('.').next().unwrap()).unwrap()).unwrap();
        assert_eq!(
            thumbprint(&k),
            B64.encode(Sha256::digest(h["jwk"].to_string().as_bytes()))
        );
    }
}
