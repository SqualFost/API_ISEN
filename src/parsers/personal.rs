use std::sync::LazyLock;

use base64::Engine as _;
use scraper::{ElementRef, Html, Node, Selector};

use crate::models::{Address, PersonalInformations};

static TABPANEL_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div[role='tabpanel']").expect("valid selector"));
static GRID_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".div-grille-composants").expect("valid selector"));
static CHILD_GRID_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse(".div-composants-enfants .div-grille-composants").expect("valid selector")
});
static LABEL_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("label span.ev_libelle, span.ev_libelle").expect("valid selector")
});
static IMG_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("img[src]").expect("valid selector"));
static FORM_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("form[id='form'], form").expect("valid selector"));

/// Parses `TeacherPage.xhtml` once to extract both structured `PersonalInformations` and the
/// raw profile photo `src` candidate without building the HTML DOM twice.
pub fn parse_personal_informations_with_photo(
    html: &str,
) -> (PersonalInformations, Option<String>) {
    let doc = Html::parse_document(html);
    let info = parse_personal_informations_doc(&doc);
    let photo_src = extract_profile_photo_src_from_doc(&doc);
    (info, photo_src)
}

/// Parses WebAurion `TeacherPage.xhtml` (both "Informations générales" and "Complément" panels)
/// using label-driven DOM selectors rather than positional cell indices.
pub fn parse_personal_informations_html(html: &str) -> PersonalInformations {
    let doc = Html::parse_document(html);
    parse_personal_informations_doc(&doc)
}

fn parse_personal_informations_doc(doc: &Html) -> PersonalInformations {
    let mut info = PersonalInformations::default();
    let panels: Vec<ElementRef<'_>> = doc.select(&TABPANEL_SEL).collect();

    if panels.is_empty() {
        parse_grid_panel(doc.root_element(), &mut info);
        return info;
    }

    for panel in panels {
        parse_grid_panel(panel, &mut info);
    }

    info
}

fn parse_grid_panel(container: ElementRef<'_>, info: &mut PersonalInformations) {
    for grid in container.select(&GRID_SEL) {
        // Only handle top-level component grids directly (nested .div-composants-enfants grids
        // are parsed explicitly when reading compound address/contact widgets).
        if has_ancestor_with_class(grid, "div-composants-enfants") {
            continue;
        }

        for row in direct_child_rows(grid) {
            let Some((raw_label, col2)) = extract_row_parts(row) else {
                continue;
            };
            let label = normalize_label(&raw_label);
            if label.is_empty() {
                continue;
            }

            if matches_address_label(&label) {
                let addr = parse_nested_address(col2);
                match label.as_str() {
                    "adresse personnelle" => info.personal_address = addr,
                    "adresse parents" => info.parents_address = addr,
                    "adresse pour l'envoi du bulletin" | "adresse pour l'envoi des bulletins" => {
                        info.report_sending_address = addr
                    }
                    "adresse de facturation" => info.billing_address = addr,
                    _ => {}
                }
                continue;
            }

            if matches_multi_contact_label(&label) {
                let values = parse_nested_multi_values(col2);
                let joined = values.join(", ");
                match label.as_str() {
                    "telephone personnel" => {
                        info.personal_phone = joined;
                        info.personal_phones = values;
                    }
                    "telephone parents" => {
                        info.parents_phone = joined;
                        info.parents_phones = values;
                    }
                    "email pour l'envoi des bulletins" | "email pour l'envoi du bulletin" => {
                        info.report_sending_email = joined;
                        info.report_sending_emails = values;
                    }
                    "email parents" => {
                        info.parents_email = joined;
                        info.parents_emails = values;
                    }
                    "email personnel" => {
                        info.personal_email = joined;
                        info.personal_emails = values;
                    }
                    _ => {}
                }
                continue;
            }

            let val = clean_element_text(col2);
            assign_scalar_field(info, &label, val);
        }
    }
}

