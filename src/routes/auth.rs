use axum::extract::State;
use axum::Json;

use crate::aurion::auth::login;
use crate::error::ApiError;
use crate::models::LoginRequest;
use crate::state::AppState;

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
