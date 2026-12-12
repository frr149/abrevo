//! Read-only HTTP client for the Brevo REST API v3.
//!
//! The [`Api`] trait has exactly one verb, `get`. There is no code path that
//! sends POST/PUT/PATCH/DELETE (a meta test enforces it), so a write cannot
//! happen by accident: the capability does not exist.

use crate::auth;
use crate::error::{Failure, exit};
use serde_json::Value;
use std::cell::Cell;
use std::fmt;
use std::time::Duration;

pub const DEFAULT_BASE_URL: &str = "https://api.brevo.com/v3";
pub const AUTHORISED_IPS_URL: &str = "https://app.brevo.com/security/authorised_ips";
const MAX_RATE_RETRIES: u32 = 5;
const MAX_SERVER_RETRIES: u32 = 3;
const MAX_WAIT_SECS: u64 = 60;

pub type Query = Vec<(String, String)>;

#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    /// 401: the key is wrong, revoked, or not a REST key.
    KeyRejected {
        message: String,
    },
    /// 401/403 because the request comes from an IP the account has not authorised.
    IpNotAuthorised {
        message: String,
    },
    /// 403: the key cannot read this resource.
    PermissionDenied {
        path: String,
        message: String,
    },
    NotFound {
        path: String,
        message: String,
    },
    /// Other 4xx (invalid parameter, out of range...).
    BadRequest {
        path: String,
        status: u16,
        code: String,
        message: String,
    },
    RateLimited {
        path: String,
        attempts: u32,
    },
    Server {
        path: String,
        status: u16,
        attempts: u32,
    },
    Network {
        path: String,
        detail: String,
    },
    Decode {
        path: String,
        detail: String,
    },
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::KeyRejected { message } => {
                write!(f, "Brevo rejected the API key (401: {message})")
            }
            ApiError::IpNotAuthorised { message } => write!(
                f,
                "Brevo blocked the request because this machine's IP address is not in the account's authorised IPs (Brevo said: {message})"
            ),
            ApiError::PermissionDenied { path, message } => {
                write!(f, "the API key may not read GET {path} (403: {message})")
            }
            ApiError::NotFound { path, message } => {
                write!(f, "not found: GET {path} (404: {message})")
            }
            ApiError::BadRequest {
                path,
                status,
                code,
                message,
            } => write!(f, "Brevo refused GET {path} ({status} {code}: {message})"),
            ApiError::RateLimited { path, attempts } => write!(
                f,
                "still rate limited by Brevo on GET {path} after {attempts} attempts"
            ),
            ApiError::Server {
                path,
                status,
                attempts,
            } => write!(
                f,
                "Brevo server error {status} on GET {path} after {attempts} attempts"
            ),
            ApiError::Network { path, detail } => {
                write!(f, "could not reach Brevo for GET {path}: {detail}")
            }
            ApiError::Decode { path, detail } => {
                write!(
                    f,
                    "Brevo returned a response abrevo could not read for GET {path}: {detail}"
                )
            }
        }
    }
}

impl ApiError {
    pub fn exit_code(&self) -> i32 {
        match self {
            ApiError::KeyRejected { .. }
            | ApiError::IpNotAuthorised { .. }
            | ApiError::PermissionDenied { .. } => exit::AUTH,
            ApiError::NotFound { .. } => exit::NOT_FOUND,
            ApiError::RateLimited { .. } => exit::RATE_LIMITED,
            ApiError::Network { .. } => exit::NETWORK,
            ApiError::BadRequest { .. } | ApiError::Server { .. } | ApiError::Decode { .. } => {
                exit::ERROR
            }
        }
    }

    pub fn hint(&self) -> String {
        match self {
            ApiError::KeyRejected { .. } => "check the key with `abrevo doctor`; REST keys start with xkeysib- (SMTP keys, xsmtpsib-, do not work), and a deleted key stays rejected".into(),
            ApiError::IpNotAuthorised { .. } => format!(
                "add this machine's IP in Brevo: Settings > Security > Authorised IPs ({AUTHORISED_IPS_URL}), or deactivate IP blocking there; then run `abrevo doctor`"
            ),
            ApiError::PermissionDenied { .. } => "run `abrevo doctor` to see which resources this key can read; a key with more permissions is needed for this one".into(),
            ApiError::NotFound { path, .. } => format!("check the id or email; see what exists with `{}`", list_command_for(path)),
            ApiError::BadRequest { .. } => "check the flag values against `abrevo <command> --help`; dates are ISO-8601 (YYYY-MM-DD)".into(),
            ApiError::RateLimited { .. } => "wait a minute and run the same command again; exports can continue with --resume".into(),
            ApiError::Server { .. } => "Brevo had a server error; run the same command again later (exports: add --resume)".into(),
            ApiError::Network { .. } => "check the network connection and run the same command again".into(),
            ApiError::Decode { .. } => "this is unexpected; run the same call with `abrevo raw GET <path>` to see the response".into(),
        }
    }
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Failure::new(e.exit_code(), auth::redact(&e.to_string())).hint(e.hint())
    }
}