fn assign_scalar_field(info: &mut PersonalInformations, label: &str, val: String) {
    match label {
        // Informations générales — Identité
        "titre" => info.title = val,
        "nom" => info.name = val,
        "prenom" => info.first_name = val,
        "autres prenoms" => info.middle_names = val,
        "sexe" => info.sex = val,
        "date naissance" | "date de naissance" => info.birth_date = val,
        "code postal ville naissance" | "lieu de naissance" => {
            info.birth_place = format_postal_code_city(&val);
        }
        "nationalite" => info.nationality = val,
        "pays de naissance" => info.birth_country = val,

        // Complément — Baccalauréat
        "annee d'obtention du bac" => info.bac.year = val,
        "serie du bac" => info.bac.r#type = val,
        "detail autre serie du bac" => info.bac.other_type_detail = val,
        "terminale generale spe 1" => info.bac.spe1 = val,
        "terminale generale spe 2" => info.bac.spe2 = val,
        "terminale generale spe abandonnee" => info.bac.abandoned_spe = val,
        "moyenne du bac" => info.bac.note = val,
        "mention du bac" => info.bac.merit = val,
        "academie du bac" => info.bac.academy = val,
        "etablissement du bac" => info.bac.school = val,
        "code etablissement" => info.bac.school_code = val,

        // Complément — Dernier diplôme
        "type du dernier diplome obtenu (dont prepa)" | "type du dernier diplome obtenu" => {
            info.last_diploma.r#type = val.clone();
            info.last_certificate = val;
        }
        "etablissement dernier diplome obtenu (dont prepa)"
        | "etablissement dernier diplome obtenu" => {
            info.last_diploma.school = val;
        }
        "code etablissement dernier diplome obtenu (dont prepa)"
        | "code etablissement dernier diplome obtenu" => {
            info.last_diploma.school_code = val;
        }

        // Complément — Parents
        "nom du pere" => info.father.name = val,
        "prenom du pere" => info.father.first_name = val,
        "profession du pere" => info.father.occupation = val,
        "nom de la mere" => info.mother.name = val,
        "prenom de la mere" => info.mother.first_name = val,
        "profession de la mere" => info.mother.occupation = val,

        // Complément — Autorisations & chartes
        "utilisation de mon image a des fins de promotion de mon ecole" => {
            info.can_isen_use_personal_image = parse_permission_flag(&val);
        }
        "reglement interieur"
        | "charte reglement interieur"
        | "connaissance du reglement interieur" => {
            info.have_acknowledge_global_rules = parse_permission_flag(&val);
        }
        "charte vie etudiante" | "charte de la vie etudiante" => {
            info.have_acknowledge_student_life_charter = parse_permission_flag(&val);
        }
        _ => {}
    }
}

fn matches_address_label(label: &str) -> bool {
    matches!(
        label,
        "adresse personnelle"
            | "adresse parents"
            | "adresse pour l'envoi du bulletin"
            | "adresse pour l'envoi des bulletins"
            | "adresse de facturation"
    )
}

fn matches_multi_contact_label(label: &str) -> bool {
    matches!(
        label,
        "telephone personnel"
            | "telephone parents"
            | "email pour l'envoi des bulletins"
            | "email pour l'envoi du bulletin"
            | "email parents"
            | "email personnel"
    )
}

fn parse_nested_address(col2: ElementRef<'_>) -> Address {
    let mut addr = Address::default();

    if let Some(child_grid) = col2.select(&CHILD_GRID_SEL).next() {
        for row in direct_child_rows(child_grid) {
            let Some((raw_label, sub_col2)) = extract_row_parts(row) else {
                continue;
            };
            let label = normalize_label(&raw_label);
            let value = clean_element_text(sub_col2);
            match label.as_str() {
                "titre" => addr.title = value,
                "nom et prenom" | "nom prenom" => addr.name = value,
                "rue (ligne 1)" | "rue (ligne 1) adresse" => addr.street_address_line1 = value,
                "rue (ligne 2)" | "rue (ligne 2) adresse" => addr.street_address_line2 = value,
                "rue (ligne 3)" | "rue (ligne 3) adresse" => addr.street_address_line3 = value,
                "code postal ville" => addr.postal_code_city = format_postal_code_city(&value),
                "pays" => addr.country = value,
                _ => {}
            }
        }
    }

    addr
}

