use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::ApiError;

#[derive(Debug, Default)]
pub struct PartialResponse {
    pub updates: HashMap<String, String>,
    pub redirect_url: Option<String>,
}

impl PartialResponse {
    pub fn first_matching_update(&self, ids: &[&str]) -> Option<&str> {
        for id in ids {
            if let Some(content) = self.updates.get(*id) {
                return Some(content.as_str());
            }
        }
        None
    }
}

/// Parses a PrimeFaces `<partial-response>` XML document into update payloads
/// and optional redirect targets.
pub fn parse_partial_response(xml_body: &str) -> Result<PartialResponse, ApiError> {
    let mut reader = Reader::from_str(xml_body);
    reader.config_mut().trim_text(false);

    let mut result = PartialResponse::default();
    let mut current_update_id: Option<String> = None;
    let mut current_buf = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "update" {
                    current_update_id = attr_value(e, "id");
                    current_buf.clear();
                } else if name == "redirect" {
                    result.redirect_url = attr_value(e, "url");
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "redirect" {
                    result.redirect_url = attr_value(e, "url");
                } else if name == "update" {
                    if let Some(id) = attr_value(e, "id") {
                        result.updates.insert(id, String::new());
                    }
                }
            }
            Ok(Event::Text(ref e)) => {
                if current_update_id.is_some() {
                    let txt = e
                        .unescape()
                        .map_err(|err| ApiError::ParseError(err.to_string()))?;
                    current_buf.push_str(&txt);
                }
            }
            Ok(Event::CData(ref e)) => {
                if current_update_id.is_some() {
                    let txt = String::from_utf8_lossy(e.as_ref());
                    current_buf.push_str(&txt);
                }
            }
            Ok(Event::End(ref e)) => {
                if e.name().as_ref() == b"update" {
                    if let Some(id) = current_update_id.take() {
                        result.updates.insert(id, std::mem::take(&mut current_buf));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(ApiError::ParseError(format!(
                    "erreur XML partial-response: {err}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    if let Some(ref url) = result.redirect_url {
        if url.to_ascii_lowercase().contains("login") {
            return Err(ApiError::SessionExpired);
        }
    }

    Ok(result)
}

fn attr_value(e: &quick_xml::events::BytesStart<'_>, target: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.as_ref() == target.as_bytes() {
            if let Ok(val) = attr.unescape_value() {
                return Some(val.into_owned());
            }
        }
    }
    None
}
