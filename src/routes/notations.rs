use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::table::{detect_datatable_id, notations_form_fields, scrap_table};
use crate::aurion::{notations_class_url, notations_url, MENU_NOTATIONS, MENU_NOTATIONS_CLASS};
use crate::error::{ApiError, ErrorBody};
use crate::models::{Notation, NotationClass};
use crate::parsers::notations::{parse_notations_class_html, parse_notations_html};
use crate::routes::{cached_token_fetch, extract_token, RefreshQuery};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/v1/notations",
    tag = "Notations",
    security(("ApiKeyAuth" = [])),
    params(RefreshQuery),
    responses(
        (status = 200, description = "Liste des notes individuelles de l'étudiant", body = [Notation]),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn notations_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Json<Vec<Notation>>, ApiError> {
    let token = extract_token(&headers)?;
    let url = notations_url(&state.config.aurion_base_url);

    let notations = cached_token_fetch(&state, &token, "notations", query.refresh, || async {
        let page_html = navigate_to_menu(&state, &token, MENU_NOTATIONS).await?;
        let fields = notations_form_fields();
        let table_html = scrap_table(
            &state,
            &token,
            &page_html,
            &url,
            &fields,
            &["form:dataTableFavori"],
        )
        .await?;
        Ok(parse_notations_html(&table_html))
    })
    .await?;

    Ok(Json(notations))
}

#[utoipa::path(
    get,
    path = "/v1/notations/class",
    tag = "Notations",
    security(("ApiKeyAuth" = [])),
    params(RefreshQuery),
    responses(
        (status = 200, description = "Statistiques de promotion (moyenne, min, max, présence)", body = [NotationClass]),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn notations_class_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RefreshQuery>,
) -> Result<Json<Vec<NotationClass>>, ApiError> {
    let token = extract_token(&headers)?;
    let url = notations_class_url(&state.config.aurion_base_url);

    let class_notations =
        cached_token_fetch(&state, &token, "notations_class", query.refresh, || async {
            let page_html = navigate_to_menu(&state, &token, MENU_NOTATIONS_CLASS).await?;
            let table_id = detect_datatable_id(&page_html, "form:j_idt193");
            let sort_key = format!("{table_id}:j_idt113");
            let first_key = format!("{table_id}_first");
            let rows_key = format!("{table_id}_rows");
            let pag_key = format!("{table_id}_pagination");
            let skip_key = format!("{table_id}_skipChildren");
            let enc_key = format!("{table_id}_encodeFeature");
            let key_key = format!("{table_id}_sortKey");
            let dir_key = format!("{table_id}_sortDir");

            let fields = [
                ("javax.faces.partial.ajax", "true"),
                ("javax.faces.source", table_id.as_str()),
                ("javax.faces.partial.execute", table_id.as_str()),
                ("javax.faces.partial.render", table_id.as_str()),
                (table_id.as_str(), table_id.as_str()),
                (pag_key.as_str(), "true"),
                (skip_key.as_str(), "true"),
                (enc_key.as_str(), "true"),
                (key_key.as_str(), sort_key.as_str()),
                (dir_key.as_str(), "-1"),
                (first_key.as_str(), "0"),
                (rows_key.as_str(), "200"),
                ("form", "form"),
            ];

            let table_html = scrap_table(
                &state,
                &token,
                &page_html,
                &url,
                &fields,
                &[table_id.as_str(), "form:j_idt193"],
            )
            .await?;
            Ok(parse_notations_class_html(&table_html))
        })
        .await?;

    Ok(Json(class_notations))
}
