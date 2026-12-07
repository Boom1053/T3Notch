//! Explicit, temporary relay session for development and authorized integrations.
//! Never imports or reads credentials belonging to another application.
use super::{
    connect_config::ConnectConfig,
    relay::{Environment, Relay},
    Remote, B64,
};
use base64::Engine;
use reqwest::Client;
use serde_json::{json, Value};

pub struct ConnectSession {
    relay: Relay,
    template_token: String,
    environments: Vec<Environment>,
}

fn validate_template_token(token: &str) -> Result<(), String> {
    if token.len() > 16384 || token.bytes().any(|b| b.is_ascii_whitespace()) {
        return Err("Invalid authorized template token".into());
    }
    let parts: Vec<_> = token.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err("An authorized T3 Connect template JWT is required".into());
    }
    let header = B64
        .decode(parts[0])
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let claims = B64
        .decode(parts[1])
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if !header.as_ref().is_some_and(Value::is_object)
        || !claims.as_ref().is_some_and(Value::is_object)
        || B64.decode(parts[2]).is_err()
    {
        return Err("Invalid authorized template token".into());
    }
    let exp = claims
        .and_then(|c| c["exp"].as_i64())
        .ok_or("The authorized template token has no expiration")?;
    if exp <= chrono::Utc::now().timestamp() {
        return Err("The authorized template token has expired".into());
    }
    // Only the relay validates the token's signature, issuer and permissions.
    Ok(())
}

pub fn configured() -> bool {
    ConnectConfig::from_environment().is_ok()
}

impl ConnectSession {
    pub async fn begin(client: &Client, token: String) -> Result<Self, String> {
        validate_template_token(&token)?;
        let config = ConnectConfig::from_environment()?;
        let relay = Relay::new(client, config.relay_url.as_str())?;
        let environments = relay.list(&token).await?;
        Ok(Self {
            relay,
            template_token: token,
            environments,
        })
    }

    pub fn is_expired(&self) -> bool {
        validate_template_token(&self.template_token).is_err()
    }

    pub fn public_status(&self) -> Value {
        json!({"configured":true,"active":true,"environments":self.environments})
    }

    pub async fn connect(&self, id: &str) -> Result<Remote, String> {
        if !self.environments.iter().any(|e| e.environment_id == id) {
            return Err("Environment is not in the authorized machine list".into());
        }
        validate_template_token(&self.template_token)?;
        self.relay
            .connect(&self.template_token, id, "T3Notch Windows")
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn synthetic(exp: i64) -> String {
        format!(
            "{}.{}.{}",
            B64.encode(r#"{"alg":"ES256"}"#),
            B64.encode(json!({"exp":exp}).to_string()),
            B64.encode(b"test-signature")
        )
    }
    #[test]
    fn rejects_malformed_or_expired_tokens() {
        assert!(validate_template_token("not-a-token").is_err());
        assert!(validate_template_token("a.b.c").is_err());
        assert!(validate_template_token(&synthetic(1)).is_err());
        assert!(validate_template_token(&synthetic(chrono::Utc::now().timestamp() + 60)).is_ok());
    }
}
