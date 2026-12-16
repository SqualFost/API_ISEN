use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("jeton d'authentification manquant")]
    MissingToken,

    #[error("jeton d'authentification invalide")]
    InvalidToken,

    #[error("login ou mot de passe invalide")]
    InvalidCredentials,

    #[error("session expirée ou invalide")]
    SessionExpired,

    #[error("trop de tentatives de connexion, réessayez dans quelques minutes")]
    TooManyRequests,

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
        let (status, client_message) = match &self {
            ApiError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg.clone()),
            ApiError::MissingToken
            | ApiError::InvalidToken
            | ApiError::InvalidCredentials
            | ApiError::SessionExpired => (StatusCode::UNAUTHORIZED, self.to_string()),
            ApiError::TooManyRequests => (StatusCode::TOO_MANY_REQUESTS, self.to_string()),
            ApiError::NotFound(msg) => (StatusCode::NOT_FOUND, msg.clone()),
            ApiError::UpstreamTimeout => {
                tracing::warn!(error = %self, "upstream WebAurion request timed out");
                (StatusCode::GATEWAY_TIMEOUT, self.to_string())
            }
            ApiError::UpstreamError(internal) => {
                tracing::warn!(details = %internal, "upstream WebAurion error");
                (
                    StatusCode::BAD_GATEWAY,
                    "erreur temporaire de communication avec WebAurion".to_string(),
                )
            }
            ApiError::ParseError(internal) => {
                tracing::warn!(details = %internal, "WebAurion HTML/XML parse error");
                (
                    StatusCode::BAD_GATEWAY,
                    "réponse inattendue reçue du serveur WebAurion".to_string(),
                )
            }
        };

        (
            status,
            Json(ErrorBody {
                error: client_message,
            }),
        )
            .into_response()
    }
}
