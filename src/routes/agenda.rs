use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use chrono::DateTime;
use serde::Deserialize;

use crate::aurion::navigate::navigate_to_menu;
use crate::aurion::schedule::{
    extract_planning_metadata, fetch_event_modal_with_session, fetch_schedule_json_with_metadata,
    resolve_schedule_bounds, PlanningMetadata,
};
use crate::aurion::MENU_AGENDA;
use crate::error::{ApiError, ErrorBody};
use crate::models::{ScheduleEvent, ScheduleEventDetails};
use crate::parsers::planning::{
    is_empty_event_details, parse_event_details_html, parse_schedule_events_json,
};
use crate::routes::{cached_token_fetch, extract_token};
use crate::state::{AppState, EventFingerprint};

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

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AgendaEventQuery {
    /// Date de début de la semaine (timestamp ms)
    pub start: Option<String>,
    /// Date de fin de la semaine (timestamp ms)
    pub end: Option<String>,
    /// Force le rafraîchissement depuis WebAurion
    #[serde(default)]
    pub refresh: bool,
    /// Début exact du créneau pour ré-identifier un ID éphémère WebAurion
    #[serde(alias = "eventStart")]
    pub event_start: Option<String>,
    /// Fin exacte du créneau pour ré-identifier un ID éphémère WebAurion
    #[serde(alias = "eventEnd")]
    pub event_end: Option<String>,
    /// Titre du créneau pour ré-identifier un ID éphémère WebAurion
    pub title: Option<String>,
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
        // Fast path: reuse an active PlanningSession to query another week directly
        // without re-navigating through the JSF sidebar.
        if !query.refresh {
            if let Some(session) = state.get_planning_session(&token).await {
                let meta = PlanningMetadata {
                    view_state: session.view_state,
                    form_id: session.form_id,
                    execute_target: session.execute_target,
                    render_target: session.render_target,
                };
                match fetch_schedule_json_with_metadata(
                    &state,
                    &token,
                    &meta,
                    Some(start.as_str()),
                    Some(end.as_str()),
                )
                .await
                {
                    Ok((raw_json, updated_vs)) => {
                        if let Ok(parsed_events) = parse_schedule_events_json(&raw_json) {
                            state
                                .set_planning_session(&token, meta.into_session(updated_vs))
                                .await;
                            state.set_event_fingerprints(&token, &parsed_events).await;
                            return Ok(parsed_events);
                        }
                    }
                    Err(ApiError::SessionExpired) => return Err(ApiError::SessionExpired),
                    Err(err) => {
                        tracing::debug!(error = %err, "planning session fast path failed, re-navigating");
                    }
                }
                state.clear_planning_session(&token).await;
            }
        }

        let planning_html = navigate_to_menu(&state, &token, MENU_AGENDA).await?;
        let meta = extract_planning_metadata(&planning_html)?;
        let (raw_json, updated_vs) = fetch_schedule_json_with_metadata(
            &state,
            &token,
            &meta,
            Some(start.as_str()),
            Some(end.as_str()),
        )
        .await?;
        let parsed_events = parse_schedule_events_json(&raw_json)?;
        state
            .set_planning_session(&token, meta.into_session(updated_vs))
            .await;
        state.set_event_fingerprints(&token, &parsed_events).await;
        Ok(parsed_events)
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
        AgendaEventQuery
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
    Query(query): Query<AgendaEventQuery>,
) -> Result<Json<ScheduleEventDetails>, ApiError> {
    let token = extract_token(&headers)?;
    let trimmed_id = event_id.trim();
    if trimmed_id.is_empty() {
        return Err(ApiError::BadRequest(
            "identifiant d'événement manquant".to_string(),
        ));
    }
    if trimmed_id.len() > 128 {
        return Err(ApiError::BadRequest(
            "identifiant d'événement invalide".to_string(),
        ));
    }
    let cache_key = format!("{token}::agenda_event::{trimmed_id}");

    if !query.refresh {
        if let Some(cached) = state.get_cached_response(&cache_key).await {
            if let Ok(parsed) = ScheduleEventDetails::deserialize(&*cached) {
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
            if let Ok(parsed) = ScheduleEventDetails::deserialize(&*cached) {
                if !is_empty_event_details(&parsed) {
                    return Ok(Json(parsed));
                }
            }
        }
    }

    let fetch_result = async {
        // Fast path: reuse active lightweight PlanningSession where trimmed_id is valid.
        if !query.refresh {
            if let Some(session) = state.get_planning_session(&token).await {
                if let Ok((modal_html, next_vs)) =
                    fetch_event_modal_with_session(&state, &token, &session, trimmed_id, None).await
                {
                    if let Some(vs) = next_vs {
                        state.update_planning_view_state(&token, vs).await;
                    }
                    let details = parse_event_details_html(trimmed_id, &modal_html);
                    if !is_empty_event_details(&details) {
                        return Ok::<ScheduleEventDetails, ApiError>(details);
                    }
                }
            }
        }

        // Recovery path: navigate to Planning, prime schedule, resolve fresh ephemeral UUID.
        let planning_html = navigate_to_menu(&state, &token, MENU_AGENDA).await?;
        let meta = extract_planning_metadata(&planning_html)?;
        let (start, end) = resolve_schedule_bounds(query.start.as_deref(), query.end.as_deref());
        let (raw_json, updated_vs) = fetch_schedule_json_with_metadata(
            &state,
            &token,
            &meta,
            Some(start.as_str()),
            Some(end.as_str()),
        )
        .await?;

        let fresh_events = parse_schedule_events_json(&raw_json).unwrap_or_default();
        if !fresh_events.is_empty() {
            state.set_event_fingerprints(&token, &fresh_events).await;
        }
        let session = meta.into_session(updated_vs.clone());
        state.set_planning_session(&token, session.clone()).await;

        let stored_fp = state.get_event_fingerprint(&token, trimmed_id).await;
        let query_fp = match (query.event_start.as_deref(), query.event_end.as_deref()) {
            (Some(s), Some(e)) => Some(EventFingerprint {
                start: s.trim().to_string(),
                end: e.trim().to_string(),
                title: query.title.clone().unwrap_or_default(),
            }),
            _ => None,
        };
        let target_id = resolve_target_event_id(
            trimmed_id,
            &fresh_events,
            query_fp.as_ref().or(stored_fp.as_ref()),
        );

        let (modal_html, next_vs) = fetch_event_modal_with_session(
            &state,
            &token,
            &session,
            target_id.as_str(),
            updated_vs.as_deref(),
        )
        .await?;
        if let Some(vs) = next_vs {
            state.update_planning_view_state(&token, vs).await;
        }

        let mut details = parse_event_details_html(trimmed_id, &modal_html);
        details.id = trimmed_id.to_string();
        if is_empty_event_details(&details) {
            tracing::warn!(
                event_id = %trimmed_id,
                resolved_id = %target_id,
                in_primed_schedule = raw_json.contains(&target_id),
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
            state.mark_token_verified(&token).await;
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

fn parse_timestamp_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(ms) = trimmed.parse::<i64>() {
        return Some(ms);
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%z") {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M%z") {
        return Some(dt.timestamp_millis());
    }
    None
}

fn timestamps_match(a: &str, b: &str) -> bool {
    if a.trim() == b.trim() {
        return true;
    }
    match (parse_timestamp_ms(a), parse_timestamp_ms(b)) {
        (Some(ma), Some(mb)) => (ma - mb).abs() < 60_000,
        _ => {
            let pa: String = a.trim().chars().take(16).collect();
            let pb: String = b.trim().chars().take(16).collect();
            !pa.is_empty() && pa == pb
        }
    }
}

fn resolve_target_event_id(
    requested_id: &str,
    fresh_events: &[ScheduleEvent],
    fp: Option<&EventFingerprint>,
) -> String {
    if fresh_events.iter().any(|e| e.id == requested_id) {
        return requested_id.to_string();
    }
    if let Some(fp) = fp {
        let norm_title = fp.title.trim();
        if !norm_title.is_empty() {
            if let Some(found) = fresh_events.iter().find(|e| {
                timestamps_match(&e.start, &fp.start)
                    && timestamps_match(&e.end, &fp.end)
                    && e.title.trim() == norm_title
            }) {
                return found.id.clone();
            }
        }
        if let Some(found) = fresh_events
            .iter()
            .find(|e| timestamps_match(&e.start, &fp.start) && timestamps_match(&e.end, &fp.end))
        {
            return found.id.clone();
        }
    }
    requested_id.to_string()
}