/// The listing command that shows what exists under an API path.
pub fn list_command_for(path: &str) -> &'static str {
    if path.starts_with("/contacts/lists") {
        "abrevo lists list"
    } else if path.starts_with("/contacts/folders") {
        "abrevo folders list"
    } else if path.starts_with("/emailCampaigns") {
        "abrevo campaigns list"
    } else if path.starts_with("/contacts") {
        "abrevo contacts list"
    } else {
        "abrevo schema"
    }
}

/// The only operation abrevo performs against Brevo.
pub trait Api {
    fn get(&self, path: &str, query: &[(String, String)]) -> Result<Value, ApiError>;
}

/// Does this Brevo error message mean "your IP is not authorised"?
pub fn is_ip_block(message: &str) -> bool {
    let m = message.to_lowercase();
    m.contains("unrecognised ip")
        || m.contains("unrecognized ip")
        || m.contains("authorised_ips")
        || m.contains("authorized_ips")
        || (m.contains("ip address")
            && (m.contains("not authorised")
                || m.contains("not authorized")
                || m.contains("unauthorised")
                || m.contains("unauthorized")))
}

/// Extracts Brevo's `{code, message}` error body; falls back to the raw text.
pub fn error_body(body: &str) -> (String, String) {
    match serde_json::from_str::<Value>(body) {
        Ok(v) => (
            v.get("code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            v.get("message")
                .and_then(Value::as_str)
                .unwrap_or(body.trim())
                .to_string(),
        ),
        Err(_) => (String::new(), body.trim().chars().take(300).collect()),
    }
}

/// Classifies a non-2xx, non-retryable response.
pub fn classify(path: &str, status: u16, body: &str) -> ApiError {
    let (code, message) = error_body(body);
    let message = auth::redact(&message);
    if (status == 401 || status == 403) && is_ip_block(&message) {
        return ApiError::IpNotAuthorised { message };
    }
    match status {
        401 => ApiError::KeyRejected { message },
        403 => ApiError::PermissionDenied {
            path: path.to_string(),
            message,
        },
        404 => ApiError::NotFound {
            path: path.to_string(),
            message,
        },
        _ => ApiError::BadRequest {
            path: path.to_string(),
            status,
            code,
            message,
        },
    }
}

/// How long to wait before retry number `attempt` (0-based), honouring
/// `x-sib-ratelimit-reset` (seconds) when Brevo sends it. Always 1..=60 s.
pub fn retry_wait(reset_header: Option<u64>, attempt: u32) -> Duration {
    let secs = match reset_header {
        Some(s) => s.max(1),
        None => 2u64.saturating_pow(attempt.min(10) + 1),
    };
    Duration::from_secs(secs.min(MAX_WAIT_SECS))
}

/// Validates an `ABREVO_BASE_URL` override (for tests and proxies): plain
/// HTTP is only allowed to localhost, so the key never travels in clear.
pub fn base_url_from_env(value: Option<String>) -> Result<String, Failure> {
    let Some(v) = value.filter(|v| !v.trim().is_empty()) else {
        return Ok(DEFAULT_BASE_URL.to_string());
    };
    let v = v.trim().trim_end_matches('/').to_string();
    let local = v.starts_with("http://127.0.0.1") || v.starts_with("http://localhost");
    if v.starts_with("https://") || local {
        Ok(v)
    } else {
        Err(Failure::usage(format!(
            "ABREVO_BASE_URL={v} is not allowed: use https://, or http:// only for localhost"
        ))
        .hint("unset ABREVO_BASE_URL to use the real API"))
    }
}

pub struct HttpApi {
    base: String,
    key: String,
    http: reqwest::blocking::Client,
    /// Requests left in the current rate-limit window, if Brevo told us.
    remaining: Cell<Option<u64>>,
    reset: Cell<Option<u64>>,
    sleep: fn(Duration),
}

impl HttpApi {
    pub fn new(base: String, key: String) -> Result<Self, Failure> {
        let http = reqwest::blocking::Client::builder()
            .user_agent(concat!("abrevo/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| Failure::local(format!("could not build the HTTP client: {e}")))?;
        Ok(Self {
            base,
            key,
            http,
            remaining: Cell::new(None),
            reset: Cell::new(None),
            sleep: std::thread::sleep,
        })
    }

    fn wait(&self, d: Duration, why: &str) {
        eprintln!("info: {why}; waiting {}s", d.as_secs());
        (self.sleep)(d);
    }
}

fn header_u64(h: &reqwest::header::HeaderMap, name: &str) -> Option<u64> {
    h.get(name)?.to_str().ok()?.trim().parse().ok()
}

impl Api for HttpApi {
    fn get(&self, path: &str, query: &[(String, String)]) -> Result<Value, ApiError> {
        if self.remaining.get() == Some(0) {
            let d = retry_wait(self.reset.get(), 0);
            self.wait(
                d,
                "Brevo rate-limit window used up (x-sib-ratelimit-remaining: 0)",
            );
            self.remaining.set(None);
        }
        let url = format!("{}{}", self.base, path);
        let (mut rate_tries, mut server_tries, mut net_tries) = (0u32, 0u32, 0u32);
        loop {
            let sent = self
                .http
                .get(&url)
                .header("api-key", &self.key)
                .header("accept", "application/json")
                .query(query)
                .send();
            let resp = match sent {
                Ok(r) => r,
                Err(e) => {
                    let detail = auth::redact(&e.to_string());
                    if (e.is_connect() || e.is_timeout()) && net_tries < MAX_SERVER_RETRIES {
                        let d = retry_wait(None, net_tries);
                        net_tries += 1;
                        self.wait(
                            d,
                            &format!(
                                "network error ({detail}), retry {net_tries}/{MAX_SERVER_RETRIES}"
                            ),
                        );
                        continue;
                    }
                    return Err(ApiError::Network {
                        path: path.to_string(),
                        detail,
                    });
                }
            };
            let status = resp.status().as_u16();
            let headers = resp.headers().clone();
            self.remaining
                .set(header_u64(&headers, "x-sib-ratelimit-remaining"));
            self.reset
                .set(header_u64(&headers, "x-sib-ratelimit-reset"));
            let body = resp.text().map_err(|e| ApiError::Decode {
                path: path.to_string(),
                detail: e.to_string(),
            })?;
            match status {
                200..=299 => {
                    if body.trim().is_empty() {
                        return Ok(Value::Object(Default::default()));
                    }
                    return serde_json::from_str(&body).map_err(|e| ApiError::Decode {
                        path: path.to_string(),
                        detail: e.to_string(),
                    });
                }
                429 => {
                    if rate_tries >= MAX_RATE_RETRIES {
                        return Err(ApiError::RateLimited {
                            path: path.to_string(),
                            attempts: rate_tries + 1,
                        });
                    }
                    let d = retry_wait(header_u64(&headers, "x-sib-ratelimit-reset"), rate_tries);
                    rate_tries += 1;
                    self.wait(
                        d,
                        &format!(
                            "rate limited by Brevo (429), retry {rate_tries}/{MAX_RATE_RETRIES}"
                        ),
                    );
                }
                500..=599 => {
                    if server_tries >= MAX_SERVER_RETRIES {
                        return Err(ApiError::Server {
                            path: path.to_string(),
                            status,
                            attempts: server_tries + 1,
                        });
                    }
                    let d = retry_wait(None, server_tries);
                    server_tries += 1;
                    self.wait(
                        d,
                        &format!(
                            "Brevo server error {status}, retry {server_tries}/{MAX_SERVER_RETRIES}"
                        ),
                    );
                }
                _ => return Err(classify(path, status, &body)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn ip_block_is_detected_on_401() {
        let body = r#"{"code":"unauthorized","message":"We have detected you are using an unrecognised IP address 192.0.2.10. If you performed this action make sure to add the new IP address in this link: https://app.brevo.com/security/authorised_ips"}"#;
        let e = classify("/account", 401, body);
        assert!(matches!(e, ApiError::IpNotAuthorised { .. }));
        assert_eq!(e.exit_code(), exit::AUTH);
        assert!(e.hint().contains(AUTHORISED_IPS_URL));
    }

    #[test]
    fn plain_401_is_key_rejected() {
        let e = classify(
            "/account",
            401,
            r#"{"code":"unauthorized","message":"Key not found"}"#,
        );
        assert_eq!(
            e,
            ApiError::KeyRejected {
                message: "Key not found".into()
            }
        );
        assert!(e.hint().contains("xkeysib-"));
    }

    #[test]
    fn status_classes_map_to_exit_codes() {
        assert_eq!(classify("/x", 403, "{}").exit_code(), exit::AUTH);
        assert_eq!(classify("/x", 404, "{}").exit_code(), exit::NOT_FOUND);
        assert_eq!(classify("/x", 400, "not json").exit_code(), exit::ERROR);
    }

    #[test]
    fn error_message_never_contains_a_key() {
        let e = classify(
            "/x",
            400,
            r#"{"code":"bad","message":"key xkeysib-secret123 invalid"}"#,
        );
        assert!(!e.to_string().contains("secret123"));
    }

    #[test]
    fn base_url_override_rules() {
        assert_eq!(base_url_from_env(None).unwrap(), DEFAULT_BASE_URL);
        assert_eq!(
            base_url_from_env(Some("http://127.0.0.1:9/v3/".into())).unwrap(),
            "http://127.0.0.1:9/v3"
        );
        assert!(base_url_from_env(Some("http://evil.example.com".into())).is_err());
    }

    proptest! {
        #[test]
        fn retry_wait_is_bounded(reset in proptest::option::of(0u64..100_000), attempt in 0u32..1000) {
            let d = retry_wait(reset, attempt).as_secs();
            prop_assert!((1..=MAX_WAIT_SECS).contains(&d));
        }

        #[test]
        fn classify_never_panics_and_never_succeeds(status in 400u16..600, body in ".{0,200}") {
            let e = classify("/p", status, &body);
            prop_assert!(e.exit_code() != exit::OK);
        }
    }
}
