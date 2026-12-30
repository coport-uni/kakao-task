//! Supplies access tokens from the encrypted storage and renews them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::api::TokenSource;
use crate::credentials::{CredentialStore, Credentials, StoreError};
use crate::error::ApiError;
use crate::http::{new_agent, REQUEST_TIMEOUT};

const OFFICIAL_BASE_URL: &str = "https://kauth.kakao.com";
const TOKEN_PATH: &str = "/oauth/token";
/// Renewing this early keeps a token from expiring during a run.
const EXPIRY_MARGIN_SECS: u64 = 5 * 60;
/// Kakao's code for too many token requests.
const TOO_MANY_REQUESTS: &str = "KOE237";

/// The tokens of the stored login.
pub struct StoredTokens {
    agent: ureq::Agent,
    base_url: String,
    store: CredentialStore,
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    refresh_token_expires_in: Option<u64>,
    scope: Option<String>,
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
            agent: new_agent(base_url, timeout),
            base_url: base_url.to_owned(),
            store,
        }
    }

    /// Renews `known_token`, unless another process already did so.
    fn replace(&self, known_token: &str) -> Result<String, ApiError> {
        let store = self.store.lock().map_err(to_api_error)?;
        let mut credentials = store.load().map_err(to_api_error)?;
        if credentials.access_token == known_token {
            let reply = self.request_tokens(&credentials)?;
            apply_reply(&mut credentials, reply, now_secs());
            // Kakao may have cancelled the old refresh token, so the new
            // one is on disk before anybody uses the access token.
            store.save(&credentials).map_err(to_api_error)?;
        }
        Ok(credentials.access_token)
    }

    fn request_tokens(
        &self,
        credentials: &Credentials,
    ) -> Result<TokenReply, ApiError> {
        let mut response = self
            .agent
            .post(format!("{}{TOKEN_PATH}", self.base_url))
            .send_form([
                ("grant_type", "refresh_token"),
                ("client_id", &credentials.client_id),
                ("client_secret", &credentials.client_secret),
                ("refresh_token", &credentials.refresh_token),
            ])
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
        credentials.scopes =
            scope.split_whitespace().map(str::to_owned).collect();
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

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}
