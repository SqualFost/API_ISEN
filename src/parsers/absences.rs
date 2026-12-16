use std::sync::LazyLock;

use scraper::{Html, Selector};

use crate::models::Absence;

static ROW_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tr[role='row']").expect("valid selector"));
static CELL_SEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("td[role='gridcell']").expect("valid selector"));

/// Parses PrimeFaces table HTML from `MesAbsences.xhtml` into student absence records.
pub fn parse_absences_html(html: &str) -> Vec<Absence> {
    let doc = Html::parse_document(html);

    let mut list = Vec::new();
    for row in doc.select(&ROW_SEL) {
        let cells: Vec<String> = row
            .select(&CELL_SEL)
            .map(|c| c.text().collect::<String>().trim().to_string())
            .collect();

        let date = cells.first().cloned().unwrap_or_default();
        if date.is_empty() {
            continue;
        }

        let reason = cells.get(1).cloned().unwrap_or_default();
        let duration = cells.get(2).cloned().unwrap_or_default();
        let hours = cells.get(3).cloned().unwrap_or_default();
        let course = cells.get(4).cloned().unwrap_or_default();
        let teachers = cells
            .get(5)
            .map(|raw| {
                raw.split(" - ")
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let subject = cells.get(6).cloned().unwrap_or_default();

        list.push(Absence {
            date,
            reason,
            duration,
            hours,
            course,
            teachers,
            subject,
        });
    }

    list
}
