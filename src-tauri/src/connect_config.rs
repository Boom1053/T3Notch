use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::Url;

pub struct ConnectConfig {
    pub clerk_frontend: Url,
    pub jwt_template: String,
    pub oauth_client_id: String,
    pub relay_url: Url,
}

impl ConnectConfig {
    pub fn from_environment() -> Result<Self, String> {
        fn configured(name: &str, baked: Option<&str>, default: &str) -> String {
            std::env::var(name)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| baked.filter(|v| !v.trim().is_empty()).map(str::to_owned))
                .unwrap_or_else(|| default.to_owned())
        }
        let key = configured(
            "T3CODE_CLERK_PUBLISHABLE_KEY",
            option_env!("T3CODE_CLERK_PUBLISHABLE_KEY"),
            "pk_live_Y2xlcmsudDMuY29kZXMk",
        );
        let template = configured(
            "T3CODE_CLERK_JWT_TEMPLATE",
            option_env!("T3CODE_CLERK_JWT_TEMPLATE"),
            "t3-relay",
        );
        let relay = configured(
            "T3CODE_RELAY_URL",
            option_env!("T3CODE_RELAY_URL"),
            "https://relay.t3.codes",
        );
        let mut config = Self::parse(&key, &template, &relay)?;
        config.oauth_client_id = configured(
            "T3CODE_CLERK_CLI_OAUTH_CLIENT_ID",
            option_env!("T3CODE_CLERK_CLI_OAUTH_CLIENT_ID"),
            if config.clerk_frontend.host_str() == Some("clerk.t3.codes") {
                "hzxSgY2cH10sDU2r"
            } else {
                ""
            },
        );
        Ok(config)
    }

    pub fn parse(key: &str, template: &str, relay: &str) -> Result<Self, String> {
        let mut parts = key.splitn(3, '_');
        if parts.next() != Some("pk") || !matches!(parts.next(), Some("test" | "live")) {
            return Err("Invalid Clerk publishable key".into());
        }
        let encoded = parts.next().ok_or("Invalid Clerk publishable key")?;
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded.trim_end_matches('='))
            .map_err(|_| "Invalid Clerk publishable key")?;
        let hostname = String::from_utf8(bytes).map_err(|_| "Invalid Clerk hostname")?;
        let host = hostname
            .strip_suffix('$')
            .ok_or("Invalid Clerk hostname")?
            .to_ascii_lowercase();
        if !valid_host(&host) {
            return Err("Invalid Clerk hostname".into());
        }
        let clerk_frontend =
            Url::parse(&format!("https://{host}/")).map_err(|_| "Invalid Clerk hostname")?;
        if clerk_frontend.host_str() != Some(host.as_str()) {
            return Err("Invalid Clerk hostname".into());
        }
        if template.is_empty()
            || template.len() > 128
            || !template
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("Invalid Clerk JWT template".into());
        }
        let relay_url = Url::parse(relay).map_err(|_| "Invalid relay URL")?;
        if relay_url.scheme() != "https"
            || relay_url.host_str().is_none()
            || !relay_url.username().is_empty()
            || relay_url.password().is_some()
            || relay_url.query().is_some()
            || relay_url.fragment().is_some()
        {
            return Err("Relay requires a trusted HTTPS URL".into());
        }
        Ok(Self {
            clerk_frontend,
            jwt_template: template.into(),
            oauth_client_id: String::new(),
            relay_url,
        })
    }
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(host: &str) -> String {
        format!("pk_test_{}", URL_SAFE_NO_PAD.encode(host))
    }
    #[test]
    fn public_configuration() {
        let c = ConnectConfig::parse(
            &key("clerk.example.test$"),
            "t3-template",
            "https://relay.example.test/base/",
        )
        .unwrap();
        assert_eq!(c.clerk_frontend.as_str(), "https://clerk.example.test/");
        assert_eq!(c.jwt_template, "t3-template");
        assert_eq!(c.relay_url.as_str(), "https://relay.example.test/base/");
    }
    #[test]
    fn rejects_host_and_path_injection() {
        for host in [
            "clerk.example.test/path$",
            "clerk.example.test@evil.test$",
            "clerk..test$",
            "clerk.example.test:8443$",
            "clerk.example.test",
        ] {
            assert!(
                ConnectConfig::parse(&key(host), "t3-template", "https://relay.example.test")
                    .is_err()
            );
        }
        for relay in [
            "http://relay.example.test",
            "https://user@relay.example.test",
            "https://relay.example.test?x=1",
        ] {
            assert!(
                ConnectConfig::parse(&key("clerk.example.test$"), "t3-template", relay).is_err()
            );
        }
        assert!(ConnectConfig::parse(
            &key("clerk.example.test$"),
            "../token",
            "https://relay.example.test"
        )
        .is_err());
    }
}
