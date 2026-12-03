use axum::extract::State;
use axum::Json;

use crate::aurion::auth::login;
use crate::error::{ApiError, ErrorBody};
use crate::models::LoginRequest;
use crate::state::AppState;

#[utoipa::path(
    post,
    path = "/v1/token",
    tag = "Auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Jeton de session WebAurion à passer dans le header Token", body = String, content_type = "text/plain"),
        (status = 401, description = "Identifiants invalides", body = ErrorBody),
        (status = 502, description = "Erreur amont WebAurion", body = ErrorBody)
    )
)]
pub async fn login_handler(
    State(state): State<AppState>,
    Json(payload): Json<LoginRequest>,
) -> Result<String, ApiError> {
    login(
        &state.login_client,
        &state.config.aurion_base_url,
        &payload.username,
        &payload.password,
    )
    .await
}
