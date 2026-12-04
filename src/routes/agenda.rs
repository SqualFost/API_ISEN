use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::schedule::{
    fetch_event_modal_html, fetch_schedule_json, fetch_schedule_json_with_view_state,
    resolve_schedule_bounds,
};
use crate::aurion::MENU_AGENDA;
use crate::error::{ApiError, ErrorBody};
use crate::models::{ScheduleEvent, ScheduleEventDetails};
use crate::parsers::planning::{
    is_empty_event_details, parse_event_details_html, parse_schedule_events_json,
};
use crate::routes::{cached_token_fetch, extract_token};
use crate::state::AppState;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AgendaQuery {
    /// Date de début (JJ/MM/AAAA, AAAA-MM-JJ ou timestamp ms)
    pub start: Option<String>,
    /// Date de fin (JJ/MM/AAAA, AAAA-MM-JJ ou timestamp ms)
    pub end: Option<String>,
    /// Force le rafraîchissement depuis WebAurion
    #[serde(default)]
    pub refresh: bool,
}

#[utoipa::path(
    get,
    path = "/v1/agenda",
    tag = "Agenda",
    security(("ApiKeyAuth" = [])),
    params(AgendaQuery),
    responses(
        (status = 200, description = "Liste des créneaux de l'emploi du temps", body = [ScheduleEvent]),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn agenda_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AgendaQuery>,
) -> Result<Json<Vec<ScheduleEvent>>, ApiError> {
    let token = extract_token(&headers)?;
    let (start, end) = resolve_schedule_bounds(query.start.as_deref(), query.end.as_deref());
    let cache_key = format!("agenda::{start}::{end}");

    let events = cached_token_fetch(&state, &token, &cache_key, query.refresh, || async {
        let planning_html = navigate_to_menu(&state, &token, MENU_AGENDA).await?;
        let raw_json = fetch_schedule_json(
            &state,
            &token,
            &planning_html,
            Some(start.as_str()),
            Some(end.as_str()),
        )
        .await?;
        parse_schedule_events_json(&raw_json)
    })
    .await?;

    Ok(Json(events))
}

#[utoipa::path(
    get,
    path = "/v1/agenda/event/{event_id}",
    tag = "Agenda",
    security(("ApiKeyAuth" = [])),
    params(
        ("event_id" = String, Path, description = "Identifiant de l'événement WebAurion"),
        AgendaQuery
    ),
    responses(
        (status = 200, description = "Détails complets du créneau (salles, enseignants, étudiants, module)", body = ScheduleEventDetails),
        (status = 400, description = "Identifiant invalide", body = ErrorBody),
        (status = 401, description = "Jeton manquant ou expiré", body = ErrorBody),
        (status = 502, description = "Erreur WebAurion", body = ErrorBody)
    )
)]
pub async fn agenda_event_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(event_id): Path<String>,
    Query(query): Query<AgendaQuery>,
) -> Result<Json<ScheduleEventDetails>, ApiError> {
    let token = extract_token(&headers)?;
    let trimmed_id = event_id.trim();
    if trimmed_id.is_empty() {
        return Err(ApiError::BadRequest(
            "identifiant d'événement manquant".to_string(),
        ));
    }
    let cache_key = format!("{token}::agenda_event::{trimmed_id}");

    if !query.refresh {
        if let Some(cached) = state.get_cached_response(&cache_key).await {
            if let Ok(parsed) = serde_json::from_value::<ScheduleEventDetails>(cached) {
                if !is_empty_event_details(&parsed) {
                    return Ok(Json(parsed));
                }
            }
        }
    }

    let lock = state.token_lock(&token).await;
    let _guard = lock.lock().await;

    if !query.refresh {
        if let Some(cached) = state.get_cached_response(&cache_key).await {
            if let Ok(parsed) = serde_json::from_value::<ScheduleEventDetails>(cached) {
                if !is_empty_event_details(&parsed) {
                    return Ok(Json(parsed));
                }
            }
        }
    }

    let fetch_result = async {
        let planning_html = navigate_to_menu(&state, &token, MENU_AGENDA).await?;
        let (start, end) = resolve_schedule_bounds(query.start.as_deref(), query.end.as_deref());
        // Prime WebAurion's LazyScheduleModel on this JSF view before selecting an event.
        let (raw_json, updated_vs) = fetch_schedule_json_with_view_state(
            &state,
            &token,
            &planning_html,
            Some(start.as_str()),
            Some(end.as_str()),
        )
        .await?;
        let modal_html = fetch_event_modal_html(
            &state,
            &token,
            &planning_html,
            trimmed_id,
            updated_vs.as_deref(),
        )
        .await?;
        let details = parse_event_details_html(trimmed_id, &modal_html);
        if is_empty_event_details(&details) {
            tracing::warn!(
                event_id = %trimmed_id,
                in_primed_schedule = raw_json.contains(trimmed_id),
                raw_json_len = raw_json.len(),
                modal_html_len = modal_html.len(),
                has_table = modal_html.contains("<table"),
                has_grid_row = modal_html.contains("ui-grid-row"),
                "parsed empty schedule event details"
            );
        }
        Ok::<ScheduleEventDetails, ApiError>(details)
    }
    .await;

    match fetch_result {
        Ok(details) => {
            if !is_empty_event_details(&details) {
                if let Ok(json_val) = serde_json::to_value(&details) {
                    state.set_cached_response(cache_key, json_val).await;
                }
            }
            Ok(Json(details))
        }
        Err(ApiError::SessionExpired) => {
            state.invalidate_token(&token).await;
            Err(ApiError::SessionExpired)
        }
        Err(err) => Err(err),
    }
}
