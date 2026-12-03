use scraper::{Html, Selector};
use serde::Deserialize;

use crate::error::ApiError;
use crate::models::{ScheduleEvent, ScheduleEventDetails};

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

    if let Ok(grid_row_sel) = Selector::parse("div.ui-grid-row") {
        let Ok(div_sel) = Selector::parse("div") else {
            return details;
        };

        for (i, row) in doc.select(&grid_row_sel).enumerate() {
            let value = row
                .select(&div_sel)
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
    }

    let Ok(table_sel) = Selector::parse("table") else {
        return details;
    };
    let Ok(row_sel) = Selector::parse("tr[role='row']") else {
        return details;
    };
    let Ok(cell_sel) = Selector::parse("td[role='gridcell']") else {
        return details;
    };

    let mut start_parts = Vec::new();
    let mut end_parts = Vec::new();

    for (table_idx, table) in doc.select(&table_sel).enumerate() {
        for (row_idx, tr) in table.select(&row_sel).enumerate() {
            let cells: Vec<String> = tr
                .select(&cell_sel)
                .map(|td| td.text().collect::<String>().trim().to_string())
                .collect();

            if cells.is_empty() {
                continue;
            }

            match table_idx {
                0 => {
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
                1 => {
                    if let Some(room) = cells.get(1).or_else(|| cells.first()) {
                        if !room.is_empty() {
                            details.rooms.push(room.clone());
                        }
                    }
                }
                2 => {
                    let full = format_name_pair(&cells);
                    if !full.is_empty() {
                        details.teachers.push(full);
                    }
                }
                3 => {
                    let full = format_name_pair(&cells);
                    if !full.is_empty() {
                        details.students.push(full);
                    }
                }
                4 => {
                    for g in cells {
                        if !g.is_empty() {
                            details.groups.push(g);
                        }
                    }
                }
                5 => {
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
                _ => {}
            }
        }
    }

    details.start = start_parts.join(" ").trim().to_string();
    details.end = end_parts.join(" ").trim().to_string();
    details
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