fn parse_nested_multi_values(col2: ElementRef<'_>) -> Vec<String> {
    let mut values = Vec::new();

    for child_grid in col2.select(&CHILD_GRID_SEL) {
        for row in direct_child_rows(child_grid) {
            if let Some((_, sub_col2)) = extract_row_parts(row) {
                let text = clean_element_text(sub_col2);
                if !text.is_empty() && !values.contains(&text) {
                    values.push(text);
                }
            }
        }
    }

    if values.is_empty() {
        let fallback = clean_element_text(col2);
        if !fallback.is_empty() {
            values.push(fallback);
        }
    }

    values
}

fn direct_child_rows<'a>(grid: ElementRef<'a>) -> Vec<ElementRef<'a>> {
    grid.children()
        .filter_map(ElementRef::wrap)
        .filter(|el| el.value().classes().any(|c| c == "ligne"))
        .collect()
}

fn extract_row_parts<'a>(row: ElementRef<'a>) -> Option<(String, ElementRef<'a>)> {
    let mut col1: Option<ElementRef<'a>> = None;
    let mut col2: Option<ElementRef<'a>> = None;

    for child in row.children().filter_map(ElementRef::wrap) {
        if child.value().classes().any(|c| c == "colonne1") {
            col1 = Some(child);
        } else if child.value().classes().any(|c| c == "colonne2") {
            col2 = Some(child);
        }
    }

    let col1 = col1?;
    let col2 = col2?;
    let label = col1
        .select(&LABEL_SEL)
        .next()
        .map(clean_element_text)
        .unwrap_or_else(|| clean_element_text(col1));

    Some((label, col2))
}

fn has_ancestor_with_class(el: ElementRef<'_>, class_name: &str) -> bool {
    let mut current = el.parent();
    while let Some(parent_node) = current {
        if let Some(parent_el) = ElementRef::wrap(parent_node) {
            if parent_el.value().classes().any(|c| c == class_name) {
                return true;
            }
        }
        current = parent_node.parent();
    }
    false
}

/// Extracts visible text from an element while excluding inline `<script>`,
/// `<style>`, PrimeFaces `.ui-message`, and `.ui-tooltip` nodes.
pub fn clean_element_text(el: ElementRef<'_>) -> String {
    let mut out = String::new();
    collect_visible_text(el, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_visible_text(el: ElementRef<'_>, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(txt) => {
                out.push_str(txt);
                out.push(' ');
            }
            Node::Element(elem) => {
                let tag = elem.name();
                if tag == "script" || tag == "style" {
                    continue;
                }
                let is_ignored = elem.classes().any(|c| {
                    matches!(
                        c,
                        "div-message" | "ui-message" | "ui-messages" | "ui-tooltip"
                    )
                });
                if is_ignored {
                    continue;
                }
                if let Some(child_ref) = ElementRef::wrap(child) {
                    collect_visible_text(child_ref, out);
                }
            }
            _ => {}
        }
    }
}

