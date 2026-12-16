use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

use chrono::{Datelike, Duration, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Paris;
use reqwest::header::{CONTENT_TYPE, COOKIE};
use scraper::{Html, Selector};

use crate::aurion::navigate::{extract_view_state_from_doc, is_login_page};
use crate::aurion::xml::parse_partial_response;
use crate::aurion::{map_reqwest_error, planning_url};
use crate::error::ApiError;
use crate::state::{AppState, PlanningSession};

static SCHEDULE_DIV_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.schedule[id]").expect("valid selector"));

#[derive(Debug, Clone)]
pub struct PlanningMetadata {
    pub view_state: String,
    pub form_id: String,
    pub execute_target: String,
    pub render_target: String,
}

impl PlanningMetadata {
    pub fn into_session(self, view_state_override: Option<String>) -> PlanningSession {
        PlanningSession {
            form_id: self.form_id,
            execute_target: self.execute_target,
            render_target: self.render_target,
            view_state: view_state_override.unwrap_or(self.view_state),
            updated_at: Instant::now(),
        }
    }
}

pub fn extract_schedule_form_id(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    doc.select(&SCHEDULE_DIV_SEL)
        .next()
        .and_then(|el| el.value().attr("id"))
        .map(str::to_string)
        .filter(|id| !id.is_empty())
}

/// Parses `Planning.xhtml` once to extract `ViewState`, schedule `form_id`, and `eventSelect` targets.
pub fn extract_planning_metadata(planning_html: &str) -> Result<PlanningMetadata, ApiError> {
    if is_login_page(planning_html) {
        return Err(ApiError::SessionExpired);
    }

    let doc = Html::parse_document(planning_html);
    let view_state = extract_view_state_from_doc(&doc)
        .ok_or_else(|| ApiError::ParseError("ViewState absent sur Planning.xhtml".to_string()))?;
    let form_id = doc
        .select(&SCHEDULE_DIV_SEL)
        .next()
        .and_then(|el| el.value().attr("id"))
        .map(str::to_string)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| {
            ApiError::ParseError("composant div.schedule absent sur Planning.xhtml".to_string())
        })?;

    let (parsed_execute, parsed_render) = extract_event_select_targets(planning_html);
    let execute_target = parsed_execute.unwrap_or_else(|| form_id.clone());
    let render_target = parsed_render.unwrap_or_else(|| "form:modaleDetail".to_string());

    Ok(PlanningMetadata {
        view_state,
        form_id,
        execute_target,
        render_target,
    })
}

