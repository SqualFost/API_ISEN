use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatus {
    pub valid: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleEvent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub class_name: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleEventDetails {
    pub id: String,
    pub start: String,
    pub end: String,
    pub status: String,
    pub subject: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub description: String,
    pub is_paper: Option<bool>,
    pub rooms: Vec<String>,
    pub teachers: Vec<String>,
    pub students: Vec<String>,
    pub groups: Vec<String>,
    pub course_name: String,
    pub module: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Notation {
    pub date: String,
    pub code: String,
    pub name: String,
    pub note: String,
    pub absence_reason: String,
    pub comments: String,
    pub teachers: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotationClass {
    pub code: String,
    pub name: String,
    pub note_personal: String,
    pub average: String,
    pub min: String,
    pub max: String,
    pub note_average: String,
    pub note_min: String,
    pub note_max: String,
    pub presence: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Absence {
    pub date: String,
    pub reason: String,
    pub duration: String,
    pub hours: String,
    pub course: String,
    pub teachers: Vec<String>,
    pub subject: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    pub title: String,
    pub name: String,
    pub street_address_line1: String,
    pub street_address_line2: String,
    pub street_address_line3: String,
    pub postal_code_city: String,
    pub country: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BacInfo {
    pub year: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub other_type_detail: String,
    pub spe1: String,
    pub spe2: String,
    pub abandoned_spe: String,
    pub note: String,
    pub merit: String,
    pub academy: String,
    pub school: String,
    pub school_code: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LastDiploma {
    #[serde(rename = "type")]
    pub r#type: String,
    pub school: String,
    pub school_code: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Parent {
    pub name: String,
    pub first_name: String,
    pub occupation: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalInformations {
    pub title: String,
    pub name: String,
    pub first_name: String,
    pub middle_names: String,
    pub sex: String,
    pub birth_date: String,
    pub birth_place: String,
    pub nationality: String,
    pub birth_country: String,
    pub personal_address: Address,
    pub parents_address: Address,
    pub report_sending_address: Address,
    pub billing_address: Address,
    pub personal_phone: String,
    pub parents_phone: String,
    pub report_sending_email: String,
    pub parents_email: String,
    pub personal_email: String,
    pub personal_phones: Vec<String>,
    pub parents_phones: Vec<String>,
    pub report_sending_emails: Vec<String>,
    pub parents_emails: Vec<String>,
    pub personal_emails: Vec<String>,
    pub last_certificate: String,
    pub last_diploma: LastDiploma,
    pub bac: BacInfo,
    pub father: Parent,
    pub mother: Parent,
    pub have_acknowledge_global_rules: Option<bool>,
    pub have_acknowledge_student_life_charter: Option<bool>,
    pub can_isen_use_personal_image: Option<bool>,
    /// Photo de profil de l'étudiant encodée en data URI (`data:image/...;base64,...`)
    pub photo: Option<String>,
}
