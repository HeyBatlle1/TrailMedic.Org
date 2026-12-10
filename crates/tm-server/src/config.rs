//! Configuration, read from environment variables only.
//!
//! Nothing here is ever printed in full: `Debug` redacts the database URL and
//! the master key so a stray `{:?}` in a log line cannot leak them.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use base64::Engine as _;
use url::Url;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is invalid: {1}")]
    Invalid(&'static str, &'static str),
}

/// Everything the server needs to run.
pub struct Config {
    pub database_url: String,
    /// 32 raw bytes, decoded from `TM_MASTER_KEY` (base64). Only used to derive
    /// sub-keys at startup; see `crypto::Keys`.
    pub master_key: Zeroizing<[u8; 32]>,
    pub packs_dir: PathBuf,
    /// WebAuthn relying-party id, e.g. `trailmedic.org`.
    pub rp_id: String,
    /// WebAuthn origin the passkey prompt runs on, e.g. `https://trailmedic.org`.
    pub rp_origin: Url,
    pub bind: SocketAddr,
    /// Browser origins allowed to call the API (CORS). Defaults to `rp_origin`.
    pub cors_origins: Vec<String>,
    /// How many reverse proxies sit in front of the server and append to
    /// `X-Forwarded-For`. 0 = use the TCP peer address (default).
    pub trusted_proxy_hops: usize,
    /// Hex Ed25519 public key of the pack signer (`TM_PACK_PUBKEY`). Optional: without
    /// it the server still serves packs but cannot replay sessions.
    pub pack_public_key: Option<tm_packs::VerifyingKey>,
    /// Anthropic API key (`ANTHROPIC_API_KEY`) for `POST /v1/explain`. Optional:
    /// without it that one route answers 503 `explain_unavailable`.
    pub anthropic_api_key: Option<Zeroizing<String>>,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("master_key", &"<redacted>")
            .field("packs_dir", &self.packs_dir)
            .field("rp_id", &self.rp_id)
            .field("rp_origin", &self.rp_origin.as_str())
            .field("bind", &self.bind)
            .field("cors_origins", &self.cors_origins)
            .field("trusted_proxy_hops", &self.trusted_proxy_hops)
            .field(
                "anthropic_api_key",
                &if self.anthropic_api_key.is_some() {
                    "<set>"
                } else {
                    "<unset>"
                },
            )
            .finish()
    }
}

impl Config {
    /// Read from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Read from any key/value source (tests pass a map).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let req = |k: &'static str| {
            get(k)
                .filter(|v| !v.trim().is_empty())
                .ok_or(ConfigError::Missing(k))
        };

        let database_url = req("TM_DATABASE_URL")?;
        let master_key = parse_master_key(&req("TM_MASTER_KEY")?)?;
        let packs_dir = PathBuf::from(req("TM_PACKS_DIR")?);
        let rp_id = req("TM_RP_ID")?;
        let rp_origin = Url::parse(&req("TM_RP_ORIGIN")?)
            .map_err(|_| ConfigError::Invalid("TM_RP_ORIGIN", "not a URL"))?;
        if rp_origin.scheme() != "https" && rp_origin.host_str() != Some("localhost") {
            return Err(ConfigError::Invalid(
                "TM_RP_ORIGIN",
                "must be https (or http://localhost)",
            ));
        }

        // TM_BIND wins; otherwise Railway-style PORT; otherwise 0.0.0.0:8080.
        let bind = match get("TM_BIND").filter(|v| !v.is_empty()) {
            Some(b) => b
                .parse()
                .map_err(|_| ConfigError::Invalid("TM_BIND", "expected host:port"))?,
            None => {
                let port: u16 = match get("PORT").filter(|v| !v.is_empty()) {
                    Some(p) => p
                        .parse()
                        .map_err(|_| ConfigError::Invalid("PORT", "expected a port number"))?,
                    None => 8080,
                };
                SocketAddr::from(([0, 0, 0, 0], port))
            }
        };

        let cors_origins = match get("TM_CORS_ORIGINS").filter(|v| !v.trim().is_empty()) {
            Some(list) => list
                .split(',')
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            None => vec![rp_origin.origin().ascii_serialization()],
        };
        for o in &cors_origins {
            if o == "*" {
                return Err(ConfigError::Invalid(
                    "TM_CORS_ORIGINS",
                    "wildcard origins are not allowed",
                ));
            }
            if http::HeaderValue::from_str(o).is_err() || Url::parse(o).is_err() {
                return Err(ConfigError::Invalid(
                    "TM_CORS_ORIGINS",
                    "each entry must be an origin URL",
                ));
            }
        }

        let trusted_proxy_hops = match get("TM_TRUSTED_PROXY_HOPS").filter(|v| !v.is_empty()) {
            Some(v) => v.parse().map_err(|_| {
                ConfigError::Invalid("TM_TRUSTED_PROXY_HOPS", "expected a small integer")
            })?,
            None => 0,
        };

        let pack_public_key = match get("TM_PACK_PUBKEY").filter(|v| !v.trim().is_empty()) {
            Some(hex) => Some(tm_packs::public_key_from_hex(hex.trim()).map_err(|_| {
                ConfigError::Invalid("TM_PACK_PUBKEY", "expected a 64-hex Ed25519 public key")
            })?),
            None => None,
        };

        let anthropic_api_key = get("ANTHROPIC_API_KEY")
            .map(|k| Zeroizing::new(k.trim().to_string()))
            .filter(|k| !k.is_empty());

        Ok(Config {
            database_url,
            master_key,
            packs_dir,
            rp_id,
            rp_origin,
            bind,
            cors_origins,
            trusted_proxy_hops,
            pack_public_key,
            anthropic_api_key,
        })
    }
}

