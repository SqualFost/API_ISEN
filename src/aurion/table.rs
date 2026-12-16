use std::sync::LazyLock;

use reqwest::header::{CONTENT_TYPE, COOKIE};
use scraper::{Html, Selector};

use crate::aurion::map_reqwest_error;
use crate::aurion::navigate::{extract_view_state, is_login_page};
use crate::aurion::xml::parse_partial_response;
use crate::error::ApiError;
use crate::state::AppState;

static DATATABLE_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.ui-datatable[id]").expect("valid selector"));

/// Executes a PrimeFaces AJAX table/panel request using the ViewState from `current_page_html`
/// and returns the wrapped HTML table fragment.
pub async fn scrap_table(
    state: &AppState,
    token: &str,
    current_page_html: &str,
    target_url: &str,
    form_fields: &[(&str, &str)],
    preferred_update_ids: &[&str],
) -> Result<String, ApiError> {
    if is_login_page(current_page_html) {
        return Err(ApiError::SessionExpired);
    }

    let view_state = extract_view_state(current_page_html).ok_or_else(|| {
        ApiError::ParseError(format!("ViewState introuvable avant appel à {target_url}"))
    })?;

    let mut payload: Vec<(&str, &str)> = Vec::with_capacity(form_fields.len() + 1);
    payload.extend_from_slice(form_fields);
    payload.push(("javax.faces.ViewState", view_state.as_str()));

    let resp = state
        .http_client
        .post(target_url)
        .header("Faces-Request", "partial/ajax")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, format!("JSESSIONID={token}"))
        .form(&payload)
        .send()
        .await
        .map_err(map_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(ApiError::UpstreamError(format!(
            "erreur HTTP {} sur {target_url}",
            resp.status()
        )));
    }

    let xml_body = resp.text().await.map_err(map_reqwest_error)?;
    let partial = parse_partial_response(&xml_body)?;

    if let Some(fragment) = partial.first_matching_update(preferred_update_ids) {
        return Ok(wrap_fragment_as_html(fragment));
    }

    // Dynamic fallback: if the upstream PrimeFaces widget ID changed, return the first update
    // containing grid rows.
    for (id, content) in &partial.updates {
        if !id.contains("ViewState") && (content.contains("<tr") || content.contains("gridcell")) {
            return Ok(wrap_fragment_as_html(content));
        }
    }

    Ok("<html><table></table></html>".to_string())
}

fn wrap_fragment_as_html(fragment: &str) -> String {
    let trimmed = fragment.trim();
    if trimmed.starts_with("<tr") {
        format!("<html><table><tbody>{trimmed}</tbody></table></html>")
    } else if trimmed.starts_with("<tbody") {
        format!("<html><table>{trimmed}</table></html>")
    } else {
        format!("<html><body>{trimmed}</body></html>")
    }
}

/// Detects the PrimeFaces DataTable ID on pages like `ChoixDonnee.xhtml` when the hardcoded
/// `form:j_idt193` widget ID varies.
pub fn detect_datatable_id(page_html: &str, fallback_id: &str) -> String {
    let doc = Html::parse_document(page_html);
    let mut first_form_id: Option<String> = None;
    for el in doc.select(&DATATABLE_SEL) {
        if let Some(id) = el.value().attr("id") {
            if id == fallback_id {
                return id.to_string();
            }
            if first_form_id.is_none() && id.starts_with("form:") {
                first_form_id = Some(id.to_string());
            }
        }
    }
    first_form_id.unwrap_or_else(|| fallback_id.to_string())
}

pub fn notations_form_fields() -> Vec<(&'static str, &'static str)> {
    vec![
        ("javax.faces.partial.ajax", "true"),
        ("javax.faces.source", "form:dataTableFavori"),
        ("javax.faces.partial.execute", "form:dataTableFavori"),
        ("javax.faces.partial.render", "form:dataTableFavori"),
        ("form:dataTableFavori", "form:dataTableFavori"),
        ("form:dataTableFavori_sorting", "true"),
        ("form:dataTableFavori_skipChildren", "true"),
        ("form:dataTableFavori_encodeFeature", "true"),
        (
            "form:dataTableFavori_sortKey",
            "form:dataTableFavori:j_idt113",
        ),
        ("form:dataTableFavori_sortDir", "-1"),
        ("form", "form"),
    ]
}

pub fn absences_form_fields() -> Vec<(&'static str, &'static str)> {
    vec![
        ("javax.faces.partial.ajax", "true"),
        ("javax.faces.source", "form:dataTableFavori"),
        ("javax.faces.partial.execute", "form:dataTableFavori"),
        ("javax.faces.partial.render", "form:dataTableFavori"),
        ("form:dataTableFavori", "form:dataTableFavori"),
        ("form:dataTableFavori_sorting", "true"),
        ("form:dataTableFavori_skipChildren", "true"),
        ("form:dataTableFavori_encodeFeature", "true"),
        (
            "form:dataTableFavori_sortKey",
            "form:dataTableFavori:j_idt153",
        ),
        ("form:dataTableFavori_sortDir", "-1"),
        ("form", "form"),
    ]
}
