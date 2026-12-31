//! Ed25519 `EndpointId` proof-of-possession auth client with `.vanevault`-encrypted session
//! persistence under `~/.config/project-vane/session.vanevault`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::{Signer, SigningKey};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use vane_protocol::{current_unix_secs, decode_hex_32, encode_hex};
use vane_vault::{open_vault, seal_vault};

use crate::client_config_dir;

/// Errors returned by [`VaneAuthClient`].
#[derive(Debug, Error)]
pub enum AuthClientError {
    /// Network or TLS transport error.
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    /// Server rejected credentials or returned an error payload.
    #[error("server rejected request ({status}): {message}")]
    Remote {
        /// HTTP status code.
        status: u16,
        /// Server-provided error message.
        message: String,
    },
    /// Local filesystem or RNG failure.
    #[error("local storage error: {0}")]
    Io(String),
    /// Session encryption/decryption failure.
    #[error("vault error: {0}")]
    Vault(String),
    /// Malformed server JSON response.
    #[error("invalid response payload: {0}")]
    Parse(String),
}

/// Persistent client Ed25519 identity key generating the user's `iroh` `EndpointId`.
#[derive(Clone)]
pub struct LocalIdentityKey {
    signing_key: SigningKey,
    endpoint_id_hex: String,
}

impl std::fmt::Debug for LocalIdentityKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalIdentityKey")
            .field("endpoint_id_hex", &self.endpoint_id_hex)
            .finish_non_exhaustive()
    }
}

impl LocalIdentityKey {
    /// Loads the persistent Ed25519 key from `~/.config/project-vane/client_identity.key` or
    /// creates a fresh CSPRNG identity with `0600` permissions on Unix.
    ///
    /// # Errors
    /// Returns [`AuthClientError::Io`] on filesystem or RNG errors.
    pub fn load_or_create(path_override: Option<&Path>) -> Result<Self, AuthClientError> {
        let path = path_override.map_or_else(default_identity_key_path, Path::to_path_buf);
        let seed = if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| AuthClientError::Io(e.to_string()))?;
            decode_hex_32(text.trim()).map_err(|e| AuthClientError::Io(e.to_string()))?
        } else {
            let mut bytes = [0_u8; 32];
            getrandom::fill(&mut bytes).map_err(|e| AuthClientError::Io(e.to_string()))?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| AuthClientError::Io(e.to_string()))?;
            }
            fs::write(&path, format!("{}\n", encode_hex(&bytes)))
                .map_err(|e| AuthClientError::Io(e.to_string()))?;
            set_owner_only_permissions(&path);
            bytes
        };
        Ok(Self::from_seed(seed))
    }

    /// Constructs a deterministic identity key (for automated tests).
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(&seed);
        let endpoint_id_hex = encode_hex(&signing_key.verifying_key().to_bytes());
        Self {
            signing_key,
            endpoint_id_hex,
        }
    }

    /// Returns the lowercase 64-hex-char Ed25519 public key (`EndpointId`).
    #[must_use]
    pub fn endpoint_id(&self) -> &str {
        &self.endpoint_id_hex
    }

    /// Signs `"vane-login:<endpoint_id>:<timestamp_unix>"` for proof-of-possession auth.
    #[must_use]
    pub fn sign_login_pop(&self, timestamp_unix: u64) -> String {
        let msg = format!("vane-login:{}:{timestamp_unix}", self.endpoint_id_hex);
        encode_hex(&self.signing_key.sign(msg.as_bytes()).to_bytes())
    }
}

/// Authenticated session persisted encrypted in `session.vanevault`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSession {
    /// Server-assigned user identifier (`usr_...`).
    pub user_id: String,
    /// Account handle.
    #[serde(default)]
    pub username: String,
    /// Assigned role strings (`["player"]`).
    #[serde(default)]
    pub roles: Vec<String>,
    /// Bound `EndpointId`.
    pub endpoint_id: String,
    /// Short-lived 15-minute Ed25519 Biscuit bearer token.
    pub biscuit_token: String,
    /// Unix timestamp when `biscuit_token` expires.
    pub expires_at_unix: u64,
    /// 30-day opaque refresh token (`vnr_...`).
    pub refresh_token: String,
    /// Active signing key rotation ID.
    pub kid: u32,
    /// API origin that issued this session.
    pub origin: String,
}

impl AuthSession {
    /// Returns `true` when the Biscuit token should be refreshed (`<= 60 s` remaining).
    #[must_use]
    pub fn needs_refresh(&self, now_unix: u64) -> bool {
        now_unix.saturating_add(60) >= self.expires_at_unix
    }
}