pub fn format_postal_code_city(raw: &str) -> String {
    let trimmed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let bytes = trimmed.as_bytes();
    if bytes.len() > 5
        && bytes[..5].iter().all(|b| b.is_ascii_digit())
        && trimmed
            .get(5..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(char::is_alphabetic)
    {
        return format!("{} {}", &trimmed[..5], &trimmed[5..]);
    }
    trimmed
}

fn parse_permission_flag(val: &str) -> Option<bool> {
    let norm = normalize_label(val);
    if norm.is_empty() || norm == "-" {
        return None;
    }
    if norm.contains("accepte")
        || norm == "oui"
        || norm == "true"
        || val.contains('☑')
        || norm == "valide"
    {
        return Some(true);
    }
    if norm.contains("refuse") || norm == "non" || norm == "false" || val.contains('☐') {
        return Some(false);
    }
    None
}

fn normalize_label(raw: &str) -> String {
    let collapsed = raw
        .trim()
        .trim_end_matches(':')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();

    let mut out = String::with_capacity(collapsed.len());
    for ch in collapsed.chars() {
        let mapped = match ch {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '’' => '\'',
            other => other,
        };
        out.push(mapped);
    }
    out.trim().trim_end_matches(':').trim().to_string()
}

/// Extracts the student's profile photo `src` (inline `data:image/...` URI or WebAurion
/// PrimeFaces dynamic/relative image URL) from `TeacherPage.xhtml`.
pub fn extract_profile_photo_src(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    extract_profile_photo_src_from_doc(&doc)
}

fn extract_profile_photo_src_from_doc(doc: &Html) -> Option<String> {
    let panels: Vec<ElementRef<'_>> = doc.select(&TABPANEL_SEL).collect();
    let search_roots: Vec<ElementRef<'_>> = if panels.is_empty() {
        vec![doc.root_element()]
    } else {
        panels
    };

    // Priority 1: A component grid row whose label explicitly mentions a photo/avatar/portrait
    // and whose value column contains a valid <img>.
    for root in &search_roots {
        for grid in root.select(&GRID_SEL) {
            if has_ancestor_with_class(grid, "div-composants-enfants") {
                continue;
            }
            for row in direct_child_rows(grid) {
                let Some((raw_label, col2)) = extract_row_parts(row) else {
                    continue;
                };
                let label = normalize_label(&raw_label);
                if label.contains("photo") || label.contains("avatar") || label.contains("portrait")
                {
                    if let Some(src) = first_candidate_img_src(col2, &IMG_SEL) {
                        return Some(src);
                    }
                }
            }
        }
    }

    // Priority 2: An <img> inside the profile tab panels that looks like a PrimeFaces dynamic
    // image, inline data URI, or carries photo/portrait/avatar metadata.
    for root in &search_roots {
        for img in root.select(&IMG_SEL) {
            if is_ignored_img(img) {
                continue;
            }
            let Some(src) = clean_img_src(img) else {
                continue;
            };
            if is_strong_photo_candidate(img, &src) {
                return Some(src);
            }
        }
    }

    // Priority 3: The last non-icon <img> inside the profile tab panels (WebAurion renders the
    // student photo at the very bottom of the personal information form).
    let mut last_panel_img: Option<String> = None;
    for root in &search_roots {
        for img in root.select(&IMG_SEL) {
            if is_ignored_img(img) {
                continue;
            }
            if let Some(src) = clean_img_src(img) {
                last_panel_img = Some(src);
            }
        }
    }
    if last_panel_img.is_some() {
        return last_panel_img;
    }

    // Priority 4: Strong photo candidate anywhere in the main form outside chrome/sidebar/header.
    let form_root = doc
        .select(&FORM_SEL)
        .next()
        .unwrap_or_else(|| doc.root_element());

    for img in form_root.select(&IMG_SEL) {
        if is_ignored_img(img) || has_chrome_ancestor(img) {
            continue;
        }
        let Some(src) = clean_img_src(img) else {
            continue;
        };
        if is_strong_photo_candidate(img, &src) {
            return Some(src);
        }
    }

    None
}

fn first_candidate_img_src(container: ElementRef<'_>, img_sel: &Selector) -> Option<String> {
    for img in container.select(img_sel) {
        if is_ignored_img(img) {
            continue;
        }
        if let Some(src) = clean_img_src(img) {
            return Some(src);
        }
    }
    None
}

