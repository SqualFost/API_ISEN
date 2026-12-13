use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use reqwest::header::{ACCEPT, COOKIE};

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::MENU_SELF_INFO;
use crate::error::{ApiError, ErrorBody};
use crate::models::PersonalInformations;
use crate::parsers::personal::{
    detect_image_mime, extract_profile_photo_src, parse_data_uri, parse_personal_informations_html,
};
use crate::routes::{cached_token_fetch, extract_token, RefreshQuery};
use crate::state::AppState;

fn resolve_photo_url(base_url: &str, src: &str) -> (String, bool) {
    let trimmed = src.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let same_origin = trimmed.starts_with(base_url);
        return (trimmed.to_string(), same_origin);
    }
    if trimmed.starts_with('/') {
        return (format!("{base_url}{trimmed}"), true);
    }
    (format!("{base_url}/faces/{trimmed}"), true)
}

async fn fetch_profile_photo_data_uri(state: &AppState, token: &str, src: &str) -> Option<String> {
    let trimmed = src.trim();
    if trimmed.starts_with("data:image/") {
        if parse_data_uri(trimmed).is_some() {
            return Some(trimmed.to_string());
        }
        tracing::warn!("inline profile photo data URI could not be decoded");
        return None;
    }

    let (photo_url, send_cookie) = resolve_photo_url(&state.config.aurion_base_url, trimmed);
    let mut req = state
        .http_client
        .get(&photo_url)
        .header(ACCEPT, "image/*,*/*;q=0.8");
    if send_cookie {
        req = req.header(COOKIE, format!("JSESSIONID={token}"));
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!(%err, "failed to fetch WebAurion profile photo");
            return None;
        }
    };

    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "WebAurion profile photo returned non-success status");
        return None;
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(err) => {
            tracing::warn!(%err, "failed to read WebAurion profile photo bytes");
            return None;
        }
    };

    let Some(mime) = detect_image_mime(&bytes, content_type.as_deref()) else {
        tracing::warn!(
            byte_len = bytes.len(),
            content_type = content_type.as_deref().unwrap_or(""),
            "WebAurion profile photo payload is not a recognized image"
        );
        return None;
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

async fn fetch_personal_info(
    state: &AppState,
    token: &str,
    refresh: bool,
) -> Result<PersonalInformations, ApiError> {
    cached_token_fetch(state, token, "personal_info", refresh, || async {
        let page_html = navigate_to_menu(state, token, MENU_SELF_INFO).await?;
        let mut info = parse_personal_informations_html(&page_html);

        match extract_profile_photo_src(&page_html) {
            Some(photo_src) => {
                let preview: String = photo_src.chars().take(96).collect();
                tracing::debug!(photo_src_preview = %preview, "found profile photo candidate in TeacherPage");
                info.photo = fetch_profile_photo_data_uri(state, token, &photo_src).await;
            }
            None => {
                tracing::debug!("no profile photo <img> candidate found in TeacherPage HTML");
            }
        }

        Ok(info)
    })
    .await
}

#[utoipa::path(
    get,
    path = "/v1/personal-informations",
    tag = "Profile",
    security(("ApiKeyAuth" = [])),
    params(RefreshQuery),
    responses(
        (status = 200, description = "Fiche étudiant complète (état civil, adresses, téléphones/emails, bac, dernier diplôme, parents, photo de profil)", body = PersonalInformations),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn personal_info_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Json<PersonalInformations>, ApiError> {
    let token = extract_token(&headers)?;
    let info = fetch_personal_info(&state, &token, query.refresh).await?;
    Ok(Json(info))
}

#[utoipa::path(
    get,
    path = "/v1/personal-informations/photo",
    tag = "Profile",
    security(("ApiKeyAuth" = [])),
    params(RefreshQuery),
    responses(
        (status = 200, description = "Photo de profil binaire (JPEG/PNG/WebP/GIF)", content_type = "image/jpeg"),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 404, description = "Aucune photo de profil trouvée sur WebAurion", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn personal_photo_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Response, ApiError> {
    let token = extract_token(&headers)?;
    let info = fetch_personal_info(&state, &token, query.refresh).await?;

    let Some(photo_uri) = info.photo.as_deref() else {
        return Err(ApiError::NotFound(
            "photo de profil introuvable sur WebAurion".to_string(),
        ));
    };

    let Some((mime, bytes)) = parse_data_uri(photo_uri) else {
        return Err(ApiError::ParseError(
            "impossible de décoder la photo de profil".to_string(),
        ));
    };

    let content_type =
        HeaderValue::from_str(&mime).unwrap_or_else(|_| HeaderValue::from_static("image/jpeg"));

    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, content_type),
            (
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=120"),
            ),
        ],
        bytes,
    )
        .into_response())
}
