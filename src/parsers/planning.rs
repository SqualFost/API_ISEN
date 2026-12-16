use std::sync::LazyLock;

use scraper::{Html, Selector};
use serde::Deserialize;

use crate::error::ApiError;
use crate::models::{ScheduleEvent, ScheduleEventDetails};

static GRID_ROW_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.ui-grid-row").expect("valid selector"));
static DIV_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div").expect("valid selector"));
static TH_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("th").expect("valid selector"));
static HEADER_TITLE_SEL: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse(".ui-datatable-header, .ui-panel-title, legend").expect("valid selector")
});
static TABLE_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("table").expect("valid selector"));
static TBODY_ROW_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tbody tr").expect("valid selector"));
static ROLE_ROW_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tr[role='row']").expect("valid selector"));
static GRIDCELL_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("td[role='gridcell']").expect("valid selector"));
static TD_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("td").expect("valid selector"));

#[derive(Deserialize)]
struct EventsWrapper {
    #[serde(default)]
    events: Vec<ScheduleEvent>,
}

/// Parses PrimeFaces FullCalendar update JSON (`{"events": [...]}`) safely.
pub fn parse_schedule_events_json(raw_json: &str) -> Result<Vec<ScheduleEvent>, ApiError> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<ScheduleEvent>>(trimmed)
            .map_err(|e| ApiError::ParseError(format!("JSON agenda invalide: {e}")))
    } else {
        serde_json::from_str::<EventsWrapper>(trimmed)
            .map(|w| w.events)
            .map_err(|e| ApiError::ParseError(format!("JSON agenda invalide: {e}")))
    }
}

