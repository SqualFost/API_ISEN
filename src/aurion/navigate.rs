use std::sync::LazyLock;

use reqwest::header::{CONTENT_TYPE, COOKIE};
use scraper::{ElementRef, Html, Selector};

use crate::aurion::xml::parse_partial_response;
use crate::aurion::{absences_url, main_menu_url, map_reqwest_error, MENU_ABSENCES};
use crate::error::ApiError;
use crate::state::AppState;

static VIEW_STATE_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("input[name='javax.faces.ViewState']").expect("valid selector")
});
static ANCHOR_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a").expect("valid selector"));
static MENUITEM_TEXT_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".ui-menuitem-text").expect("valid selector"));
static SIDEBAR_ROOT_DIRECT_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div[id='form:sidebar'] > ul.ui-menu-list").expect("valid selector")
});
static SIDEBAR_ROOT_DESC_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div[id='form:sidebar'] .ui-menu-list").expect("valid selector")
});
static MENU_LIST_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("ul.ui-menu-list").expect("valid selector"));

/// Allocation-free ASCII case-insensitive substring check.
pub fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let needle_bytes = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(needle_bytes.len())
        .any(|window| window.eq_ignore_ascii_case(needle_bytes))
}

/// Extracts `javax.faces.ViewState` from an already-parsed HTML document.
pub fn extract_view_state_from_doc(doc: &Html) -> Option<String> {
    doc.select(&VIEW_STATE_SEL)
        .next()
        .and_then(|el| el.value().attr("value"))
        .map(str::to_string)
        .filter(|v| !v.is_empty())
}

/// Extracts the `javax.faces.ViewState` token from an HTML page.
pub fn extract_view_state(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    extract_view_state_from_doc(&doc)
}

/// Detects whether WebAurion redirected or rendered its login page (expired session).
pub fn is_login_page(html: &str) -> bool {
    (contains_ascii_case_insensitive(html, "name=\"username\"")
        && contains_ascii_case_insensitive(html, "name=\"password\""))
        || (contains_ascii_case_insensitive(html, "action=\"/login\"")
            && !contains_ascii_case_insensitive(html, "form:sidebar"))
}

enum SidebarStepResult {
    FoundMenuId(String),
    NeedExpandSubmenu { webscolaapp_id: String },
}

fn direct_menu_items<'a>(list_el: ElementRef<'a>) -> Vec<ElementRef<'a>> {
    list_el
        .children()
        .filter_map(ElementRef::wrap)
        .filter(|el| el.value().name() == "li")
        .collect()
}

fn extract_onclick_menuid(item_el: ElementRef<'_>) -> Option<String> {
    let onclick = item_el
        .select(&ANCHOR_SEL)
        .next()
        .and_then(|a| a.value().attr("onclick"))?;

    let marker = "'form:sidebar_menuid':'";
    let start = onclick.find(marker)? + marker.len();
    let rest = &onclick[start..];
    let end = rest.find('\'')?;
    let val = &rest[..end];
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn first_child_menu_list<'a>(li: ElementRef<'a>) -> Option<ElementRef<'a>> {
    li.children().filter_map(ElementRef::wrap).find(|el| {
        el.value().name() == "ul"
            && el
                .value()
                .classes()
                .any(|c| c == "ui-menu-child" || c == "ui-menu-list")
    })
}

fn find_sidebar_step(
    root_list: ElementRef<'_>,
    menu_path: &[&str],
    depth: usize,
    prefix: &str,
) -> Option<SidebarStepResult> {
    let target = menu_path.get(depth)?.trim();

    for (idx, li) in direct_menu_items(root_list).into_iter().enumerate() {
        let label = li
            .select(&MENUITEM_TEXT_SEL)
            .next()
            .map(|el| el.text().collect::<String>())
            .unwrap_or_default();
        if label.trim() != target {
            continue;
        }

        let next_prefix = if prefix.is_empty() {
            idx.to_string()
        } else {
            format!("{prefix}_{idx}")
        };

        if depth + 1 == menu_path.len() {
            let menu_id = extract_onclick_menuid(li).unwrap_or(next_prefix);
            return Some(SidebarStepResult::FoundMenuId(menu_id));
        }

        let classes: Vec<&str> = li.value().classes().collect();
        if classes.contains(&"enfants-entierement-charges") {
            if let Some(child_ul) = first_child_menu_list(li) {
                return find_sidebar_step(child_ul, menu_path, depth + 1, &next_prefix);
            }
        }

        if let Some(sub_id) = classes.into_iter().find(|c| c.starts_with("submenu_")) {
            return Some(SidebarStepResult::NeedExpandSubmenu {
                webscolaapp_id: sub_id.to_string(),
            });
        }
    }

    None
}

