use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::table::{absences_form_fields, scrap_table};
use crate::aurion::{absences_url, MENU_ABSENCES};
use crate::error::{ApiError, ErrorBody};
use crate::models::Absence;
use crate::parsers::absences::parse_absences_html;
use crate::routes::{cached_token_fetch, extract_token, RefreshQuery};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/v1/absences",
    tag = "Absences",
    security(("ApiKeyAuth" = [])),
    params(RefreshQuery),
    responses(
        (status = 200, description = "Liste des absences enregistrées", body = [Absence]),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn absences_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Json<Vec<Absence>>, ApiError> {
    let token = extract_token(&headers)?;
    let url = absences_url(&state.config.aurion_base_url);

    let absences = cached_token_fetch(&state, &token, "absences", query.refresh, || async {
        let page_html = navigate_to_menu(&state, &token, MENU_ABSENCES).await?;
        let fields = absences_form_fields();
        let table_html = scrap_table(
            &state,
            &token,
            &page_html,
            &url,
            &fields,
            &["form:dataTableFavori"],
        )
        .await?;
        Ok(parse_absences_html(&table_html))
    })
    .await?;

    Ok(Json(absences))
}
