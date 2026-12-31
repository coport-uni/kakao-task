//! Logs the operator in through the browser.

use std::fmt;
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};

use crate::callback::{CallbackListener, CALLBACK_PATH};
use crate::credentials::Credentials;
use crate::error::ApiError;
use crate::http::REQUEST_TIMEOUT;
use crate::tokens::{
    now_secs, split_scopes, TokenReply, TokenServer, OFFICIAL_BASE_URL,
};

pub(crate) const TASK_SCOPE: &str = "talk_calendar_task";
/// Must match the redirect address registered with Kakao.
const CALLBACK_PORT: u16 = 3000;
const TIME_LIMIT: Duration = Duration::from_secs(3 * 60);
const STATE_BYTES: usize = 32;

/// The app's key and secret. It has no `Debug`, so that it cannot reach a
/// log by accident.
pub struct AppKey {
    pub client_id: String,
    pub client_secret: String,
}

/// Why a login did not succeed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginError {
    /// Nothing was typed, or there is no terminal to type in.
    NoInput,
    /// Another program uses the callback port.
    PortInUse,
    /// The system gave no random numbers.
    NoRandomness,
    /// The browser could not be opened.
    BrowserFailed,
    /// The browser did not come back in time.
    TimedOut,
    /// The user cancelled, or Kakao ended the login.
    Denied,
    /// Kakao did not accept the key, the secret or the code.
    KeyRefused,
    /// The task scope is not among the granted ones.
    ScopeMissing,
    /// The token request failed in another way.
    Api(ApiError),
}

impl fmt::Display for LoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoInput => "the key and the secret must both be typed",
            Self::PortInUse => "another program uses port 3000, close it",
            Self::NoRandomness => "the system gave no random numbers",
            Self::BrowserFailed => "the browser could not be opened",
            Self::TimedOut => "the browser login took too long",
            Self::Denied => "the login was cancelled",
            Self::KeyRefused => "Kakao refused the key or the secret",
            Self::ScopeMissing => "the task scope was not granted",
            Self::Api(error) => return error.fmt(f),
        })
    }
}

impl std::error::Error for LoginError {}

/// Asks for the key and the secret without showing them. They are taken
/// from the terminal only, since arguments and environment variables can
/// be read by other programs.
pub fn read_app_key() -> Result<AppKey, LoginError> {
    let read = |prompt| match rpassword::prompt_password(prompt) {
        Ok(text) if !text.trim().is_empty() => Ok(text.trim().to_owned()),
        _ => Err(LoginError::NoInput),
    };
    Ok(AppKey {
        client_id: read("REST API key (hidden): ")?,
        client_secret: read("Client secret (hidden): ")?,
    })
}

/// The steps from the login page to the tokens.
pub struct LoginFlow {
    base_url: String,
    token_server: TokenServer,
    callback_port: u16,
    time_limit: Duration,
}

impl LoginFlow {
    /// Uses the real Kakao login server.
    pub fn new() -> Self {
        Self::with_base_url(
            OFFICIAL_BASE_URL,
            REQUEST_TIMEOUT,
            CALLBACK_PORT,
            TIME_LIMIT,
        )
    }

    /// Uses another login server, so that tests need no Kakao account.
    /// Port 0 picks a free callback port.
    pub fn with_base_url(
        base_url: &str,
        request_timeout: Duration,
        callback_port: u16,
        time_limit: Duration,
    ) -> Self {
        Self {
            base_url: base_url.to_owned(),
            token_server: TokenServer::new(base_url, request_timeout),
            callback_port,
            time_limit,
        }
    }

    /// Runs one login and returns what has to be stored.
    ///
    /// `open_browser` gets the address of the login page and tells whether
    /// it could open it. The address contains the key, so it must not be
    /// shown or logged.
    pub fn run(
        &self,
        key: &AppKey,
        open_browser: impl FnOnce(&str) -> bool,
    ) -> Result<Credentials, LoginError> {
        let callback = CallbackListener::bind(self.callback_port)?;
        let redirect_uri =
            format!("http://localhost:{}{CALLBACK_PATH}", callback.port());
        let state = new_state()?;
        let address = self.login_address(key, &redirect_uri, &state);
        if !open_browser(&address) {
            return Err(LoginError::BrowserFailed);
        }
        let code = callback.wait_for_code(&state, self.time_limit)?;
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", &key.client_id),
            ("client_secret", &key.client_secret),
            ("redirect_uri", &redirect_uri),
            ("code", &code),
        ];
        let reply =
            self.token_server
                .request(&form)
                .map_err(|error| match error {
                    ApiError::LoginRequired => LoginError::KeyRefused,
                    error => LoginError::Api(error),
                })?;
        to_credentials(key, reply)
    }

    /// Names the scope, because Kakao asks for a "consent while in use"
    /// scope only when the request contains it.
    fn login_address(
        &self,
        key: &AppKey,
        redirect_uri: &str,
        state: &str,
    ) -> String {
        let encode = |text| utf8_percent_encode(text, NON_ALPHANUMERIC);
        format!(
            "{}/oauth/authorize?response_type=code&client_id={}\
             &redirect_uri={}&scope={}&state={}",
            self.base_url,
            encode(&key.client_id),
            encode(redirect_uri),
            encode(TASK_SCOPE),
            encode(state),
        )
    }
}

impl Default for LoginFlow {
    fn default() -> Self {
        Self::new()
    }
}

/// Makes the value that ties the browser's return to this login.
fn new_state() -> Result<String, LoginError> {
    let mut bytes = [0; STATE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| LoginError::NoRandomness)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Checks the granted scopes now, since a login without the task scope
/// would only fail later, at the first task call.
fn to_credentials(
    key: &AppKey,
    reply: TokenReply,
) -> Result<Credentials, LoginError> {
    let scopes = split_scopes(reply.scope.as_deref().unwrap_or_default());
    if !scopes.iter().any(|scope| scope == TASK_SCOPE) {
        return Err(LoginError::ScopeMissing);
    }
    let (Some(refresh_token), Some(refresh_lifetime)) =
        (reply.refresh_token, reply.refresh_token_expires_in)
    else {
        return Err(LoginError::Api(ApiError::InvalidResponse));
    };
    let now = now_secs();
    Ok(Credentials {
        client_id: key.client_id.clone(),
        client_secret: key.client_secret.clone(),
        access_token: reply.access_token,
        access_expires_at: now.saturating_add(reply.expires_in),
        refresh_token,
        refresh_expires_at: now.saturating_add(refresh_lifetime),
        scopes,
    })
}
