pub mod auth;
pub mod navigate;
pub mod schedule;
pub mod table;
pub mod xml;

pub const MENU_SELF_INFO: &[&str] = &["Mon compte", "Mes informations"];
pub const MENU_AGENDA: &[&str] = &["Planning", "Mon planning"];
pub const MENU_NOTATIONS: &[&str] = &["Scolarité", "Mes notes"];
pub const MENU_NOTATIONS_CLASS: &[&str] = &["Scolarité", "Mes notes (classe)"];
pub const MENU_ABSENCES: &[&str] = &["Scolarité", "Mes absences"];

pub fn main_menu_url(base_url: &str) -> String {
    format!("{base_url}/faces/MainMenuPage.xhtml")
}

pub fn login_url(base_url: &str) -> String {
    format!("{base_url}/login")
}

pub fn planning_url(base_url: &str) -> String {
    format!("{base_url}/faces/Planning.xhtml")
}

pub fn notations_url(base_url: &str) -> String {
    format!("{base_url}/faces/LearnerNotationListPage.xhtml")
}

pub fn notations_class_url(base_url: &str) -> String {
    format!("{base_url}/faces/ChoixDonnee.xhtml")
}

pub fn absences_url(base_url: &str) -> String {
    format!("{base_url}/faces/MesAbsences.xhtml")
}

pub fn map_reqwest_error(err: reqwest::Error) -> crate::error::ApiError {
    if err.is_timeout() {
        crate::error::ApiError::UpstreamTimeout
    } else {
        crate::error::ApiError::UpstreamError(err.to_string())
    }
}
