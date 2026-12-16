use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::{Modify, OpenApi};

use crate::error::ErrorBody;
use crate::models::{
    Absence, Address, BacInfo, LastDiploma, LoginRequest, Notation, NotationClass, Parent,
    PersonalInformations, ScheduleEvent, ScheduleEventDetails, SessionStatus,
};
use crate::routes::HealthBody;

pub struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "ApiKeyAuth",
                SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("Token"))),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "API ISEN (WebAurion Rust)",
        version = "0.1.0",
        description = "API REST haute performance en Rust (Axum) pour l'ENT WebAurion d'ISEN Méditerranée : authentification, agenda, notes, absences et informations personnelles."
    ),
    paths(
        crate::routes::health,
        crate::routes::auth::login_handler,
        crate::routes::auth::session_handler,
        crate::routes::auth::logout_handler,
        crate::routes::agenda::agenda_handler,
        crate::routes::agenda::agenda_event_handler,
        crate::routes::notations::notations_handler,
        crate::routes::notations::notations_class_handler,
        crate::routes::absences::absences_handler,
        crate::routes::personal::personal_info_handler,
        crate::routes::personal::personal_photo_handler,
    ),
    components(
        schemas(
            HealthBody,
            ErrorBody,
            LoginRequest,
            SessionStatus,
            ScheduleEvent,
            ScheduleEventDetails,
            Notation,
            NotationClass,
            Absence,
            Address,
            BacInfo,
            LastDiploma,
            Parent,
            PersonalInformations,
        )
    ),
    modifiers(&SecurityAddon),
    tags(
        (name = "System", description = "État de santé du service"),
        (name = "Auth", description = "Authentification WebAurion et récupération du jeton de session"),
        (name = "Agenda", description = "Planning des cours et détails d'événement"),
        (name = "Notations", description = "Notes personnelles et notes de promotion"),
        (name = "Absences", description = "Historique et motifs d'absences"),
        (name = "Profile", description = "Informations personnelles complètes (état civil, adresses, contacts, bac, parents)")
    )
)]
pub struct ApiDoc;
