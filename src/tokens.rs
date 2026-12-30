//! Supplies access tokens from the encrypted storage and renews them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::api::TokenSource;
use crate::credentials::{CredentialStore, Credentials, StoreError};
use crate::error::ApiError;
use crate::http::{new_agent, REQUEST_TIMEOUT};

pub(crate) const OFFICIAL_BASE_URL: &str = "https://kauth.kakao.com";
const TOKEN_PATH: &str = "/oauth/token";
/// Renewing this early keeps a token from expiring during a run.
const EXPIRY_MARGIN_SECS: u64 = 5 * 60;
/// Kakao's code for too many token requests.
const TOO_MANY_REQUESTS: &str = "KOE237";

/// The tokens of the stored login.
pub struct StoredTokens {
    server: TokenServer,
    store: CredentialStore,
}

/// Kakao's answer to a login or a renewal.
#[derive(Deserialize)]
pub(crate) struct TokenReply {
    pub(crate) access_token: String,
    pub(crate) expires_in: u64,
    pub(crate) refresh_token: Option<String>,
    pub(crate) refresh_token_expires_in: Option<u64>,
    pub(crate) scope: Option<String>,
}

#[derive(Deserialize)]
struct TokenErrorReply {
    error: String,
    error_code: Option<String>,
}

impl StoredTokens {
    /// Uses the real Kakao login server.
    pub fn new(store: CredentialStore) -> Self {
        Self::with_base_url(OFFICIAL_BASE_URL, REQUEST_TIMEOUT, store)
    }

    /// Uses another login server, so that tests need no Kakao account.
    pub fn with_base_url(
        base_url: &str,
        timeout: Duration,
        store: CredentialStore,
    ) -> Self {
        Self {
            server: TokenServer::new(base_url, timeout),
            store,
        }
    }

    /// Renews `known_token`, unless another process already did so.
    fn replace(&self, known_token: &str) -> Result<String, ApiError> {
        let store = self.store.lock().map_err(to_api_error)?;
        let mut credentials = store.load().map_err(to_api_error)?;
        if credentials.access_token == known_token {
            let reply = self.server.request(&[
                ("grant_type", "refresh_token"),
                ("client_id", &credentials.client_id),
                ("client_secret", &credentials.client_secret),
                ("refresh_token", &credentials.refresh_token),
            ])?;
            apply_reply(&mut credentials, reply, now_secs());
            // Kakao may have cancelled the old refresh token, so the new
            // one is on disk before anybody uses the access token.
            store.save(&credentials).map_err(to_api_error)?;
        }
        Ok(credentials.access_token)
    }
}

/// The one Kakao address that hands out tokens.
pub(crate) struct TokenServer {
    agent: ureq::Agent,
    base_url: String,
}

impl TokenServer {
    pub(crate) fn new(base_url: &str, timeout: Duration) -> Self {
        Self {
            agent: new_agent(base_url, timeout),
            base_url: base_url.to_owned(),
        }
    }

    /// Sends one token request. The causes of failures are dropped,
    /// because they could quote the request.
    pub(crate) fn request(
        &self,
        form: &[(&str, &str)],
    ) -> Result<TokenReply, ApiError> {
        let mut response = self
            .agent
            .post(format!("{}{TOKEN_PATH}", self.base_url))
            .send_form(form.iter().copied())
            .map_err(|_| ApiError::Unreachable)?;
        let body = response
            .body_mut()
            .read_to_vec()
            .map_err(|_| ApiError::Unreachable)?;
        if !response.status().is_success() {
            return Err(classify_failure(response.status().as_u16(), &body));
        }
        serde_json::from_slice(&body).map_err(|_| ApiError::InvalidResponse)
    }
}

impl TokenSource for StoredTokens {
    fn access_token(&self) -> Result<String, ApiError> {
        let credentials = self.store.load().map_err(to_api_error)?;
        let renewal_time = now_secs().saturating_add(EXPIRY_MARGIN_SECS);
        if credentials.access_expires_at > renewal_time {
            return Ok(credentials.access_token);
        }
        self.replace(&credentials.access_token)
    }

    fn refresh(&self, rejected: &str) -> Result<String, ApiError> {
        self.replace(rejected)
    }
}

/// Takes over a renewal. Kakao sends a new refresh token only in the last
/// month of the old one, which otherwise stays valid.
fn apply_reply(credentials: &mut Credentials, reply: TokenReply, now: u64) {
    credentials.access_token = reply.access_token;
    credentials.access_expires_at = now.saturating_add(reply.expires_in);
    if let Some(refresh_token) = reply.refresh_token {
        credentials.refresh_token = refresh_token;
    }
    if let Some(seconds) = reply.refresh_token_expires_in {
        credentials.refresh_expires_at = now.saturating_add(seconds);
    }
    if let Some(scope) = reply.scope {
        credentials.scopes = split_scopes(&scope);
    }
}

fn classify_failure(status: u16, body: &[u8]) -> ApiError {
    let Ok(reply) = serde_json::from_slice::<TokenErrorReply>(body) else {
        return ApiError::UnexpectedStatus { status };
    };
    if reply.error_code.as_deref() == Some(TOO_MANY_REQUESTS) {
        return ApiError::QuotaExceeded;
    }
    match reply.error.as_str() {
        "invalid_grant" | "invalid_client" => ApiError::LoginRequired,
        _ => ApiError::UnexpectedStatus { status },
    }
}

fn to_api_error(error: StoreError) -> ApiError {
    match error {
        StoreError::Missing => ApiError::LoginRequired,
        StoreError::Damaged | StoreError::Unavailable => {
            ApiError::StorageFailed
        }
    }
}

/// Kakao separates scopes with spaces.
pub(crate) fn split_scopes(scope: &str) -> Vec<String> {
    scope.split_whitespace().map(str::to_owned).collect()
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}
