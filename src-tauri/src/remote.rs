use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use p256::elliptic_curve::rand_core::OsRng;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};
use uuid::Uuid;

#[path = "connect_config.rs"]
pub(crate) mod connect_config;
#[path = "connect_session.rs"]
pub(crate) mod connect_session;
#[path = "oauth.rs"]
pub(crate) mod oauth;
#[path = "relay.rs"]
mod relay;

#[derive(Clone, Serialize, Deserialize)]
pub struct Remote {
    pub id: String,
    pub label: String,
    pub endpoint: String,
    pub enabled: bool,
    pub insecure_http: bool,
    token: String,
    key: String,
    pub expires_at: i64,
}
impl Remote {
    pub fn same_credential(&self, other: &Self) -> bool {
        self.id == other.id
            && self.endpoint == other.endpoint
            && self.token == other.token
            && self.key == other.key
    }
    /// Renew only this application's own DPoP-bound environment session.
    /// The server rejects expired/revoked sessions; no bootstrap credentials are retained.
    pub async fn renew(&self, client: &Client) -> Result<Self, String> {
        let endpoint = canonical(&self.endpoint)?;
        if endpoint.as_str() != self.endpoint {
            return Err("Remote endpoint changed".into());
        }
        if self.expires_at <= chrono::Utc::now().timestamp() {
            return Err("Remote session expired; pair again".into());
        }
        if descriptor(client, &endpoint).await?["environmentId"] != self.id {
            return Err("Remote environment identity changed".into());
        }
        let url = endpoint
            .join("oauth/token")
            .map_err(|_| "Invalid renewal endpoint")?;
        let bytes = B64.decode(&self.key).map_err(|_| "Invalid stored key")?;
        let key = SigningKey::from_slice(&bytes).map_err(|_| "Invalid stored key")?;
        let fields = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("subject_token", self.token.as_str()),
            (
                "subject_token_type",
                "urn:ietf:params:oauth:token-type:access_token",
            ),
            (
                "requested_token_type",
                "urn:ietf:params:oauth:token-type:access_token",
            ),
        ];
        let response = client
            .post(url.clone())
            .header("DPoP", proof(&key, "POST", &url, None))
            .form(&fields)
            .send()
            .await
            .map_err(|_| "Remote session renewal unavailable")?;
        if !response.status().is_success() {
            return Err(format!(
                "Remote session renewal returned HTTP {}",
                response.status().as_u16()
            ));
        }
        let res: Value = response
            .json()
            .await
            .map_err(|_| "Invalid session renewal response")?;
        let mut scopes: Vec<_> = res["scope"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        scopes.sort_unstable();
        if res["token_type"] != "DPoP"
            || res["issued_token_type"] != "urn:ietf:params:oauth:token-type:access_token"
            || scopes != ["orchestration:operate", "orchestration:read"]
        {
            return Err("Unexpected renewed session permissions or type".into());
        }
        let mut renewed = self.clone();
        renewed.token = res["access_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing renewed session token")?
            .to_owned();
        let expiry = res["expires_in"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Invalid renewed session expiration")?;
        renewed.expires_at = chrono::Utc::now().timestamp().saturating_add(expiry);
        let verify = endpoint.join("api/auth/session").unwrap();
        renewed
            .authorize("GET", &verify, client.get(verify.clone()))?
            .send()
            .await
            .map_err(|_| "Renewed session verification failed")?
            .error_for_status()
            .map_err(|_| "Renewed session rejected")?;
        Ok(renewed)
    }
    pub fn public(&self) -> Value {
        json!({"id":self.id,"label":self.label,"endpoint":self.endpoint,"enabled":self.enabled,"expiresAt":self.expires_at,"insecureHttp":self.insecure_http})
    }
    pub fn websocket_proof(&self, url: &Url, ticket: &str) -> Result<String, String> {
        if self.expires_at <= chrono::Utc::now().timestamp() {
            return Err("Remote session expired; pair again".into());
        }
        let bytes = B64.decode(&self.key).map_err(|_| "Invalid stored key")?;
        let key = SigningKey::from_slice(&bytes).map_err(|_| "Invalid stored key")?;
        Ok(proof(&key, "GET", url, Some(ticket)))
    }
    pub fn authorize(
        &self,
        method: &str,
        url: &Url,
        req: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, String> {
        if self.expires_at <= chrono::Utc::now().timestamp() {
            return Err("Remote session expired; pair again".into());
        }
        let bytes = B64.decode(&self.key).map_err(|_| "Invalid stored key")?;
        let key = SigningKey::from_slice(&bytes).map_err(|_| "Invalid stored key")?;
        Ok(req
            .header("Authorization", format!("DPoP {}", self.token))
            .header("DPoP", proof(&key, method, url, Some(&self.token))))
    }
}
fn proof(key: &SigningKey, method: &str, url: &Url, token: Option<&str>) -> String {
    let point = key.verifying_key().to_encoded_point(false);
    let header = json!({"typ":"dpop+jwt","alg":"ES256","jwk":{"kty":"EC","crv":"P-256","x":B64.encode(point.x().unwrap()),"y":B64.encode(point.y().unwrap())}});
    let mut u = url.clone();
    u.set_query(None);
    u.set_fragment(None);
    let mut payload = json!({"htm":method,"htu":u.as_str(),"jti":Uuid::new_v4().to_string(),"iat":chrono::Utc::now().timestamp()});
    if let Some(t) = token {
        payload["ath"] = json!(B64.encode(Sha256::digest(t.as_bytes())));
    }
    let input = format!(
        "{}.{}",
        B64.encode(header.to_string()),
        B64.encode(payload.to_string())
    );
    let sig: Signature = key.sign(input.as_bytes());
    format!("{}.{}", input, B64.encode(sig.to_bytes()))
}
fn canonical(raw: &str) -> Result<Url, String> {
    let raw = raw.trim();
    let mut u = Url::parse(&if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    })
    .map_err(|_| "Invalid backend URL")?;
    match u.scheme() {
        "ws" => {
            u.set_scheme("http").map_err(|_| "Invalid scheme")?;
        }
        "wss" => {
            u.set_scheme("https").map_err(|_| "Invalid scheme")?;
        }
        "http" | "https" => {}
        _ => return Err("Invalid scheme".into()),
    }
    if u.host_str().is_none() || !u.username().is_empty() || u.password().is_some() {
        return Err("Invalid backend URL".into());
    }
    u.set_path("/");
    u.set_query(None);
    u.set_fragment(None);
    Ok(u)
}
fn target(link: &str, code: Option<&str>) -> Result<(Url, String), String> {
    if let Some(c) = code.filter(|s| !s.trim().is_empty()) {
        return Ok((canonical(link)?, c.trim().to_owned()));
    }
    let u = Url::parse(link.trim()).map_err(|_| "Invalid pairing link")?;
    let token = u
        .fragment()
        .and_then(|s| urlencoded(s, "token"))
        .or_else(|| {
            u.query_pairs()
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.into_owned())
        })
        .filter(|v| !v.trim().is_empty())
        .ok_or("Missing pairing code")?;
    let backend = if u.host_str() == Some("app.t3.codes") {
        u.query_pairs()
            .find(|(k, _)| k == "host")
            .map(|(_, v)| v.into_owned())
            .ok_or("Missing backend")?
    } else {
        u.to_string()
    };
    Ok((canonical(&backend)?, token))
}
fn urlencoded(s: &str, key: &str) -> Option<String> {
    url::form_urlencoded::parse(s.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
async fn descriptor(client: &Client, u: &Url) -> Result<Value, String> {
    client
        .get(
            u.join(".well-known/t3/environment")
                .map_err(|_| "Invalid environment URL")?,
        )
        .send()
        .await
        .map_err(|_| "Remote environment unavailable")?
        .error_for_status()
        .map_err(|_| "Remote environment unavailable")?
        .json()
        .await
        .map_err(|_| "Invalid environment descriptor".into())
}
pub async fn pair(
    client: &Client,
    link: &str,
    code: Option<&str>,
    insecure: bool,
) -> Result<Remote, String> {
    let (u, credential) = target(link, code)?;
    pair_with_key(
        client,
        u,
        &credential,
        insecure,
        SigningKey::random(&mut OsRng),
        None,
    )
    .await
}

async fn pair_with_key(
    client: &Client,
    u: Url,
    credential: &str,
    insecure: bool,
    key: SigningKey,
    expected_id: Option<&str>,
) -> Result<Remote, String> {
    let loopback = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if u.scheme() == "http" && !loopback && !insecure {
        return Err("Confirm unencrypted HTTP before pairing".into());
    }
    let d = descriptor(client, &u).await?;
    let id = d["environmentId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing environment identity")?
        .to_owned();
    if expected_id.is_some_and(|expected| expected != id) {
        return Err("Relay environment identity does not match pairing target".into());
    }
    let token_url = u.join("oauth/token").unwrap();
    let fields = [
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        ("subject_token", credential),
        (
            "subject_token_type",
            "urn:t3:params:oauth:token-type:environment-bootstrap",
        ),
        (
            "requested_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
        ("scope", "orchestration:read orchestration:operate"),
        ("client_label", "T3Notch"),
        ("client_device_type", "desktop"),
        ("client_os", "Windows"),
    ];
    let res: Value = client
        .post(token_url.clone())
        .header("DPoP", proof(&key, "POST", &token_url, None))
        .form(&fields)
        .send()
        .await
        .map_err(|_| "Pairing request failed")?
        .error_for_status()
        .map_err(|_| "Pairing code rejected or expired")?
        .json()
        .await
        .map_err(|_| "Invalid pairing response")?;
    if res["token_type"] != "DPoP" {
        return Err("Server did not return a DPoP session".into());
    }
    let mut scopes: Vec<_> = res["scope"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    scopes.sort_unstable();
    if scopes != ["orchestration:operate", "orchestration:read"] {
        return Err("Unexpected session permissions".into());
    }
    let token = res["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing session token")?
        .to_owned();
    let expiry = res["expires_in"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or("Invalid session expiration")?;
    let r = Remote {
        id,
        label: d["label"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Remote")
            .to_owned(),
        endpoint: u.to_string(),
        enabled: true,
        insecure_http: insecure,
        token,
        key: B64.encode(key.to_bytes()),
        expires_at: chrono::Utc::now().timestamp().saturating_add(expiry),
    };
    let verify = u.join("api/auth/session").unwrap();
    r.authorize("GET", &verify, client.get(verify.clone()))?
        .send()
        .await
        .map_err(|_| "Session verification failed")?
        .error_for_status()
        .map_err(|_| "Session verification rejected")?;
    if descriptor(client, &u).await?["environmentId"] != r.id {
        return Err("Environment identity changed during pairing".into());
    }
    Ok(r)
}
pub fn data_dir() -> Result<PathBuf, String> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
        .join("T3Notch");
    std::fs::create_dir_all(&p).map_err(|_| "Cannot create settings folder")?;
    Ok(p)
}
#[repr(C)]
struct Blob {
    len: u32,
    ptr: *mut u8,
}
#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        desc: *const u16,
        entropy: *const Blob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        desc: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(ptr: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}
fn crypt(data: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    let input = Blob {
        len: data
            .len()
            .try_into()
            .map_err(|_| "Credential vault too large")?,
        ptr: data.as_ptr() as *mut u8,
    };
    let mut out = Blob {
        len: 0,
        ptr: std::ptr::null_mut(),
    };
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut out,
            )
        }
    };
    if ok == 0 || out.ptr.is_null() {
        return Err("Windows credential vault could not be accessed".into());
    }
    let result = unsafe {
        let v = std::slice::from_raw_parts(out.ptr, out.len as usize).to_vec();
        LocalFree(out.ptr.cast());
        v
    };
    Ok(result)
}
#[derive(Serialize, Deserialize)]
struct LocalCredential {
    environment_id: String,
    token: String,
}
pub fn load_local_token(environment_id: &str) -> Result<Option<String>, String> {
    let p = data_dir()?.join("local-session.dpapi");
    match std::fs::read(p) {
        Ok(v) => {
            let c: LocalCredential = serde_json::from_slice(&crypt(&v, false)?)
                .map_err(|_| "Invalid local credential vault")?;
            Ok((c.environment_id == environment_id && !c.token.is_empty()).then_some(c.token))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("Cannot read local credential vault".into()),
    }
}
pub fn save_local_token(environment_id: &str, token: &str) -> Result<(), String> {
    let p = data_dir()?.join("local-session.dpapi");
    let t = p.with_extension("tmp");
    let data = crypt(
        &serde_json::to_vec(&LocalCredential {
            environment_id: environment_id.into(),
            token: token.into(),
        })
        .map_err(|_| "Cannot encode local credential")?,
        true,
    )?;
    std::fs::write(&t, data).map_err(|_| "Cannot write local credential")?;
    std::fs::rename(&t, &p).map_err(|_| "Cannot replace local credential".into())
}
pub fn load() -> Result<BTreeMap<String, Remote>, String> {
    let p = data_dir()?.join("machines.dpapi");
    match std::fs::read(p) {
        Ok(v) => serde_json::from_slice(&crypt(&v, false)?)
            .map_err(|_| "Invalid credential vault".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(_) => Err("Cannot read credential vault".into()),
    }
}
pub fn save(m: &BTreeMap<String, Remote>) -> Result<(), String> {
    let p = data_dir()?.join("machines.dpapi");
    let t = p.with_extension("tmp");
    let data = crypt(
        &serde_json::to_vec(m).map_err(|_| "Cannot encode credential vault")?,
        true,
    )?;
    std::fs::write(&t, data).map_err(|_| "Cannot write credential vault")?;
    std::fs::rename(&t, &p).map_err(|_| "Cannot replace credential vault".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_token_removed() {
        let (u, t) = target(
            "https://app.t3.codes/?host=https%3A%2F%2Fexample.com%3A8443#token=abc",
            None,
        )
        .unwrap();
        assert_eq!(u.as_str(), "https://example.com:8443/");
        assert_eq!(t, "abc");
    }
    #[test]
    fn vault_roundtrip() {
        let input = b"test credential";
        let c = crypt(input, true).unwrap();
        assert_ne!(c, input);
        assert_eq!(crypt(&c, false).unwrap(), input);
    }
    #[test]
    fn dpop_has_hash_and_signature() {
        let k = SigningKey::random(&mut OsRng);
        let p = proof(
            &k,
            "GET",
            &Url::parse("https://example.com/api?secret=1").unwrap(),
            Some("token"),
        );
        let parts: Vec<_> = p.split('.').collect();
        assert_eq!(parts.len(), 3);
        let b: Value = serde_json::from_slice(&B64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(b["htu"], "https://example.com/api");
        assert!(b["ath"].is_string());
        assert_eq!(B64.decode(parts[2]).unwrap().len(), 64);
    }
}

#[cfg(test)]
mod pairing_integration {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    #[test]
    fn mismatched_environment_rejected_before_token_exchange() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.contains("/.well-known/t3/environment"));
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            drop(reader);
            let body = r#"{"environmentId":"different-machine"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let result = tauri::async_runtime::block_on(async {
            let c = Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(3))
                .build()
                .unwrap();
            pair_with_key(
                &c,
                Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap(),
                "fake-bootstrap",
                false,
                SigningKey::random(&mut OsRng),
                Some("expected-machine"),
            )
            .await
        });
        assert!(matches!(result, Err(ref e) if e.contains("identity")));
        server.join().unwrap();
    }

    #[test]
    fn direct_pairing_and_session_verification() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let path = first.split_whitespace().nth(1).unwrap().to_owned();
                paths.push(path.clone());
                let mut headers = String::new();
                let mut length = 0;
                loop {
                    let mut l = String::new();
                    reader.read_line(&mut l).unwrap();
                    if l == "\r\n" || l.is_empty() {
                        break;
                    }
                    let lower = l.to_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        length = v.trim().parse::<usize>().unwrap();
                    }
                    headers.push_str(&lower);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let response=match path.as_str(){
                    "/.well-known/t3/environment"=>json!({"environmentId":"test-machine","label":"Test environment"}),
                    "/oauth/token"=>{assert!(headers.contains("dpop:"));let form=String::from_utf8(body).unwrap();assert!(form.contains("subject_token=one-time"));assert!(form.contains("orchestration%3Aread"));json!({"token_type":"DPoP","access_token":"fake-token","expires_in":3600,"scope":"orchestration:operate orchestration:read"})},
                    "/api/auth/session"=>{assert!(headers.contains("authorization: dpop fake-token"));assert!(headers.contains("dpop:"));json!({"ok":true})},
                    _=>panic!("unexpected request")
                }.to_string();
                drop(reader);
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
            }
            paths
        });
        let r = tauri::async_runtime::block_on(async {
            let c = Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(3))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap();
            pair(
                &c,
                &format!("http://127.0.0.1:{port}"),
                Some("one-time"),
                false,
            )
            .await
        })
        .unwrap();
        assert_eq!(r.id, "test-machine");
        assert!(!r.public().to_string().contains("fake-token"));
        assert_eq!(
            server.join().unwrap(),
            [
                "/.well-known/t3/environment",
                "/oauth/token",
                "/api/auth/session",
                "/.well-known/t3/environment"
            ]
        );
    }
}