fn parse_master_key(b64: &str) -> Result<Zeroizing<[u8; 32]>, ConfigError> {
    let raw = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| ConfigError::Invalid("TM_MASTER_KEY", "not base64"))?,
    );
    if raw.len() != 32 {
        return Err(ConfigError::Invalid(
            "TM_MASTER_KEY",
            "must decode to exactly 32 bytes",
        ));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&raw);
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn base() -> HashMap<&'static str, String> {
        let mut m = HashMap::new();
        m.insert("TM_DATABASE_URL", "postgres://u:p@localhost/db".to_string());
        m.insert(
            "TM_MASTER_KEY",
            base64::engine::general_purpose::STANDARD.encode([7u8; 32]),
        );
        m.insert("TM_PACKS_DIR", "/tmp/packs".to_string());
        m.insert("TM_RP_ID", "trailmedic.org".to_string());
        m.insert("TM_RP_ORIGIN", "https://trailmedic.org".to_string());
        m
    }

    fn load(m: &HashMap<&'static str, String>) -> Result<Config, ConfigError> {
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn parses_minimal_config_with_defaults() {
        let c = load(&base()).unwrap();
        assert_eq!(c.bind, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(c.cors_origins, vec!["https://trailmedic.org".to_string()]);
        assert_eq!(c.trusted_proxy_hops, 0);
    }

    #[test]
    fn port_env_is_used_when_bind_missing() {
        let mut m = base();
        m.insert("PORT", "4321".into());
        assert_eq!(load(&m).unwrap().bind.port(), 4321);
    }

    #[test]
    fn debug_never_shows_secrets() {
        let mut m = base();
        m.insert("ANTHROPIC_API_KEY", "test-not-a-real-key-123".into());
        let c = load(&m).unwrap();
        assert!(c.anthropic_api_key.is_some());
        let s = format!("{c:?}");
        assert!(!s.contains("test-not-a-real-key-123"));
        assert!(s.contains("anthropic_api_key: \"<set>\""));
        assert!(!s.contains("u:p@"));
        assert!(!s.contains(&base64::engine::general_purpose::STANDARD.encode([7u8; 32])));
        assert!(s.contains("<redacted>"));
    }

    #[test]
    fn rejects_short_master_key_and_wildcard_cors() {
        let mut m = base();
        m.insert(
            "TM_MASTER_KEY",
            base64::engine::general_purpose::STANDARD.encode([1u8; 16]),
        );
        assert!(matches!(
            load(&m),
            Err(ConfigError::Invalid("TM_MASTER_KEY", _))
        ));
        let mut m = base();
        m.insert("TM_CORS_ORIGINS", "*".into());
        assert!(matches!(
            load(&m),
            Err(ConfigError::Invalid("TM_CORS_ORIGINS", _))
        ));
    }

    #[test]
    fn rejects_plain_http_origin() {
        let mut m = base();
        m.insert("TM_RP_ORIGIN", "http://trailmedic.org".into());
        assert!(load(&m).is_err());
    }
}
