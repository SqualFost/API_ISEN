use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::MENU_SELF_INFO;
use crate::error::ApiError;
use crate::models::PersonalInformations;
use crate::parsers::personal::parse_personal_informations_html;
use crate::routes::{cached_token_fetch, extract_token, RefreshQuery};
use crate::state::AppState;

pub async fn personal_info_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Json<PersonalInformations>, ApiError> {
    let token = extract_token(&headers)?;

    let info = cached_token_fetch(&state, &token, "personal_info", query.refresh, || async {
        let page_html = navigate_to_menu(&state, &token, MENU_SELF_INFO).await?;
        Ok(parse_personal_informations_html(&page_html))
    })
    .await?;

    Ok(Json(info))
}
