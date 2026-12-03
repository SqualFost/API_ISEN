use scraper::{ElementRef, Html, Node, Selector};

use crate::models::{Address, PersonalInformations};

/// Parses WebAurion `TeacherPage.xhtml` (both "Informations générales" and "Complément" panels)
/// using label-driven DOM selectors rather than positional cell indices.
pub fn parse_personal_informations_html(html: &str) -> PersonalInformations {
    let doc = Html::parse_document(html);
    let mut info = PersonalInformations::default();

    let tabpanel_sel = Selector::parse("div[role='tabpanel']").expect("valid selector");
    let panels: Vec<ElementRef<'_>> = doc.select(&tabpanel_sel).collect();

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
    let Ok(grid_sel) = Selector::parse(".div-grille-composants") else {
        return;
    };

    for grid in container.select(&grid_sel) {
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
                    "adresse pour l'envoi du bulletin"
                    | "adresse pour l'envoi des bulletins" => info.report_sending_address = addr,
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
    let Ok(child_grid_sel) = Selector::parse(".div-composants-enfants .div-grille-composants")
    else {
        return addr;
    };

    if let Some(child_grid) = col2.select(&child_grid_sel).next() {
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
    let Ok(child_grid_sel) = Selector::parse(".div-composants-enfants .div-grille-composants")
    else {
        return values;
    };

    for child_grid in col2.select(&child_grid_sel) {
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
    let label_sel = Selector::parse("label span.ev_libelle, span.ev_libelle").ok()?;
    let label = col1
        .select(&label_sel)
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
    collect_visible_text(el.id(), el, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_visible_text(_root_id: ego_tree::NodeId, el: ElementRef<'_>, out: &mut String) {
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
                    collect_visible_text(_root_id, child_ref, out);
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
        && bytes[5].is_ascii_alphabetic()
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