/// Extracts the dynamic PrimeFaces remote-command ID used by `chargerSousMenu`
/// (e.g. `form:j_idt45` on `MesAbsences.xhtml` or `form:j_idt52` on `MainMenuPage.xhtml`).
pub fn extract_sidebar_command_id(html: &str) -> String {
    const FALLBACK: &str = "form:j_idt52";
    let Some(pos) = html.find("chargerSousMenu") else {
        return FALLBACK.to_string();
    };
    let rest = &html[pos..];
    let Some(ab_rel) = rest.find("PrimeFaces.ab(") else {
        return FALLBACK.to_string();
    };
    let snippet = &rest[ab_rel..rest.len().min(ab_rel + 400)];
    for marker in ["s:\"", "s:'", "\"s\":\"", "'s':'", "p:\"", "p:'"] {
        if let Some(m_pos) = snippet.find(marker) {
            let quote = marker.as_bytes()[marker.len() - 1] as char;
            let val_start = m_pos + marker.len();
            if let Some(end_rel) = snippet[val_start..].find(quote) {
                let candidate = snippet[val_start..val_start + end_rel].trim();
                if !candidate.is_empty() && candidate.contains(':') {
                    return candidate.to_string();
                }
            }
        }
    }
    FALLBACK.to_string()
}

async fn resolve_sidebar_menu_id(
    state: &AppState,
    token: &str,
    host_url: &str,
    initial_html: &str,
    initial_view_state: &str,
    menu_path: &[&str],
) -> Result<(String, String), ApiError> {
    let mut current_sidebar_html = initial_html.to_string();
    let mut current_view_state = initial_view_state.to_string();
    let command_id = extract_sidebar_command_id(initial_html);
    let cookie_header = format!("JSESSIONID={token}");

    for _attempt in 0..5 {
        let step_result = {
            let doc = Html::parse_document(&current_sidebar_html);
            let root = doc
                .select(&SIDEBAR_ROOT_DIRECT_SEL)
                .next()
                .or_else(|| doc.select(&SIDEBAR_ROOT_DESC_SEL).next())
                .or_else(|| doc.select(&MENU_LIST_SEL).next())
                .ok_or_else(|| {
                    ApiError::ParseError("barre latérale WebAurion introuvable".to_string())
                })?;

            find_sidebar_step(root, menu_path, 0, "")
        };

        match step_result {
            Some(SidebarStepResult::FoundMenuId(menu_id)) => {
                return Ok((menu_id, current_view_state));
            }
            Some(SidebarStepResult::NeedExpandSubmenu { webscolaapp_id }) => {
                let resp = state
                    .http_client
                    .post(host_url)
                    .header("Faces-Request", "partial/ajax")
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .header(COOKIE, &cookie_header)
                    .form(&[
                        ("javax.faces.partial.ajax", "true"),
                        ("javax.faces.partial.execute", command_id.as_str()),
                        ("javax.faces.partial.render", "form:sidebar"),
                        ("javax.faces.source", command_id.as_str()),
                        (command_id.as_str(), command_id.as_str()),
                        ("form", "form"),
                        ("webscolaapp.Sidebar.ID_SUBMENU", webscolaapp_id.as_str()),
                        ("javax.faces.ViewState", current_view_state.as_str()),
                    ])
                    .send()
                    .await
                    .map_err(map_reqwest_error)?;

                let xml_body = resp.text().await.map_err(map_reqwest_error)?;
                let partial = parse_partial_response(&xml_body)?;

                if let Some((_, new_vs)) = partial
                    .updates
                    .iter()
                    .find(|(k, v)| k.contains("javax.faces.ViewState") && !v.trim().is_empty())
                {
                    current_view_state = new_vs.trim().to_string();
                }
                if let Some(updated_sidebar) = partial.updates.get("form:sidebar") {
                    current_sidebar_html = format!("<html><body>{updated_sidebar}</body></html>");
                } else {
                    return Err(ApiError::ParseError(
                        "mise à jour form:sidebar absente lors de l'ouverture du menu".to_string(),
                    ));
                }
            }
            None => {
                return Err(ApiError::ParseError(format!(
                    "menu WebAurion introuvable: {}",
                    menu_path.join(" > ")
                )));
            }
        }
    }

    Err(ApiError::ParseError(format!(
        "trop de niveaux de sous-menu pour {}",
        menu_path.join(" > ")
    )))
}

async fn post_sidebar_navigation(
    state: &AppState,
    token: &str,
    host_url: &str,
    view_state: &str,
    sidebar_id: &str,
) -> Result<(String, String), ApiError> {
    let cookie_header = format!("JSESSIONID={token}");

    let resp = state
        .http_client
        .post(host_url)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(COOKIE, &cookie_header)
        .form(&[
            ("javax.faces.ViewState", view_state),
            ("form:sidebar_menuid", sidebar_id),
            ("form:sidebar", "form:sidebar"),
            ("form", "form"),
        ])
        .send()
        .await
        .map_err(map_reqwest_error)?;

    let status = resp.status();
    let final_url = resp.url().to_string();
    let body = resp.text().await.map_err(map_reqwest_error)?;
    tracing::debug!(
        sidebar_id,
        %status,
        %final_url,
        body_len = body.len(),
        "sidebar navigation response"
    );

    if !status.is_success() {
        return Err(ApiError::UpstreamError(format!(
            "statut HTTP {status} lors de la navigation menu ({sidebar_id})"
        )));
    }
    if is_login_page(&body) {
        return Err(ApiError::SessionExpired);
    }
    Ok((body, final_url))
}