/// Parses PrimeFaces `form:modaleDetail` HTML fragment into `ScheduleEventDetails`.
pub fn parse_event_details_html(event_id: &str, html: &str) -> ScheduleEventDetails {
    let mut details = ScheduleEventDetails {
        id: event_id.to_string(),
        ..Default::default()
    };

    let doc = Html::parse_document(html);

    for (i, row) in doc.select(&GRID_ROW_SEL).enumerate() {
        let value = row
            .select(&DIV_SEL)
            .last()
            .map(|d| d.text().collect::<String>().trim().to_string())
            .unwrap_or_default();

        match i {
            0 => details.status = value,
            1 => details.subject = value,
            2 => details.r#type = value,
            3 => details.description = value,
            4 => {
                details.is_paper = match value.to_ascii_lowercase().as_str() {
                    "oui" => Some(true),
                    "non" => Some(false),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    let tables = extract_logical_tables(&doc);

    let mut start_parts = Vec::new();
    let mut end_parts = Vec::new();

    for (logical_idx, table) in tables.into_iter().enumerate() {
        let kind = classify_table(&table.labels, logical_idx);

        for (row_idx, cells) in table.rows.into_iter().enumerate() {
            if cells.is_empty() {
                continue;
            }

            match kind {
                Some(TableKind::ScheduleTimes) => {
                    let joined = cells
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if row_idx == 0 || start_parts.is_empty() {
                        if !joined.is_empty() {
                            start_parts.push(joined);
                        }
                    } else if !joined.is_empty() {
                        end_parts.push(joined);
                    }
                }
                Some(TableKind::Rooms) => {
                    if let Some(room) = cells.get(1).or_else(|| cells.first()) {
                        if !room.is_empty() {
                            details.rooms.push(room.clone());
                        }
                    }
                }
                Some(TableKind::Teachers) => {
                    let full = format_name_pair(&cells);
                    if !full.is_empty() {
                        details.teachers.push(full);
                    }
                }
                Some(TableKind::Students) => {
                    let full = format_name_pair(&cells);
                    if !full.is_empty() {
                        details.students.push(full);
                    }
                }
                Some(TableKind::Groups) => {
                    for g in cells {
                        if !g.is_empty() {
                            details.groups.push(g);
                        }
                    }
                }
                Some(TableKind::CourseModule) => {
                    if cells.len() >= 3 {
                        if let Some(c) = cells.get(1) {
                            if !c.is_empty() {
                                details.course_name = c.clone();
                            }
                        }
                        if let Some(m) = cells.get(2) {
                            if !m.is_empty() {
                                details.module = m.clone();
                            }
                        }
                    } else {
                        if let Some(c) = cells.first() {
                            if !c.is_empty() {
                                details.course_name = c.clone();
                            }
                        }
                        if let Some(m) = cells.get(1) {
                            if !m.is_empty() {
                                details.module = m.clone();
                            }
                        }
                    }
                }
                None => {}
            }
        }
    }

    details.start = start_parts.join(" ").trim().to_string();
    details.end = end_parts.join(" ").trim().to_string();
    details
}

#[derive(Clone, Copy)]
enum TableKind {
    ScheduleTimes,
    Rooms,
    Teachers,
    Students,
    Groups,
    CourseModule,
}

struct LogicalTable {
    labels: String,
    rows: Vec<Vec<String>>,
}

fn has_ancestor_class(el: scraper::ElementRef<'_>, class_name: &str) -> bool {
    let mut cur = el.parent();
    while let Some(node) = cur {
        if let Some(parent_el) = scraper::ElementRef::wrap(node) {
            if parent_el.value().classes().any(|c| c == class_name) {
                return true;
            }
        }
        cur = node.parent();
    }
    false
}

fn datatable_header_label(table_el: scraper::ElementRef<'_>) -> String {
    let mut parts = Vec::new();
    for th in table_el.select(&TH_SEL) {
        let txt = th.text().collect::<String>().trim().to_string();
        if !txt.is_empty() {
            parts.push(txt);
        }
    }
    // Check ancestor .ui-datatable for .ui-datatable-header or .ui-panel-title / legend
    let mut cur = table_el.parent();
    while let Some(node) = cur {
        if let Some(parent_el) = scraper::ElementRef::wrap(node) {
            if parent_el
                .value()
                .classes()
                .any(|c| c == "ui-datatable" || c == "ui-panel" || c == "ui-fieldset")
            {
                for h in parent_el.select(&HEADER_TITLE_SEL) {
                    let txt = h.text().collect::<String>().trim().to_string();
                    if !txt.is_empty() {
                        parts.push(txt);
                    }
                }
                break;
            }
        }
        cur = node.parent();
    }
    parts.join(" ")
}

fn extract_logical_tables(doc: &Html) -> Vec<LogicalTable> {
    let mut result = Vec::new();
    let mut pending_scroll_labels: Option<String> = None;

    for table in doc.select(&TABLE_SEL) {
        if has_ancestor_class(table, "ui-datatable-scrollable-header") {
            let lbl = datatable_header_label(table);
            pending_scroll_labels = Some(lbl);
            continue;
        }

        let mut labels = datatable_header_label(table);
        if has_ancestor_class(table, "ui-datatable-scrollable-body") {
            if let Some(prev) = pending_scroll_labels.take() {
                if !prev.is_empty() {
                    labels = format!("{prev} {labels}").trim().to_string();
                }
            }
        } else {
            pending_scroll_labels = None;
        }

        let mut rows = Vec::new();
        let row_iter: Vec<_> = {
            let tbody_rows: Vec<_> = table.select(&TBODY_ROW_SEL).collect();
            if tbody_rows.is_empty() {
                table.select(&ROLE_ROW_SEL).collect()
            } else {
                tbody_rows
            }
        };

        for tr in row_iter {
            if tr
                .value()
                .classes()
                .any(|c| c == "ui-datatable-empty-message")
            {
                continue;
            }
            let grid_cells: Vec<String> = tr
                .select(&GRIDCELL_SEL)
                .map(|td| td.text().collect::<String>().trim().to_string())
                .collect();
            let cells = if grid_cells.is_empty() {
                tr.select(&TD_SEL)
                    .map(|td| td.text().collect::<String>().trim().to_string())
                    .collect()
            } else {
                grid_cells
            };
            if !cells.is_empty() {
                rows.push(cells);
            }
        }

        result.push(LogicalTable { labels, rows });
    }

    result
}

fn normalize_ascii_lower(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'À' | 'Á' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'ì' | 'í' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'ò' | 'ó' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

fn classify_table(labels: &str, logical_idx: usize) -> Option<TableKind> {
    let norm = normalize_ascii_lower(labels);
    if norm.contains("apprenant")
        || norm.contains("etudiant")
        || norm.contains("participant")
        || norm.contains("eleve")
    {
        return Some(TableKind::Students);
    }
    if norm.contains("intervenant")
        || norm.contains("enseignant")
        || norm.contains("professeur")
        || norm.contains("formateur")
    {
        return Some(TableKind::Teachers);
    }
    if norm.contains("salle") || norm.contains("local") || norm.contains("lieu") {
        return Some(TableKind::Rooms);
    }
    if norm.contains("groupe") || norm.contains("promo") {
        return Some(TableKind::Groups);
    }
    if norm.contains("module")
        || norm.contains("cours")
        || norm.contains("matiere")
        || norm.contains("enseignement")
    {
        return Some(TableKind::CourseModule);
    }
    if norm.contains("debut") || norm.contains("fin") || norm.contains("horaire") {
        return Some(TableKind::ScheduleTimes);
    }

    match logical_idx {
        0 => Some(TableKind::ScheduleTimes),
        1 => Some(TableKind::Rooms),
        2 => Some(TableKind::Teachers),
        3 => Some(TableKind::Students),
        4 => Some(TableKind::Groups),
        5 => Some(TableKind::CourseModule),
        _ => None,
    }
}

/// Returns `true` when the parsed modal returned no meaningful course details.
pub fn is_empty_event_details(details: &ScheduleEventDetails) -> bool {
    details.course_name.trim().is_empty()
        && details.subject.trim().is_empty()
        && details.start.trim().is_empty()
        && details.rooms.is_empty()
        && details.teachers.is_empty()
}

fn format_name_pair(cells: &[String]) -> String {
    cells
        .iter()
        .take(2)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