/// Account profile returned by `GET /v1/account/me`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountProfile {
    /// User identifier.
    pub user_id: String,
    /// Account handle.
    pub username: String,
    /// Assigned authorization roles.
    pub roles: Vec<String>,
    /// Bound `EndpointId`.
    pub endpoint_id: String,
    /// Account creation timestamp.
    pub created_at_unix: u64,
    /// Active token expiry timestamp.
    pub expires_at_unix: u64,
}

#[derive(Debug, Deserialize)]
struct TokenApiResponse {
    user_id: String,
    #[serde(default)]
    username: String,
    biscuit_token: String,
    expires_in_secs: u64,
    refresh_token: String,
    kid: u32,
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    error: String,
}

/// Async client talking to `/v1/auth/*` and `/v1/account/me`.
#[derive(Debug, Clone)]
pub struct VaneAuthClient {
    origin: String,
    http: Client,
    session_path: PathBuf,
    identity: LocalIdentityKey,
}

impl VaneAuthClient {
    /// Creates an auth client targeting `origin` with persistent key & vault storage.
    ///
    /// # Errors
    /// Returns [`AuthClientError`] if identity key loading or HTTP client initialization fails.
    pub fn new(origin: impl Into<String>) -> Result<Self, AuthClientError> {
        let identity = LocalIdentityKey::load_or_create(None)?;
        Self::with_storage(origin, default_session_vault_path(), identity)
    }

    /// Creates an auth client with explicit storage paths (useful for isolated tests).
    ///
    /// # Errors
    /// Returns [`AuthClientError::Http`] if the TLS HTTP client cannot be built.
    pub fn with_storage(
        origin: impl Into<String>,
        session_path: PathBuf,
        identity: LocalIdentityKey,
    ) -> Result<Self, AuthClientError> {
        let http = Client::builder().timeout(Duration::from_secs(10)).build()?;
        Ok(Self {
            origin: origin.into().trim_end_matches('/').to_owned(),
            http,
            session_path,
            identity,
        })
    }

    /// Returns this device's persistent Ed25519 `EndpointId`.
    #[must_use]
    pub fn endpoint_id(&self) -> &str {
        self.identity.endpoint_id()
    }