/// Extracts a JS object string property like `u:"form:modaleDetail"` or `u:'form:modaleDetail'`.
fn extract_js_string_prop(snippet: &str, prop: &str) -> Option<String> {
    let bytes = snippet.as_bytes();
    let prop_bytes = prop.as_bytes();
    let mut i = 0;
    while i + prop_bytes.len() < bytes.len() {
        if &bytes[i..i + prop_bytes.len()] == prop_bytes {
            let prev_ok = i == 0
                || matches!(
                    bytes[i - 1],
                    b'{' | b',' | b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\''
                );
            if prev_ok {
                let mut j = i + prop_bytes.len();
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    j += 1;
                }
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let quote = bytes[j];
                        let start = j + 1;
                        if let Some(rel_end) = snippet[start..].find(quote as char) {
                            let val = snippet[start..start + rel_end].trim();
                            if !val.is_empty() {
                                return Some(val.to_string());
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Extracts `(execute_target, render_target)` from the PrimeFaces `eventSelect` behavior
/// embedded in `Planning.xhtml` (e.g. `PrimeFaces.ab({s:"...",e:"eventSelect",p:"...",u:"..."})`).
pub fn extract_event_select_targets(html: &str) -> (Option<String>, Option<String>) {
    let mut search_from = 0;
    while let Some(pos) = html[search_from..].find("eventSelect") {
        let abs = search_from + pos;
        let win_start = abs.saturating_sub(120);
        let win_end = (abs + 420).min(html.len());
        let mut s = win_start;
        while s > 0 && !html.is_char_boundary(s) {
            s -= 1;
        }
        let mut e = win_end;
        while e < html.len() && !html.is_char_boundary(e) {
            e += 1;
        }
        let snippet = &html[s..e];
        if snippet.contains("PrimeFaces.ab") || snippet.contains("u:") || snippet.contains("u\"") {
            let p = extract_js_string_prop(snippet, "p");
            let u = extract_js_string_prop(snippet, "u");
            if p.is_some() || u.is_some() {
                return (p, u);
            }
        }
        search_from = abs + "eventSelect".len();
    }
    (None, None)
}

fn sanitize_bound_param(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.len() > 40 || !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Resolves start and end epoch millisecond strings, defaulting to the current Monday–Sunday
/// range in `Europe/Paris` (advancing Sunday to next week's Monday, matching ISEN-API behavior).
pub fn resolve_schedule_bounds(start: Option<&str>, end: Option<&str>) -> (String, String) {
    let mut now_paris = Utc::now().with_timezone(&Paris);
    if now_paris.weekday() == Weekday::Sun {
        now_paris += Duration::days(1);
    }

    let days_from_monday = i64::from(now_paris.weekday().num_days_from_monday());
    let monday = now_paris.date_naive() - Duration::days(days_from_monday);
    let sunday = monday + Duration::days(6);

    let start_local = Paris.from_local_datetime(&monday.and_hms_opt(0, 0, 0).expect("midnight"));
    let default_start = start_local
        .single()
        .or_else(|| start_local.earliest())
        .map(|dt| dt.timestamp_millis().to_string())
        .unwrap_or_else(|| "0".to_string());

    let end_local = Paris.from_local_datetime(
        &sunday
            .and_hms_milli_opt(23, 59, 59, 999)
            .expect("valid end of day"),
    );
    let default_end = end_local
        .single()
        .or_else(|| end_local.latest())
        .map(|dt| dt.timestamp_millis().to_string())
        .unwrap_or_else(|| "0".to_string());

    let resolved_start = sanitize_bound_param(start).unwrap_or(default_start);
    let resolved_end = sanitize_bound_param(end).unwrap_or(default_end);

    (resolved_start, resolved_end)
}

fn extract_updated_view_state(updates: &HashMap<String, String>) -> Option<String> {
    updates
        .iter()
        .find(|(k, v)| k.contains("javax.faces.ViewState") && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
}

/// Fetches schedule JSON using pre-extracted `PlanningMetadata` without re-parsing `Planning.xhtml`.
pub async fn fetch_schedule_json_with_metadata(
    state: &AppState,
    token: &str,
    meta: &PlanningMetadata,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<(String, Option<String>), ApiError> {
    let (bound_start, bound_end) = resolve_schedule_bounds(start, end);
    let start_key = format!("{}_start", meta.form_id);
    let end_key = format!("{}_end", meta.form_id);

    let url = planning_url(&state.config.aurion_base_url);
    let resp = state
        .http_client
        .post(&url)
        .header("Faces-Request", "partial/ajax")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, format!("JSESSIONID={token}"))
        .form(&[
            ("javax.faces.partial.ajax", "true"),
            ("javax.faces.source", meta.form_id.as_str()),
            ("javax.faces.partial.execute", meta.form_id.as_str()),
            ("javax.faces.partial.render", meta.form_id.as_str()),
            ("form", "form"),
            (meta.form_id.as_str(), meta.form_id.as_str()),
            (start_key.as_str(), bound_start.as_str()),
            (end_key.as_str(), bound_end.as_str()),
            ("javax.faces.ViewState", meta.view_state.as_str()),
        ])
        .send()
        .await
        .map_err(map_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(ApiError::UpstreamError(format!(
            "erreur HTTP {} sur Planning.xhtml",
            resp.status()
        )));
    }

    let xml_body = resp.text().await.map_err(map_reqwest_error)?;
    let partial = parse_partial_response(&xml_body)?;
    let next_vs = extract_updated_view_state(&partial.updates);
    let raw_json = partial
        .updates
        .get(&meta.form_id)
        .cloned()
        .unwrap_or_else(|| "{\"events\":[]}".to_string());

    Ok((raw_json, next_vs))
}

/// Fetches the raw PrimeFaces schedule update payload containing `{"events": [...]}` along with any
/// updated `javax.faces.ViewState` returned by PrimeFaces.
pub async fn fetch_schedule_json_with_view_state(
    state: &AppState,
    token: &str,
    planning_html: &str,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<(String, Option<String>), ApiError> {
    let meta = extract_planning_metadata(planning_html)?;
    fetch_schedule_json_with_metadata(state, token, &meta, start, end).await
}

/// Fetches the raw PrimeFaces schedule update payload containing `{"events": [...]}`.
pub async fn fetch_schedule_json(
    state: &AppState,
    token: &str,
    planning_html: &str,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<String, ApiError> {
    let (raw_json, _) =
        fetch_schedule_json_with_view_state(state, token, planning_html, start, end).await?;
    Ok(raw_json)
}

/// Fetches `form:modaleDetail` using a lightweight cached `PlanningSession` without retaining 200 KB HTML.
pub async fn fetch_event_modal_with_session(
    state: &AppState,
    token: &str,
    session: &PlanningSession,
    event_id: &str,
    view_state_override: Option<&str>,
) -> Result<(String, Option<String>), ApiError> {
    let view_state = view_state_override
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(session.view_state.as_str());

    let selected_key = format!("{}_selectedEventId", session.form_id);
    let url = planning_url(&state.config.aurion_base_url);

    let resp = state
        .http_client
        .post(&url)
        .header("Faces-Request", "partial/ajax")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, format!("JSESSIONID={token}"))
        .form(&[
            ("javax.faces.partial.ajax", "true"),
            ("javax.faces.source", session.form_id.as_str()),
            (
                "javax.faces.partial.execute",
                session.execute_target.as_str(),
            ),
            ("javax.faces.partial.render", session.render_target.as_str()),
            ("form", "form"),
            ("javax.faces.behavior.event", "eventSelect"),
            ("javax.faces.partial.event", "eventSelect"),
            (selected_key.as_str(), event_id),
            ("javax.faces.ViewState", view_state),
        ])
        .send()
        .await
        .map_err(map_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(ApiError::UpstreamError(format!(
            "erreur HTTP {} lors de la lecture de l'événement",
            resp.status()
        )));
    }

    let xml_body = resp.text().await.map_err(map_reqwest_error)?;
    let partial = parse_partial_response(&xml_body)?;
    let next_vs = extract_updated_view_state(&partial.updates);

    let mut chosen: Option<&str> = None;
    for target_id in session.render_target.split_whitespace() {
        if let Some(content) = partial.updates.get(target_id) {
            if !content.trim().is_empty()
                && (chosen.is_none() || content.len() > chosen.map_or(0, str::len))
            {
                chosen = Some(content.as_str());
            }
        }
    }
    if chosen.is_none() {
        chosen = partial
            .updates
            .get("form:modaleDetail")
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty());
    }
    if chosen.is_none() {
        chosen = partial
            .updates
            .iter()
            .filter(|(k, v)| !k.contains("javax.faces.ViewState") && v.contains('<'))
            .max_by_key(|(_, v)| v.len())
            .map(|(_, v)| v.as_str());
    }

    let fragment = chosen.unwrap_or("");
    if fragment.trim().is_empty() {
        let keys: Vec<&String> = partial.updates.keys().collect();
        tracing::warn!(
            event_id = %event_id,
            form_id = %session.form_id,
            execute_target = %session.execute_target,
            render_target = %session.render_target,
            update_keys = ?keys,
            xml_len = xml_body.len(),
            "eventSelect returned no modal HTML fragment"
        );
    }

    Ok((format!("<html><body>{fragment}</body></html>"), next_vs))
}

/// Fetches the `form:modaleDetail` HTML fragment along with any updated `javax.faces.ViewState`.
pub async fn fetch_event_modal_html_with_view_state(
    state: &AppState,
    token: &str,
    planning_html: &str,
    event_id: &str,
    view_state_override: Option<&str>,
) -> Result<(String, Option<String>), ApiError> {
    let meta = extract_planning_metadata(planning_html)?;
    let session = meta.into_session(None);
    fetch_event_modal_with_session(state, token, &session, event_id, view_state_override).await
}

/// Fetches the `form:modaleDetail` HTML fragment for a specific agenda `event_id`.
pub async fn fetch_event_modal_html(
    state: &AppState,
    token: &str,
    planning_html: &str,
    event_id: &str,
    view_state_override: Option<&str>,
) -> Result<String, ApiError> {
    let (html, _) = fetch_event_modal_html_with_view_state(
        state,
        token,
        planning_html,
        event_id,
        view_state_override,
    )
    .await?;
    Ok(html)
}