async fn fetch_sidebar_page(
    state: &AppState,
    token: &str,
    url: &str,
    page_label: &str,
) -> Result<(String, String), ApiError> {
    let cookie_header = format!("JSESSIONID={token}");

    let resp = state
        .http_client
        .get(url)
        .header(COOKIE, &cookie_header)
        .send()
        .await
        .map_err(map_reqwest_error)?;

    if !resp.status().is_success() {
        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(ApiError::SessionExpired);
        }
        return Err(ApiError::UpstreamError(format!(
            "statut HTTP inattendu sur {page_label}: {}",
            resp.status()
        )));
    }

    let html = resp.text().await.map_err(map_reqwest_error)?;
    if is_login_page(&html) {
        return Err(ApiError::SessionExpired);
    }
    if !contains_ascii_case_insensitive(&html, "form:sidebar") {
        return Err(ApiError::ParseError(format!(
            "barre latérale absente sur {page_label}"
        )));
    }

    let view_state = extract_view_state(&html).ok_or_else(|| {
        ApiError::ParseError(format!("javax.faces.ViewState absent sur {page_label}"))
    })?;

    Ok((html, view_state))
}

/// Fetches a lightweight WebAurion page hosting `form:sidebar` and a valid `ViewState`.
/// Prefers `MesAbsences.xhtml` (~34 KB, avoids the ~5 s cold dashboard widgets on
/// `MainMenuPage.xhtml`) and transparently falls back to `MainMenuPage.xhtml` if needed.
async fn fetch_sidebar_host(
    state: &AppState,
    token: &str,
) -> Result<(String, String, String), ApiError> {
    let light_url = absences_url(&state.config.aurion_base_url);
    match fetch_sidebar_page(state, token, &light_url, "MesAbsences").await {
        Ok((html, view_state)) => return Ok((light_url, html, view_state)),
        Err(ApiError::SessionExpired) => return Err(ApiError::SessionExpired),
        Err(err) => {
            tracing::debug!(error = %err, "lightweight sidebar host failed, falling back to MainMenuPage");
        }
    }

    let fallback_url = main_menu_url(&state.config.aurion_base_url);
    let (html, view_state) =
        fetch_sidebar_page(state, token, &fallback_url, "MainMenuPage").await?;
    Ok((fallback_url, html, view_state))
}

/// Validates whether a WebAurion `JSESSIONID` token is currently active.
/// Uses the in-memory verified-session cache first, falling back to a single
/// mutex-serialized lightweight page check on cache miss.
pub async fn verify_session(state: &AppState, token: &str) -> Result<(), ApiError> {
    if state.is_token_verified(token).await {
        return Ok(());
    }
    let lock = state.token_lock(token).await;
    let _guard = lock.lock().await;
    if state.is_token_verified(token).await {
        return Ok(());
    }
    match fetch_sidebar_host(state, token).await {
        Ok(_) => {
            state.mark_token_verified(token).await;
            Ok(())
        }
        Err(ApiError::SessionExpired) => {
            state.invalidate_token(token).await;
            Err(ApiError::SessionExpired)
        }
        Err(err) => Err(err),
    }
}

/// Navigates via WebAurion's JSF sidebar menu to the requested page and returns its HTML.
/// Caches discovered `form:sidebar_menuid` values per token so repeat navigations save
/// submenu expansion AJAX round-trips.
pub async fn navigate_to_menu(
    state: &AppState,
    token: &str,
    menu_path: &[&str],
) -> Result<String, ApiError> {
    let menu_key = menu_path.join("/");
    let (mut host_url, mut host_html, mut view_state) = fetch_sidebar_host(state, token).await?;

    if let Some(cached_id) = state.get_cached_sidebar_id(token, &menu_key).await {
        match post_sidebar_navigation(state, token, &host_url, &view_state, &cached_id).await {
            Ok((candidate_page, final_url)) => {
                let target_reached =
                    !final_url.eq_ignore_ascii_case(&host_url) || menu_path == MENU_ABSENCES;
                if target_reached && extract_view_state(&candidate_page).is_some() {
                    return Ok(candidate_page);
                }
            }
            Err(ApiError::SessionExpired) => return Err(ApiError::SessionExpired),
            Err(_) => {}
        }
        state.invalidate_sidebar_id(token, &menu_key).await;
        (host_url, host_html, view_state) = fetch_sidebar_host(state, token).await?;
    }

    let (sidebar_id, resolved_vs) =
        resolve_sidebar_menu_id(state, token, &host_url, &host_html, &view_state, menu_path)
            .await?;
    state
        .set_cached_sidebar_id(token, &menu_key, sidebar_id.clone())
        .await;

    let (page, _) =
        post_sidebar_navigation(state, token, &host_url, &resolved_vs, &sidebar_id).await?;
    Ok(page)
}
