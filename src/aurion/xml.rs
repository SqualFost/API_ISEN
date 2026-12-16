use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::aurion::navigate::{contains_ascii_case_insensitive, is_login_page};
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
    if is_login_page(xml_body) {
        return Err(ApiError::SessionExpired);
    }

    let mut reader = Reader::from_str(xml_body);
    reader.config_mut().trim_text(false);

    let mut result = PartialResponse::default();
    let mut current_update_id: Option<String> = None;
    let mut current_buf = String::new();
    let mut saw_error_tag = false;
    let mut in_error_name = false;
    let mut in_error_msg = false;
    let mut error_name = String::new();
    let mut error_msg = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"update" => {
                    current_update_id = attr_value(e, "id");
                    current_buf.clear();
                }
                b"redirect" => {
                    result.redirect_url = attr_value(e, "url");
                }
                b"error" => {
                    saw_error_tag = true;
                }
                b"error-name" => {
                    saw_error_tag = true;
                    in_error_name = true;
                }
                b"error-message" => {
                    saw_error_tag = true;
                    in_error_msg = true;
                }
                _ => {}
            },
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"redirect" => {
                    result.redirect_url = attr_value(e, "url");
                }
                b"update" => {
                    if let Some(id) = attr_value(e, "id") {
                        result.updates.insert(id, String::new());
                    }
                }
                b"error" => {
                    saw_error_tag = true;
                }
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                if current_update_id.is_some() || in_error_name || in_error_msg {
                    let txt = e
                        .unescape()
                        .map_err(|err| ApiError::ParseError(err.to_string()))?;
                    if current_update_id.is_some() {
                        current_buf.push_str(&txt);
                    } else if in_error_name {
                        error_name.push_str(&txt);
                    } else if in_error_msg {
                        error_msg.push_str(&txt);
                    }
                }
            }
            Ok(Event::CData(ref e)) => {
                if current_update_id.is_some() || in_error_name || in_error_msg {
                    let txt = String::from_utf8_lossy(e.as_ref());
                    if current_update_id.is_some() {
                        current_buf.push_str(&txt);
                    } else if in_error_name {
                        error_name.push_str(&txt);
                    } else if in_error_msg {
                        error_msg.push_str(&txt);
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"update" => {
                    if let Some(id) = current_update_id.take() {
                        result.updates.insert(id, std::mem::take(&mut current_buf));
                    }
                }
                b"error-name" => in_error_name = false,
                b"error-message" => in_error_msg = false,
                _ => {}
            },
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
        if contains_ascii_case_insensitive(url, "login") {
            return Err(ApiError::SessionExpired);
        }
    }

    if saw_error_tag {
        let name_trimmed = error_name.trim();
        let msg_trimmed = error_msg.trim();
        if contains_ascii_case_insensitive(name_trimmed, "ViewExpiredException")
            || contains_ascii_case_insensitive(name_trimmed, "session")
            || contains_ascii_case_insensitive(msg_trimmed, "ViewExpiredException")
            || contains_ascii_case_insensitive(msg_trimmed, "session")
        {
            return Err(ApiError::SessionExpired);
        }
        return Err(ApiError::UpstreamError(format!(
            "erreur PrimeFaces AJAX: {name_trimmed} {msg_trimmed}"
        )));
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
