use reqwest::header::{CONTENT_TYPE, SET_COOKIE};
use reqwest::{Client, StatusCode};

use crate::aurion::{login_url, map_reqwest_error};
use crate::error::ApiError;

/// Authenticates against WebAurion `/login` and extracts the `JSESSIONID` cookie token.
pub async fn login(
    client: &Client,
    base_url: &str,
    username: &str,
    password: &str,
) -> Result<String, ApiError> {
    if username.trim().is_empty() || password.is_empty() {
        return Err(ApiError::InvalidCredentials);
    }

    let response = client
        .post(login_url(base_url))
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .form(&[("username", username), ("password", password)])
        .send()
        .await
        .map_err(map_reqwest_error)?;

    let status = response.status();
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        return Err(ApiError::UpstreamError(format!(
            "WebAurion /login a répondu HTTP {status}"
        )));
    }
    if status != StatusCode::FOUND {
        return Err(ApiError::InvalidCredentials);
    }

    for header_val in response.headers().get_all(SET_COOKIE) {
        if let Ok(raw_cookie) = header_val.to_str() {
            if let Some(session_id) = extract_jsessionid(raw_cookie) {
                return Ok(session_id);
            }
        }
    }

    Err(ApiError::InvalidCredentials)
}

fn extract_jsessionid(raw_cookie: &str) -> Option<String> {
    for part in raw_cookie.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("JSESSIONID=") {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}
