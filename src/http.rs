//! HTTP settings shared by every call to Kakao.

use std::time::Duration;

const LOOPBACK_PREFIX: &str = "http://127.0.0.1:";

/// How long a call to the real server may take.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Creates an agent for one server. Plain HTTP works only on the
/// loopback address, because secrets would otherwise travel unencrypted.
pub(crate) fn new_agent(base_url: &str, timeout: Duration) -> ureq::Agent {
    // No connection is reused: a stale one could make it unclear whether
    // a write was sent. Redirects would repeat a request elsewhere.
    ureq::Agent::config_builder()
        .https_only(!base_url.starts_with(LOOPBACK_PREFIX))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .max_idle_connections(0)
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}
