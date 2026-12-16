pub mod absences;
pub mod agenda;
pub mod auth;
pub mod notations;
pub mod personal;

use std::future::Future;

use axum::http::{HeaderMap, HeaderValue, Method};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::error::ApiError;
use crate::openapi::ApiDoc;
use crate::state::AppState;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RefreshQuery {
    /// Force le rafraîchissement depuis WebAurion sans utiliser le cache mémoire
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct HealthBody {
    pub status: &'static str,
    pub service: &'static str,
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    responses(
        (status = 200, description = "Service opérationnel", body = HealthBody)
    )
)]
pub async fn health() -> Json<HealthBody> {
    Json(HealthBody {
        status: "ok",
        service: "api_isen",
    })
}

pub fn is_valid_token_format(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 256
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
}

pub fn extract_token(headers: &HeaderMap) -> Result<String, ApiError> {
    let val = headers
        .get("Token")
        .or_else(|| headers.get("token"))
        .ok_or(ApiError::MissingToken)?;

    let raw = val.to_str().map_err(|_| ApiError::InvalidToken)?.trim();

    if raw.is_empty() {
        return Err(ApiError::MissingToken);
    }
    if !is_valid_token_format(raw) {
        return Err(ApiError::InvalidToken);
    }

    Ok(raw.to_string())
}

/// Runs a per-token cached + mutex-serialized WebAurion fetch so parallel tabs never collide
/// on JSF ViewState and cached reads return immediately without hitting WebAurion.
pub async fn cached_token_fetch<T, F, Fut>(
    state: &AppState,
    token: &str,
    cache_suffix: &str,
    refresh: bool,
    fetcher: F,
) -> Result<T, ApiError>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, ApiError>>,
{
    let cache_key = format!("{token}::{cache_suffix}");
    if !refresh {
        if let Some(cached) = state.get_cached_response(&cache_key).await {
            if let Ok(parsed) = T::deserialize(&*cached) {
                return Ok(parsed);
            }
        }
    }

    let lock = state.token_lock(token).await;
    let _guard = lock.lock().await;

    if !refresh {
        if let Some(cached) = state.get_cached_response(&cache_key).await {
            if let Ok(parsed) = T::deserialize(&*cached) {
                return Ok(parsed);
            }
        }
    }

    match fetcher().await {
        Ok(data) => {
            state.mark_token_verified(token).await;
            if let Ok(json_val) = serde_json::to_value(&data) {
                state.set_cached_response(cache_key, json_val).await;
            }
            Ok(data)
        }
        Err(ApiError::SessionExpired) => {
            state.invalidate_token(token).await;
            Err(ApiError::SessionExpired)
        }
        Err(err) => Err(err),
    }
}

pub fn build_router(state: AppState) -> Router {
    let parsed_origins: Vec<HeaderValue> = state
        .config
        .allowed_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();

    let allow_origin = if parsed_origins.is_empty() {
        AllowOrigin::any()
    } else {
        AllowOrigin::list(parsed_origins)
    };

    let cors = CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([
            "Token"
                .parse::<axum::http::HeaderName>()
                .expect("valid header"),
            "Content-Type"
                .parse::<axum::http::HeaderName>()
                .expect("valid header"),
            "Authorization"
                .parse::<axum::http::HeaderName>()
                .expect("valid header"),
            "Cache-Control"
                .parse::<axum::http::HeaderName>()
                .expect("valid header"),
        ])
        .expose_headers([HeaderValue::from_static("content-type")
            .to_str()
            .expect("ascii")
            .parse::<axum::http::HeaderName>()
            .expect("valid header")]);

    Router::new()
        .route("/", get(|| async { Redirect::temporary("/swagger") }))
        .route("/v1", get(|| async { Redirect::temporary("/swagger") }))
        .merge(SwaggerUi::new("/swagger").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .route("/health", get(health))
        .route("/v1/token", post(auth::login_handler))
        .route("/v1/session", get(auth::session_handler))
        .route("/v1/logout", post(auth::logout_handler))
        .route("/v1/agenda", get(agenda::agenda_handler))
        .route(
            "/v1/agenda/event/{event_id}",
            get(agenda::agenda_event_handler),
        )
        .route("/v1/notations", get(notations::notations_handler))
        .route(
            "/v1/notations/class",
            get(notations::notations_class_handler),
        )
        .route("/v1/absences", get(absences::absences_handler))
        .route(
            "/v1/personal-informations",
            get(personal::personal_info_handler),
        )
        .route(
            "/v1/personal-informations/photo",
            get(personal::personal_photo_handler),
        )
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
