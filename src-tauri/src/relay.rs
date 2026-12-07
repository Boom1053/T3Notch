// Relay protocol layer. A future sign-in provider supplies the Clerk template JWT.
use super::{canonical, pair_with_key, proof, Remote, B64};
use base64::Engine;
use p256::{ecdsa::SigningKey, elliptic_curve::rand_core::OsRng};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const SCOPES: &str = "environment:status environment:connect";
const ACCESS_TYPE: &str = "urn:ietf:params:oauth:token-type:access_token";

#[derive(Deserialize)]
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

pub struct Relay<'a> {
    client: &'a Client,
    base: Url,
    key: SigningKey,
}

impl<'a> Relay<'a> {
    pub fn new(client: &'a Client, raw: &str) -> Result<Self, String> {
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
            client,
            base,
            key: SigningKey::random(&mut OsRng),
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

    async fn exchange(&self, clerk_jwt: &str) -> Result<String, String> {
        let url = self.route(&["v1", "client", "dpop-token"])?;
        let fields = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("subject_token", clerk_jwt),
            ("subject_token_type", "urn:ietf:params:oauth:token-type:jwt"),
            ("requested_token_type", ACCESS_TYPE),
            ("resource", self.base.as_str()),
            ("scope", SCOPES),
            ("client_id", "t3-web"),
        ];
        let data = Self::response(
            self.client
                .post(url.clone())
                .header("DPoP", proof(&self.key, "POST", &url, None))
                .form(&fields),
        )
        .await?;
        let t: Token = serde_json::from_value(data).map_err(|_| "Invalid relay token")?;
        if !valid_token(&t) {
            return Err("Unexpected relay token permissions or type".into());
        }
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

    pub async fn connect(&self, clerk_jwt: &str, id: &str, device: &str) -> Result<Remote, String> {
        let token = self.exchange(clerk_jwt).await?;
        let status = self.authorized(id, "status", &token, None).await?;
        if status["environmentId"] != id {
            return Err("Relay environment identity mismatch".into());
        }
        if status["status"] != "online" {
            return Err("T3 Connect environment is offline".into());
        }
        let data = self
            .authorized(
                id,
                "connect",
                &token,
                Some(json!({"deviceId":device,"clientProofKeyThumbprint":thumbprint(&self.key)})),
            )
            .await?;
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
            self.client,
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