fn clean_img_src(img: ElementRef<'_>) -> Option<String> {
    let src = img.value().attr("src")?.trim();
    if src.is_empty() || src == "#" {
        return None;
    }
    Some(src.to_string())
}

fn is_strong_photo_candidate(img: ElementRef<'_>, src: &str) -> bool {
    let lower_src = src.to_ascii_lowercase();
    if lower_src.starts_with("data:image/")
        || lower_src.contains("dynamiccontent.properties")
        || lower_src.contains("pfdrid=")
        || lower_src.contains("photo")
        || lower_src.contains("portrait")
        || lower_src.contains("avatar")
    {
        return true;
    }

    for attr in ["id", "class", "alt", "title"] {
        if let Some(val) = img.value().attr(attr) {
            let lower = val.to_ascii_lowercase();
            if lower.contains("photo")
                || lower.contains("portrait")
                || lower.contains("avatar")
                || lower.contains("trombi")
            {
                return true;
            }
        }
    }

    let mut current = img.parent();
    for _ in 0..4 {
        let Some(node) = current else {
            break;
        };
        if let Some(el) = ElementRef::wrap(node) {
            for attr in ["id", "class"] {
                if let Some(val) = el.value().attr(attr) {
                    let lower = val.to_ascii_lowercase();
                    if lower.contains("photo")
                        || lower.contains("portrait")
                        || lower.contains("avatar")
                        || lower.contains("trombi")
                    {
                        return true;
                    }
                }
            }
        }
        current = node.parent();
    }

    false
}

fn is_ignored_img(img: ElementRef<'_>) -> bool {
    let Some(src) = img.value().attr("src") else {
        return true;
    };
    let lower_src = src.trim().to_ascii_lowercase();
    if lower_src.is_empty() || lower_src == "#" {
        return true;
    }

    if !lower_src.starts_with("data:image/") {
        for bad in [
            "spacer",
            "ajax-loader",
            "loading",
            "loader",
            "favicon",
            "logo",
            "flag",
            ".svg",
            "icon",
        ] {
            if lower_src.contains(bad) {
                return true;
            }
        }
    }

    has_ancestor_with_class(img, "ui-tooltip") || has_ancestor_with_class(img, "div-message")
}

fn has_chrome_ancestor(el: ElementRef<'_>) -> bool {
    let mut current = el.parent();
    while let Some(node) = current {
        if let Some(parent_el) = ElementRef::wrap(node) {
            for attr in ["id", "class"] {
                if let Some(val) = parent_el.value().attr(attr) {
                    let lower = val.to_ascii_lowercase();
                    if lower.contains("sidebar")
                        || lower.contains("header")
                        || lower.contains("entete")
                        || lower.contains("banner")
                        || lower.contains("navbar")
                        || lower.contains("footer")
                    {
                        return true;
                    }
                }
            }
        }
        current = node.parent();
    }
    false
}

/// Detects the image MIME type from raw magic bytes (falling back to the HTTP Content-Type header
/// when it is an explicit `image/*` type), rejecting non-image payloads such as HTML error pages.
pub fn detect_image_mime(bytes: &[u8], content_type: Option<&str>) -> Option<&'static str> {
    if bytes.is_empty() {
        return None;
    }

    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("image/jpeg");
    }
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("image/png");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 2 && &bytes[..2] == b"BM" {
        return Some("image/bmp");
    }

    let ct = content_type?.split(';').next()?.trim().to_ascii_lowercase();
    match ct.as_str() {
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/png" => Some("image/png"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" => Some("image/bmp"),
        _ => None,
    }
}

/// Decodes a `data:image/...;base64,...` URI into `(mime_type, raw_bytes)`.
pub fn parse_data_uri(data_uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?.trim();
    if !mime.starts_with("image/") {
        return None;
    }
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact)
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some((mime.to_string(), bytes))
}
