use std::collections::HashMap;

use chrono::{Datelike, Duration, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Paris;
use reqwest::header::{CONTENT_TYPE, COOKIE};
use scraper::{Html, Selector};

use crate::aurion::navigate::{extract_view_state, is_login_page};
use crate::aurion::xml::parse_partial_response;
use crate::aurion::{map_reqwest_error, planning_url};
use crate::error::ApiError;
use crate::state::AppState;

pub fn extract_schedule_form_id(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse("div.schedule[id]").ok()?;
    doc.select(&sel)
        .next()
        .and_then(|el| el.value().attr("id"))
        .map(str::to_string)
        .filter(|id| !id.is_empty())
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

    let default_start = Paris
        .from_local_datetime(&monday.and_hms_opt(0, 0, 0).expect("valid midnight"))
        .single()
        .map(|dt| dt.timestamp_millis().to_string())
        .unwrap_or_else(|| "0".to_string());

    let default_end = Paris
        .from_local_datetime(&sunday.and_hms_opt(23, 59, 59).expect("valid end of day"))
        .single()
        .map(|dt| dt.timestamp_millis().to_string())
        .unwrap_or_else(|| "0".to_string());

    let resolved_start = start
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(default_start);

    let resolved_end = end
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(default_end);

    (resolved_start, resolved_end)
}

fn extract_updated_view_state(updates: &HashMap<String, String>) -> Option<String> {
    updates
        .iter()
        .find(|(k, v)| k.contains("javax.faces.ViewState") && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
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
    if is_login_page(planning_html) {
        return Err(ApiError::SessionExpired);
    }

    let view_state = extract_view_state(planning_html)
        .ok_or_else(|| ApiError::ParseError("ViewState absent sur Planning.xhtml".to_string()))?;
    let form_id = extract_schedule_form_id(planning_html).ok_or_else(|| {
        ApiError::ParseError("composant div.schedule absent sur Planning.xhtml".to_string())
    })?;

    let (bound_start, bound_end) = resolve_schedule_bounds(start, end);
    let start_key = format!("{form_id}_start");
    let end_key = format!("{form_id}_end");

    let url = planning_url(&state.config.aurion_base_url);
    let resp = state
        .http_client
        .post(&url)
        .header("Faces-Request", "partial/ajax")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, format!("JSESSIONID={token}"))
        .form(&[
            ("javax.faces.partial.ajax", "true"),
            ("javax.faces.source", form_id.as_str()),
            ("javax.faces.partial.execute", form_id.as_str()),
            ("javax.faces.partial.render", form_id.as_str()),
            ("form", "form"),
            (form_id.as_str(), form_id.as_str()),
            (start_key.as_str(), bound_start.as_str()),
            (end_key.as_str(), bound_end.as_str()),
            ("javax.faces.ViewState", view_state.as_str()),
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
        .get(&form_id)
        .cloned()
        .unwrap_or_else(|| "{\"events\":[]}".to_string());

    Ok((raw_json, next_vs))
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

/// Fetches the `form:modaleDetail` HTML fragment along with any updated `javax.faces.ViewState`.
pub async fn fetch_event_modal_html_with_view_state(
    state: &AppState,
    token: &str,
    planning_html: &str,
    event_id: &str,
    view_state_override: Option<&str>,
) -> Result<(String, Option<String>), ApiError> {
    if is_login_page(planning_html) {
        return Err(ApiError::SessionExpired);
    }

    let view_state = view_state_override
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .or_else(|| extract_view_state(planning_html))
        .ok_or_else(|| ApiError::ParseError("ViewState absent sur Planning.xhtml".to_string()))?;
    let form_id = extract_schedule_form_id(planning_html).ok_or_else(|| {
        ApiError::ParseError("composant div.schedule absent sur Planning.xhtml".to_string())
    })?;

    let selected_key = format!("{form_id}_selectedEventId");
    let (parsed_execute, parsed_render) = extract_event_select_targets(planning_html);
    let execute_target = parsed_execute.unwrap_or_else(|| form_id.clone());
    let render_target = parsed_render.unwrap_or_else(|| "form:modaleDetail".to_string());
    let url = planning_url(&state.config.aurion_base_url);

    let resp = state
        .http_client
        .post(&url)
        .header("Faces-Request", "partial/ajax")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, format!("JSESSIONID={token}"))
        .form(&[
            ("javax.faces.partial.ajax", "true"),
            ("javax.faces.source", form_id.as_str()),
            ("javax.faces.partial.execute", execute_target.as_str()),
            ("javax.faces.partial.render", render_target.as_str()),
            ("form", "form"),
            ("javax.faces.behavior.event", "eventSelect"),
            ("javax.faces.partial.event", "eventSelect"),
            (selected_key.as_str(), event_id),
            ("javax.faces.ViewState", view_state.as_str()),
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
    for target_id in render_target.split_whitespace() {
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
            form_id = %form_id,
            execute_target = %execute_target,
            render_target = %render_target,
            update_keys = ?keys,
            xml_len = xml_body.len(),
            "eventSelect returned no modal HTML fragment"
        );
    }

    Ok((format!("<html><body>{fragment}</body></html>"), next_vs))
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
