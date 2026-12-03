use scraper::{Html, Selector};

use crate::models::{Notation, NotationClass};

/// Parses PrimeFaces table HTML from `LearnerNotationListPage.xhtml` into student grades.
pub fn parse_notations_html(html: &str) -> Vec<Notation> {
    let doc = Html::parse_document(html);
    let Ok(row_sel) = Selector::parse("tr[role='row']") else {
        return Vec::new();
    };
    let Ok(cell_sel) = Selector::parse("td[role='gridcell']") else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for row in doc.select(&row_sel) {
        let cells: Vec<String> = row
            .select(&cell_sel)
            .map(|c| c.text().collect::<String>().trim().to_string())
            .collect();

        if cells.is_empty() {
            continue;
        }

        let date = cells.first().cloned().unwrap_or_default();
        let code = cells.get(1).cloned().unwrap_or_default();
        let name = cells.get(2).cloned().unwrap_or_default();
        let note = cells.get(3).cloned().unwrap_or_default();
        let absence_reason = cells.get(4).cloned().unwrap_or_default();
        let comments = cells.get(5).cloned().unwrap_or_default();
        let teachers = cells
            .get(6)
            .map(|raw| {
                raw.split(", ")
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        if date.is_empty() && code.is_empty() && name.is_empty() {
            continue;
        }

        list.push(Notation {
            date,
            code,
            name,
            note,
            absence_reason,
            comments,
            teachers,
        });
    }

    list
}

/// Parses PrimeFaces table HTML from `ChoixDonnee.xhtml` into class statistics per evaluation.
/// Note: WebAurion puts `code` in col 0 and `name` in col 1, so we emit clean `code`/`name`
/// plus both `average`/`min`/`max` and `noteAverage`/`noteMin`/`noteMax` for compatibility.
pub fn parse_notations_class_html(html: &str) -> Vec<NotationClass> {
    let doc = Html::parse_document(html);
    let Ok(row_sel) = Selector::parse("tr[role='row']") else {
        return Vec::new();
    };
    let Ok(cell_sel) = Selector::parse("td[role='gridcell']") else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for row in doc.select(&row_sel) {
        let cells: Vec<String> = row
            .select(&cell_sel)
            .map(|c| c.text().collect::<String>().trim().to_string())
            .collect();

        if cells.is_empty() {
            continue;
        }

        let code = cells.first().cloned().unwrap_or_default();
        let name = cells.get(1).cloned().unwrap_or_default();
        let note_personal = cells.get(2).cloned().unwrap_or_default();
        let note_average = cells.get(3).cloned().unwrap_or_default();
        let note_min = cells.get(4).cloned().unwrap_or_default();
        let note_max = cells.get(5).cloned().unwrap_or_default();
        let presence = cells.get(6).cloned().unwrap_or_default();

        if name.is_empty() && code.is_empty() {
            continue;
        }

        list.push(NotationClass {
            code,
            name,
            note_personal,
            average: note_average.clone(),
            min: note_min.clone(),
            max: note_max.clone(),
            note_average,
            note_min,
            note_max,
            presence,
        });
    }

    list
}
