use std::convert::Infallible;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use axum::Json;

use crate::aurion::auth::login;
use crate::aurion::navigate::verify_session;
use crate::error::{ApiError, ErrorBody};
use crate::models::{LoginRequest, SessionStatus};
use crate::routes::extract_token;
use crate::state::AppState;

pub struct ClientIp(pub String);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if let Some(xff) = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
        {
            if let Some(first) = xff
                .split(',')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(Self(first.to_string()));
            }
        }
        if let Some(real_ip) = parts
            .headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Ok(Self(real_ip.to_string()));
        }
        if let Some(ci) = parts.extensions.get::<ConnectInfo<SocketAddr>>() {
            return Ok(Self(ci.0.ip().to_string()));
        }
        Ok(Self("unknown".to_string()))
    }
}

#[utoipa::path(
    post,
    path = "/v1/token",
    tag = "Auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Jeton de session WebAurion à passer dans le header Token", body = String, content_type = "text/plain"),
        (status = 401, description = "Identifiants invalides", body = ErrorBody),
        (status = 429, description = "Trop de tentatives de connexion", body = ErrorBody),
        (status = 502, description = "Erreur amont WebAurion", body = ErrorBody)
    )
)]
pub async fn login_handler(
    State(state): State<AppState>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<LoginRequest>,
) -> Result<String, ApiError> {
    if !state.check_login_rate_limit(&client_ip).await {
        return Err(ApiError::TooManyRequests);
    }

    let token = login(
        &state.login_client,
        &state.config.aurion_base_url,
        &payload.username,
        &payload.password,
    )
    .await?;

    state.mark_token_verified(&token).await;
    Ok(token)
}

#[utoipa::path(
    get,
    path = "/v1/session",
    tag = "Auth",
    security(("ApiKeyAuth" = [])),
    responses(
        (status = 200, description = "Session WebAurion active et vérifiée", body = SessionStatus),
        (status = 401, description = "Jeton manquant, invalide ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur amont WebAurion", body = ErrorBody)
    )
)]
pub async fn session_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SessionStatus>, ApiError> {
    let token = extract_token(&headers)?;
    verify_session(&state, &token).await?;
    Ok(Json(SessionStatus { valid: true }))
}

#[utoipa::path(
    post,
    path = "/v1/logout",
    tag = "Auth",
    security(("ApiKeyAuth" = [])),
    responses(
        (status = 200, description = "Caches serveur invalidés pour ce jeton", body = SessionStatus),
        (status = 401, description = "Jeton manquant ou invalide", body = ErrorBody)
    )
)]
pub async fn logout_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SessionStatus>, ApiError> {
    let token = extract_token(&headers)?;
    state.invalidate_token(&token).await;
    Ok(Json(SessionStatus { valid: false }))
}
