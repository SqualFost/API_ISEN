use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("missing token header")]
    MissingToken,

    #[error("login ou mot de passe invalide")]
    InvalidCredentials,

    #[error("session expirée ou invalide")]
    SessionExpired,

    #[error("délai d'attente dépassé lors de la connexion à WebAurion")]
    UpstreamTimeout,

    #[error("erreur WebAurion: {0}")]
    UpstreamError(String),

    #[error("erreur d'analyse HTML/XML: {0}")]
    ParseError(String),

    #[error("{0}")]
    BadRequest(String),

    #[error("{0}")]
    NotFound(String),
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ErrorBody {
    pub error: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            ApiError::MissingToken | ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::InvalidCredentials | ApiError::SessionExpired => StatusCode::UNAUTHORIZED,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::UpstreamTimeout => StatusCode::GATEWAY_TIMEOUT,
            ApiError::UpstreamError(_) | ApiError::ParseError(_) => StatusCode::BAD_GATEWAY,
        };

        (
            status,
            Json(ErrorBody {
                error: self.to_string(),
            }),
        )
            .into_response()
    }
}