    /// Registers a new account and immediately logs in to create an encrypted session.
    ///
    /// # Errors
    /// Returns [`AuthClientError`] on network failure or rejected username/password.
    pub async fn register_and_login(
        &self,
        username: &str,
        password: &str,
    ) -> Result<AuthSession, AuthClientError> {
        let resp = self
            .http
            .post(format!("{}/v1/auth/register", self.origin))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(
                serde_json::json!({
                    "username": username.trim(),
                    "password": password,
                })
                .to_string(),
            )
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(extract_remote_error(resp).await);
        }
        self.login(username, password).await
    }

    /// Authenticates with Argon2id credentials + fresh Ed25519 `EndpointId` `PoP` signature.
    ///
    /// # Errors
    /// Returns [`AuthClientError`] on invalid credentials or network failure.
    pub async fn login(
        &self,
        username: &str,
        password: &str,
    ) -> Result<AuthSession, AuthClientError> {
        let now = current_unix_secs();
        let pop_sig = self.identity.sign_login_pop(now);
        let resp = self
            .http
            .post(format!("{}/v1/auth/login", self.origin))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(
                serde_json::json!({
                    "username": username.trim(),
                    "password": password,
                    "endpoint_id": self.identity.endpoint_id(),
                    "timestamp_unix": now,
                    "endpoint_pop_signature_hex": pop_sig,
                })
                .to_string(),
            )
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(extract_remote_error(resp).await);
        }
        let body = resp.text().await?;
        let tok: TokenApiResponse =
            serde_json::from_str(&body).map_err(|e| AuthClientError::Parse(e.to_string()))?;

        let session = AuthSession {
            user_id: tok.user_id,
            username: if tok.username.is_empty() {
                username.trim().to_ascii_lowercase()
            } else {
                tok.username
            },
            roles: vec!["player".to_owned()],
            endpoint_id: self.identity.endpoint_id().to_owned(),
            biscuit_token: tok.biscuit_token,
            expires_at_unix: now.saturating_add(tok.expires_in_secs),
            refresh_token: tok.refresh_token,
            kid: tok.kid,
            origin: self.origin.clone(),
        };
        self.save_session(&session)?;
        Ok(session)
    }

    /// Exchanges a stored refresh token + fresh `PoP` signature for a new 15-minute Biscuit.
    ///
    /// # Errors
    /// Returns [`AuthClientError`] if the refresh token is revoked/expired or server unreachable.
    pub async fn refresh(&self, existing: &AuthSession) -> Result<AuthSession, AuthClientError> {
        let now = current_unix_secs();
        let pop_sig = self.identity.sign_login_pop(now);
        let resp = self
            .http
            .post(format!("{}/v1/auth/refresh", self.origin))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(
                serde_json::json!({
                    "refresh_token": existing.refresh_token,
                    "endpoint_id": self.identity.endpoint_id(),
                    "timestamp_unix": now,
                    "endpoint_pop_signature_hex": pop_sig,
                })
                .to_string(),
            )
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(extract_remote_error(resp).await);
        }
        let body = resp.text().await?;
        let tok: TokenApiResponse =
            serde_json::from_str(&body).map_err(|e| AuthClientError::Parse(e.to_string()))?;

        let session = AuthSession {
            user_id: tok.user_id,
            username: if tok.username.is_empty() {
                existing.username.clone()
            } else {
                tok.username
            },
            roles: existing.roles.clone(),
            endpoint_id: self.identity.endpoint_id().to_owned(),
            biscuit_token: tok.biscuit_token,
            expires_at_unix: now.saturating_add(tok.expires_in_secs),
            refresh_token: tok.refresh_token,
            kid: tok.kid,
            origin: self.origin.clone(),
        };
        self.save_session(&session)?;
        Ok(session)
    }

    /// Fetches `GET /v1/account/me` using an active Biscuit bearer token.
    ///
    /// # Errors
    /// Returns [`AuthClientError`] on unauthorized or network error.
    pub async fn fetch_me(&self, session: &AuthSession) -> Result<AccountProfile, AuthClientError> {
        let resp = self
            .http
            .get(format!("{}/v1/account/me", self.origin))
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", session.biscuit_token),
            )
            .header("x-vane-endpoint-id", &session.endpoint_id)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(extract_remote_error(resp).await);
        }
        let body = resp.text().await?;
        serde_json::from_str(&body).map_err(|e| AuthClientError::Parse(e.to_string()))
    }

    /// Loads and decrypts the persisted session from `session.vanevault`.
    #[must_use]
    pub fn load_session(&self) -> Option<AuthSession> {
        let container = fs::read(&self.session_path).ok()?;
        let passphrase = self.vault_passphrase();
        let plaintext = open_vault(&container, &passphrase).ok()?;
        let session: AuthSession = serde_json::from_slice(&plaintext).ok()?;
        if session.origin != self.origin {
            return None;
        }
        Some(session)
    }

    /// Encrypts and atomically saves `session` to `session.vanevault`.
    ///
    /// # Errors
    /// Returns [`AuthClientError::Vault`] or [`AuthClientError::Io`].
    pub fn save_session(&self, session: &AuthSession) -> Result<(), AuthClientError> {
        let json =
            serde_json::to_vec(session).map_err(|e| AuthClientError::Parse(e.to_string()))?;
        let mut salt = [0_u8; 16];
        let mut nonce = [0_u8; 24];
        getrandom::fill(&mut salt).map_err(|e| AuthClientError::Io(e.to_string()))?;
        getrandom::fill(&mut nonce).map_err(|e| AuthClientError::Io(e.to_string()))?;
        let sealed = seal_vault(&json, &self.vault_passphrase(), salt, nonce)
            .map_err(|e| AuthClientError::Vault(e.to_string()))?;

        if let Some(parent) = self.session_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AuthClientError::Io(e.to_string()))?;
        }
        let tmp = self.session_path.with_extension("vanevault.tmp");
        fs::write(&tmp, &sealed).map_err(|e| AuthClientError::Io(e.to_string()))?;
        set_owner_only_permissions(&tmp);
        fs::rename(&tmp, &self.session_path).map_err(|e| AuthClientError::Io(e.to_string()))?;
        Ok(())
    }

    /// Deletes the persisted session vault file (Sign Out).
    ///
    /// # Errors
    /// Returns [`AuthClientError::Io`] if deletion fails for a reason other than `NotFound`.
    pub fn sign_out(&self) -> Result<(), AuthClientError> {
        match fs::remove_file(&self.session_path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AuthClientError::Io(e.to_string())),
        }
    }

    fn vault_passphrase(&self) -> [u8; 32] {
        // Bound to the local 0600 Ed25519 identity private key bytes so copying the vault file
        // alone cannot decrypt tokens on another machine.
        self.identity.signing_key.to_bytes()
    }
}

async fn extract_remote_error(resp: reqwest::Response) -> AuthClientError {
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let message = serde_json::from_str::<ApiErrorBody>(&text)
        .map_or_else(|_| text.trim().to_owned(), |b| b.error);
    AuthClientError::Remote { status, message }
}

fn default_identity_key_path() -> PathBuf {
    client_config_dir().join("client_identity.key")
}

fn default_session_vault_path() -> PathBuf {
    client_config_dir().join("session.vanevault")
}

fn set_owner_only_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}
