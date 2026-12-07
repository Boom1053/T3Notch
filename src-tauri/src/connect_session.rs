//! Explicit, temporary relay session for development and authorized integrations.
//! Never imports or reads credentials belonging to another application.
use super::{
    connect_config::ConnectConfig,
    oauth::Credential,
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
    account: Option<Credential>,
    client: Client,
    relay_token: Option<String>,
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
            account: None,
            client: client.clone(),
            relay_token: None,
        })
    }
    pub async fn begin_oauth(client: &Client, mut account: Credential) -> Result<Self, String> {
        let config = ConnectConfig::from_environment()?;
        account.ensure(client, &config).await?;
        let relay = Relay::new(client, config.relay_url.as_str())?;
        let environments = relay.list(&account.access).await?;
        super::oauth::save(&account)?;
        Ok(Self {
            relay,
            template_token: account.access.clone(),
            environments,
            account: Some(account),
            client: client.clone(),
            relay_token: None,
        })
    }
    async fn ensure(&mut self) -> Result<(), String> {
        if let Some(account) = self.account.as_mut() {
            account
                .ensure(&self.client, &ConnectConfig::from_environment()?)
                .await?;
            self.template_token = account.access.clone();
            Ok(())
        } else {
            validate_template_token(&self.template_token)
        }
    }
    pub async fn refresh(&mut self) -> Result<(), String> {
        self.ensure().await?;
        self.environments = self.relay.list(&self.template_token).await?;
        Ok(())
    }
    pub fn is_expired(&self) -> bool {
        self.account.is_none() && validate_template_token(&self.template_token).is_err()
    }

    pub fn public_status(&self) -> Value {
        let relay_authorized = self.account.is_none()
            || self
                .relay_token
                .as_ref()
                .is_some_and(|t| validate_template_token(t).is_ok());
        json!({"configured":true,"active":true,"account":self.account.is_some(),"relayAuthorized":relay_authorized,"environments":self.environments})
    }
    pub async fn authorize_relay(&mut self, token: String) -> Result<(), String> {
        validate_template_token(&token)?;
        let authorized = self.relay.list(&token).await?;
        if self.account.is_some()
            && authorized.iter().any(|e| {
                !self
                    .environments
                    .iter()
                    .any(|a| a.environment_id == e.environment_id)
            })
        {
            return Err("Relay authorization belongs to a different machine inventory".into());
        }
        self.relay_token = Some(token);
        Ok(())
    }

    pub async fn connect(&mut self, id: &str) -> Result<Remote, String> {
        if !self.environments.iter().any(|e| e.environment_id == id) {
            return Err("Environment is not in the authorized machine list".into());
        }
        self.ensure().await?;
        let token = if let Some(token) = self
            .relay_token
            .as_ref()
            .filter(|t| validate_template_token(t).is_ok())
        {
            token
        } else if self.account.is_some() {
            return Err("T3 Connect account is signed in, but the relay requires an authorized t3-relay session JWT for machine connections. Use Advanced relay authorization or direct pairing.".into());
        } else {
            &self.template_token
        };
        self.relay.connect(token, id, "T3Notch Windows").await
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
