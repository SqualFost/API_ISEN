use api_isen::aurion::navigate::extract_sidebar_command_id;
use api_isen::aurion::schedule::extract_event_select_targets;
use api_isen::aurion::xml::parse_partial_response;
use api_isen::error::ApiError;
use api_isen::models::ScheduleEventDetails;
use api_isen::openapi::ApiDoc;
use api_isen::parsers::absences::parse_absences_html;
use api_isen::parsers::notations::{parse_notations_class_html, parse_notations_html};
use api_isen::parsers::personal::{
    detect_image_mime, extract_profile_photo_src, parse_data_uri, parse_personal_informations_html,
};
use api_isen::parsers::planning::{
    is_empty_event_details, parse_event_details_html, parse_schedule_events_json,
};
use utoipa::OpenApi;

#[test]
fn parses_primefaces_partial_response_updates_and_login_redirect() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<partial-response id="j_id1">
  <changes>
    <update id="form:sidebar"><![CDATA[<ul class="ui-menu-list"><li>Mon compte</li></ul>]]></update>
    <update id="j_id1:javax.faces.ViewState:0"><![CDATA[vs_12345]]></update>
  </changes>
</partial-response>"#;

    let partial = parse_partial_response(xml).expect("valid xml");
    assert_eq!(
        partial
            .updates
            .get("j_id1:javax.faces.ViewState:0")
            .map(String::as_str),
        Some("vs_12345")
    );
    assert!(partial
        .updates
        .get("form:sidebar")
        .expect("sidebar update")
        .contains("Mon compte"));

    let redirect_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<partial-response><redirect url="/login?expired=true"/></partial-response>"#;
    let err = parse_partial_response(redirect_xml).expect_err("should map to SessionExpired");
    assert!(matches!(err, ApiError::SessionExpired));
}

#[test]
fn parses_full_two_tab_webaurion_profile_html() {
    let html = r#"<!DOCTYPE html><html><body>
<div id="form:tabPanelPrincipalFormulaireSupport">
  <div role="tabpanel" aria-hidden="false">
    <div class="div-grille-composants">
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Titre: </span></label></div><div class="colonne2"><span>Monsieur </span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Nom: </span></label></div><div class="colonne2"><span>DUPONT</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Prénom: </span></label></div><div class="colonne2"><span>Camille</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Autres prénoms </span></label></div><div class="colonne2"><span>Jean</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Sexe: </span></label></div><div class="colonne2"><span>Masculin</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Date naissance: </span></label></div><div class="colonne2"><span>12/04/2004</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Code postal ville naissance </span></label></div><div class="colonne2"><span>83000TOULON</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Nationalité: </span></label></div><div class="colonne2"><span>Française - FR</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Pays de naissance </span></label></div><div class="colonne2"><span>FRANCE</span></div></div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Adresse personnelle </span></label></div>
        <div class="colonne2"><div class="composant-adresses"><div class="ui-datagrid"><table class="ui-datagrid-data"><tbody><tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants">
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Titre </span></label></div><div class="colonne2"><span>Monsieur</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Nom et prénom </span></label></div><div class="colonne2"><span>DUPONT Camille</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Rue (ligne 1) </span></label></div><div class="colonne2"><span>10 Rue de la Liberté</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Rue (ligne 2) </span></label></div><div class="colonne2"><span>Bâtiment B</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Rue (ligne 3) </span></label></div><div class="colonne2"><span>-</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Code postal ville </span></label></div><div class="colonne2"><span>83500LA SEYNE SUR MER</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Pays </span></label></div><div class="colonne2"><span>FRANCE</span></div></div>
          <script type="text/javascript">PrimeFaces.cw("DataGrid","w1",{id:"form:1"});</script>
        </div></div></td></tr></tbody></table></div></div></div>
      </div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Adresse de facturation </span></label></div>
        <div class="colonne2"><div class="composant-adresses"><div class="ui-datagrid"><table class="ui-datagrid-data"><tbody><tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants">
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Titre </span></label></div><div class="colonne2"><span>Monsieur</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Nom et prénom </span></label></div><div class="colonne2"><span>DUPONT Marc</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Rue (ligne 1) Adresse </span></label></div><div class="colonne2"><span>10 Rue de la Liberté</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Rue (ligne 2) Adresse </span></label></div><div class="colonne2"><span>Bâtiment B</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Code postal ville </span></label></div><div class="colonne2"><span>83500LA SEYNE SUR MER</span></div></div>
          <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Pays </span></label></div><div class="colonne2"><span>FRANCE</span></div></div>
        </div></div></td></tr></tbody></table></div></div></div>
      </div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Téléphone parents </span></label></div>
        <div class="colonne2"><div class="ui-datagrid"><table class="ui-datagrid-data"><tbody>
          <tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants"><div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Téléphone parents</span></label></div><div class="colonne2"><span>0601020304</span></div></div></div></div></td></tr>
          <tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants"><div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Téléphone parents</span></label></div><div class="colonne2"><span>0605060708</span></div></div></div></div></td></tr>
        </tbody></table></div></div>
      </div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Email parents </span></label></div>
        <div class="colonne2"><div class="ui-datagrid"><table class="ui-datagrid-data"><tbody>
          <tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants"><div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Email parents</span></label></div><div class="colonne2"><span>parent1@example.fr</span></div></div></div></div></td></tr>
          <tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants"><div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Email parents</span></label></div><div class="colonne2"><span>parent2@example.fr</span></div></div></div></div></td></tr>
        </tbody></table></div></div>
      </div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Email personnel </span></label></div>
        <div class="colonne2"><div class="ui-datagrid"><table class="ui-datagrid-data"><tbody>
          <tr class="ui-datagrid-row"><td class="ui-datagrid-column"><div class="div-composants-enfants"><div class="div-grille-composants"><div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Email personnel</span></label></div><div class="colonne2"><span>camille.dupont@example.fr</span></div></div></div></div></td></tr>
        </tbody></table></div></div>
      </div>
    </div>
  </div>
  <div role="tabpanel" aria-hidden="true">
    <div class="div-grille-composants">
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Année d'obtention du bac </span></label></div><div class="colonne2"><span>2023</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Série du BAC </span></label></div><div class="colonne2"><span>Général</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Détail autre série du BAC </span></label></div><div class="colonne2"><span>-</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Terminale générale spé 1 </span></label></div><div class="colonne2"><span>Spécialité mathématiques</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Terminale générale spé 2 </span></label></div><div class="colonne2"><span>Numérique et sciences informatiques</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Terminale générale spé abandonnée </span></label></div><div class="colonne2"><span>Physique - Chimie</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Moyenne du BAC </span></label></div><div class="colonne2"><span>14.26</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Mention du bac </span></label></div><div class="colonne2"><span>Bien</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Académie du bac </span></label></div><div class="colonne2"><span>nice</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Etablissement du Bac : </span></label></div><div class="colonne2"><span>Lycée Beaussier</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Code établissement: </span></label></div><div class="colonne2"><span>0830050D</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Type du dernier diplôme obtenu (dont prépa) </span></label></div><div class="colonne2"><span>Baccalauréat</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Etablissement dernier diplôme obtenu (dont prépa) </span></label></div><div class="colonne2"><span>Lycée Beaussier</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Code établissement dernier diplôme obtenu (dont prépa) </span></label></div><div class="colonne2"><span>0830050D</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">NOM du père </span></label></div><div class="colonne2"><span>Dupont</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Prénom du père </span></label></div><div class="colonne2"><span>Marc</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Profession du père </span></label></div><div class="colonne2"><span>CADRE INFORMATIQUE</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">NOM de la mère </span></label></div><div class="colonne2"><span>Dupont</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Prénom de la mère </span></label></div><div class="colonne2"><span>Claire</span></div></div>
      <div class="ligne"><div class="colonne1"><label><span class="ev_libelle">Profession de la mère </span></label></div><div class="colonne2"><span>RETRAITEE</span></div></div>
      <div class="ligne">
        <div class="colonne1"><label><span class="ev_libelle">Utilisation de mon image à des fins de promotion de mon école </span></label><div class="ui-tooltip">Info</div><script type="text/javascript">PrimeFaces.cw("Tooltip","w2",{id:"t1"});</script></div>
        <div class="colonne2"><span>Accepte </span><div class="div-message">ok</div></div>
      </div>
    </div>
  </div>
</div></body></html>"#;

    let info = parse_personal_informations_html(html);
    assert_eq!(info.title, "Monsieur");
    assert_eq!(info.name, "DUPONT");
    assert_eq!(info.first_name, "Camille");
    assert_eq!(info.birth_place, "83000 TOULON");
    assert_eq!(info.birth_country, "FRANCE");
    assert_eq!(
        info.personal_address.postal_code_city,
        "83500 LA SEYNE SUR MER"
    );
    assert_eq!(info.billing_address.name, "DUPONT Marc");
    assert_eq!(info.parents_phones, vec!["0601020304", "0605060708"]);
    assert_eq!(
        info.parents_emails,
        vec!["parent1@example.fr", "parent2@example.fr"]
    );
    assert_eq!(info.personal_email, "camille.dupont@example.fr");
    assert_eq!(info.bac.year, "2023");
    assert_eq!(info.bac.spe1, "Spécialité mathématiques");
    assert_eq!(info.bac.spe2, "Numérique et sciences informatiques");
    assert_eq!(info.bac.abandoned_spe, "Physique - Chimie");
    assert_eq!(info.bac.note, "14.26");
    assert_eq!(info.bac.merit, "Bien");
    assert_eq!(info.bac.academy, "nice");
    assert_eq!(info.bac.school, "Lycée Beaussier");
    assert_eq!(info.bac.school_code, "0830050D");
    assert_eq!(info.last_diploma.r#type, "Baccalauréat");
    assert_eq!(info.father.occupation, "CADRE INFORMATIQUE");
    assert_eq!(info.mother.occupation, "RETRAITEE");
    assert_eq!(info.can_isen_use_personal_image, Some(true));
}

#[test]
fn parses_notations_class_absences_and_schedule_details() {
    let notations_html = r#"<html><table><tbody>
      <tr role="row">
        <td role="gridcell">13/11/2026</td>
        <td role="gridcell">26_ISEN_ISENA4_S7_ELEC</td>
        <td role="gridcell">Partiel Élec</td>
        <td role="gridcell">11.50</td>
        <td role="gridcell"></td>
        <td role="gridcell">Bien</td>
        <td role="gridcell">DOE John, SMITH Jane</td>
      </tr>
    </tbody></table></html>"#;
    let notes = parse_notations_html(notations_html);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].teachers, vec!["DOE John", "SMITH Jane"]);
    assert_eq!(notes[0].note, "11.50");

    let class_html = r#"<html><table><tbody>
      <tr role="row">
        <td role="gridcell">26_ISEN_ISENA4_S7_ELEC</td>
        <td role="gridcell">Partiel Élec</td>
        <td role="gridcell">11.50</td>
        <td role="gridcell">12.40</td>
        <td role="gridcell">4.50</td>
        <td role="gridcell">18.00</td>
        <td role="gridcell">28</td>
      </tr>
    </tbody></table></html>"#;
    let class_notes = parse_notations_class_html(class_html);
    assert_eq!(class_notes.len(), 1);
    assert_eq!(class_notes[0].code, "26_ISEN_ISENA4_S7_ELEC");
    assert_eq!(class_notes[0].average, "12.40");
    assert_eq!(class_notes[0].min, "4.50");
    assert_eq!(class_notes[0].max, "18.00");

    let absences_html = r#"<html><table><tbody>
      <tr role="row">
        <td role="gridcell">01/12/2026</td>
        <td role="gridcell">Absence excusée</td>
        <td role="gridcell">02:00</td>
        <td role="gridcell">08:00 - 10:00</td>
        <td role="gridcell">Langues</td>
        <td role="gridcell">MARTIN Paul - ROSSI Claire</td>
        <td role="gridcell">Anglais</td>
      </tr>
    </tbody></table></html>"#;
    let absences = parse_absences_html(absences_html);
    assert_eq!(absences.len(), 1);
    assert_eq!(absences[0].teachers, vec!["MARTIN Paul", "ROSSI Claire"]);

    let events = parse_schedule_events_json(
        r#"{"events":[{"id":"10","title":"Test","start":"2026-12-03T08:00:00+0100","end":"2026-12-03T10:00:00+0100","allDay":false,"editable":false,"className":"CM"}]}"#,
    )
    .expect("valid json");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].id, "10");

    let modal_html = r#"<html><body>
      <div class="ui-grid-row"><div>Statut</div><div>PLANIFIE</div></div>
      <div class="ui-grid-row"><div>Matière</div><div>Automatique</div></div>
      <div class="ui-grid-row"><div>Type</div><div>CM</div></div>
      <div class="ui-grid-row"><div>Description</div><div>Intro</div></div>
      <div class="ui-grid-row"><div>Papier</div><div>Non</div></div>
      <table><tbody>
        <tr role="row"><td role="gridcell">Du jeudi</td><td role="gridcell">à 08:00</td></tr>
        <tr role="row"><td role="gridcell">Au jeudi</td><td role="gridcell">à 12:00</td></tr>
      </tbody></table>
      <table><tbody><tr role="row"><td role="gridcell">317</td><td role="gridcell">Salle 317</td></tr></tbody></table>
      <table><tbody><tr role="row"><td role="gridcell">DOE</td><td role="gridcell">Jane</td></tr></tbody></table>
      <table><tbody></tbody></table>
      <table><tbody><tr role="row"><td role="gridcell">ISENA4</td></tr></tbody></table>
      <table><tbody><tr role="row"><td role="gridcell">Cours Auto</td><td role="gridcell">Mod Auto</td></tr></tbody></table>
    </body></html>"#;
    let details = parse_event_details_html("10", modal_html);
    assert_eq!(details.status, "PLANIFIE");
    assert_eq!(details.is_paper, Some(false));
    assert_eq!(details.rooms, vec!["Salle 317"]);
    assert_eq!(details.teachers, vec!["DOE Jane"]);
    assert_eq!(details.groups, vec!["ISENA4"]);
    assert_eq!(details.course_name, "Cours Auto");
    assert!(!is_empty_event_details(&details));
    assert!(is_empty_event_details(&ScheduleEventDetails::default()));
}

#[test]
fn parses_scrollable_event_details_students_and_skips_empty_rows() {
    let modal_html = r#"<html><body>
      <table><tbody>
        <tr role="row"><td role="gridcell">Du jeudi</td><td role="gridcell">à 10:15</td></tr>
        <tr role="row"><td role="gridcell">Au jeudi</td><td role="gridcell">à 12:15</td></tr>
      </tbody></table>
      <div class="ui-datatable ui-datatable-scrollable">
        <div class="ui-datatable-scrollable-header"><table><thead><tr><th>Code</th><th>Salle</th></tr></thead></table></div>
        <div class="ui-datatable-scrollable-body"><table><tbody><tr role="row"><td role="gridcell">E104</td><td role="gridcell">Salle E104</td></tr></tbody></table></div>
      </div>
      <div class="ui-datatable">
        <div class="ui-datatable-header">Intervenants</div>
        <table><tbody><tr class="ui-datatable-empty-message"><td colspan="2">Aucun enregistrement</td></tr></tbody></table>
      </div>
      <div class="ui-datatable ui-datatable-scrollable">
        <div class="ui-datatable-header">Apprenants</div>
        <div class="ui-datatable-scrollable-header"><table><thead><tr><th>Nom</th><th>Prénom</th></tr></thead></table></div>
        <div class="ui-datatable-scrollable-body"><table><tbody>
          <tr data-ri="0"><td>MARTIN</td><td>Lucas</td></tr>
          <tr data-ri="1"><td>SAUTRON</td><td>Matteo</td></tr>
        </tbody></table></div>
      </div>
      <table><thead><tr><th>Groupe</th></tr></thead><tbody><tr role="row"><td role="gridcell">ISEN4 DEV</td></tr></tbody></table>
      <table><thead><tr><th>Cours</th><th>Module</th></tr></thead><tbody><tr role="row"><td role="gridcell">Microservices</td><td role="gridcell">UE1</td></tr></tbody></table>
    </body></html>"#;

    let details = parse_event_details_html("42", modal_html);
    assert_eq!(details.rooms, vec!["Salle E104"]);
    assert!(details.teachers.is_empty());
    assert_eq!(details.students, vec!["MARTIN Lucas", "SAUTRON Matteo"]);
    assert_eq!(details.groups, vec!["ISEN4 DEV"]);
    assert_eq!(details.course_name, "Microservices");
    assert_eq!(details.module, "UE1");
}

#[test]
fn generates_complete_openapi_spec() {
    let spec = ApiDoc::openapi();
    let json = serde_json::to_value(&spec).expect("valid openapi json");

    let paths = json["paths"].as_object().expect("paths object");
    for expected_path in [
        "/health",
        "/v1/token",
        "/v1/session",
        "/v1/logout",
        "/v1/agenda",
        "/v1/agenda/event/{event_id}",
        "/v1/notations",
        "/v1/notations/class",
        "/v1/absences",
        "/v1/personal-informations",
        "/v1/personal-informations/photo",
    ] {
        assert!(
            paths.contains_key(expected_path),
            "missing path {expected_path}"
        );
    }

    let schemes = json["components"]["securitySchemes"]
        .as_object()
        .expect("securitySchemes object");
    assert!(schemes.contains_key("ApiKeyAuth"));

    let schemas = json["components"]["schemas"]
        .as_object()
        .expect("schemas object");
    assert!(schemas.contains_key("PersonalInformations"));
}

#[test]
fn extracts_event_select_targets_from_planning_script() {
    let double_quoted = r#"<script>PrimeFaces.ab({s:"form:j_idt117",e:"eventSelect",f:"form",p:"form:j_idt117",u:"form:detailEvenement form:messages"});</script>"#;
    assert_eq!(
        extract_event_select_targets(double_quoted),
        (
            Some("form:j_idt117".to_string()),
            Some("form:detailEvenement form:messages".to_string())
        )
    );

    let single_quoted = r#"<script>PrimeFaces.ab({s:'form:j_idt117',e:'eventSelect',f:'form',p:'form:j_idt117',u:'form:detailEvenement form:messages'});</script>"#;
    assert_eq!(
        extract_event_select_targets(single_quoted),
        (
            Some("form:j_idt117".to_string()),
            Some("form:detailEvenement form:messages".to_string())
        )
    );
}

#[test]
fn parses_three_column_course_module_table() {
    let modal_html = r#"<html><body>
      <table><tbody><tr role="row"><td role="gridcell">lundi 30 novembre 2026 08:00</td></tr></tbody></table>
      <table><thead><tr><th>Code</th><th>Libellé</th></tr></thead><tbody><tr role="row"><td role="gridcell">317</td><td role="gridcell">Salle 317</td></tr></tbody></table>
      <table><thead><tr><th>Nom</th><th>Prénom</th></tr></thead><tbody><tr role="row"><td role="gridcell">DOE</td><td role="gridcell">Jane</td></tr></tbody></table>
      <table><thead><tr><th>Nom</th><th>Prénom</th></tr></thead><tbody><tr role="row"><td role="gridcell">MARTIN</td><td role="gridcell">Lucas</td></tr></tbody></table>
      <table><thead><tr><th>Code</th><th>Libellé</th></tr></thead><tbody><tr role="row"><td role="gridcell">G1</td><td role="gridcell">ISEN4</td></tr></tbody></table>
      <table><thead><tr><th>Code</th><th>Cours</th><th>Module</th></tr></thead><tbody><tr role="row"><td role="gridcell">AUTO4</td><td role="gridcell">Automatique</td><td role="gridcell">Systèmes Asservis</td></tr></tbody></table>
    </body></html>"#;

    let details = parse_event_details_html("99", modal_html);
    assert_eq!(details.students, vec!["MARTIN Lucas"]);
    assert_eq!(details.course_name, "Automatique");
    assert_eq!(details.module, "Systèmes Asservis");
}

#[test]
fn extracts_profile_photo_from_webaurion_variants() {
    // 1. PrimeFaces dynamiccontent.properties inside a labeled "Photo" row (ignoring header logo)
    let dynamic_html = r#"<!DOCTYPE html><html><body>
      <div class="header"><img src="/resources/images/logo-isen.png" alt="ISEN" /></div>
      <div id="form:tabPanelPrincipalFormulaireSupport">
        <div role="tabpanel">
          <div class="div-grille-composants">
            <div class="ligne">
              <div class="colonne1"><label><span class="ev_libelle">Nom :</span></label></div>
              <div class="colonne2"><span>DUPONT</span></div>
            </div>
            <div class="ligne">
              <div class="colonne1"><label><span class="ev_libelle">Photo</span></label></div>
              <div class="colonne2">
                <img id="form:j_idt99" src="/javax.faces.resource/dynamiccontent.properties.xhtml?ln=primefaces&amp;v=11.0&amp;pfdrid=abc123&amp;pfdrt=sc" alt="" />
              </div>
            </div>
          </div>
        </div>
      </div>
    </body></html>"#;
    assert_eq!(
        extract_profile_photo_src(dynamic_html).as_deref(),
        Some("/javax.faces.resource/dynamiccontent.properties.xhtml?ln=primefaces&v=11.0&pfdrid=abc123&pfdrt=sc")
    );

    // 2. Inline base64 data URI at the bottom of the second tabpanel without explicit "Photo" label
    let data_uri_html = r#"<!DOCTYPE html><html><body>
      <div role="tabpanel">
        <div class="div-grille-composants">
          <img src="/javax.faces.resource/spacer.gif" />
          <div class="composant-photo"><img src="data:image/jpeg;base64,/9j/4AAQSkZJRg==" /></div>
        </div>
      </div>
    </body></html>"#;
    assert_eq!(
        extract_profile_photo_src(data_uri_html).as_deref(),
        Some("data:image/jpeg;base64,/9j/4AAQSkZJRg==")
    );

    // 3. Only header logo and spacer -> should return None
    let no_photo_html = r#"<!DOCTYPE html><html><body>
      <div class="header"><img src="/resources/logo.png" /></div>
      <div role="tabpanel"><img src="/javax.faces.resource/ajax-loader.gif" /></div>
    </body></html>"#;
    assert_eq!(extract_profile_photo_src(no_photo_html), None);
}

#[test]
fn detects_image_mime_and_decodes_data_uri() {
    assert_eq!(
        detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0], Some("application/octet-stream")),
        Some("image/jpeg")
    );
    assert_eq!(
        detect_image_mime(b"\x89PNG\r\n\x1a\n\x00\x00", None),
        Some("image/png")
    );
    assert_eq!(
        detect_image_mime(b"<!DOCTYPE html><html>login</html>", Some("text/html")),
        None
    );

    let (mime, bytes) = parse_data_uri("data:image/jpeg;base64,/9j/4AAQ").expect("valid data uri");
    assert_eq!(mime, "image/jpeg");
    assert_eq!(bytes, vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]);
    assert!(parse_data_uri("data:text/html;base64,PGh0bWw+").is_none());
}

#[test]
fn handles_primefaces_xml_errors_and_html_login_pages() {
    let view_expired_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<partial-response>
  <error>
    <error-name>class javax.faces.application.ViewExpiredException</error-name>
    <error-message><![CDATA[viewId:/faces/Planning.xhtml - View could not be restored.]]></error-message>
  </error>
</partial-response>"#;
    let err = parse_partial_response(view_expired_xml).expect_err("ViewExpired -> SessionExpired");
    assert!(matches!(err, ApiError::SessionExpired));

    let generic_error_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<partial-response>
  <error>
    <error-name>java.lang.IllegalStateException</error-name>
    <error-message>Backend DB pool error</error-message>
  </error>
</partial-response>"#;
    let err =
        parse_partial_response(generic_error_xml).expect_err("generic error -> UpstreamError");
    assert!(matches!(err, ApiError::UpstreamError(_)));

    let login_html = r#"<!DOCTYPE html><html><body>
      <form action="/login" method="post">
        <input name="username" /><input type="password" name="password" />
      </form>
    </body></html>"#;
    let err = parse_partial_response(login_html).expect_err("HTML login -> SessionExpired");
    assert!(matches!(err, ApiError::SessionExpired));
}

#[test]
fn formats_accented_postal_codes_and_blocks_ssrf_and_cookie_injection() {
    use api_isen::parsers::personal::format_postal_code_city;
    use api_isen::routes::extract_token;
    use api_isen::routes::personal::resolve_photo_url;
    use axum::http::{HeaderMap, HeaderValue};

    assert_eq!(format_postal_code_city("88000ÉPINAL"), "88000 ÉPINAL");
    assert_eq!(format_postal_code_city("83000TOULON"), "83000 TOULON");

    let base = "https://ent.isen-mediterranee.fr";
    assert_eq!(
        resolve_photo_url(base, "/javax.faces.resource/dynamiccontent.properties.xhtml?pfdrid=1"),
        Some("https://ent.isen-mediterranee.fr/javax.faces.resource/dynamiccontent.properties.xhtml?pfdrid=1".to_string())
    );
    assert_eq!(
        resolve_photo_url(base, "photo.xhtml?id=42"),
        Some("https://ent.isen-mediterranee.fr/faces/photo.xhtml?id=42".to_string())
    );
    // Reject subdomain spoofing, SSRF internal targets, and protocol-relative URLs
    assert_eq!(
        resolve_photo_url(
            base,
            "https://ent.isen-mediterranee.fr.attacker.tld/leak.jpg"
        ),
        None
    );
    assert_eq!(
        resolve_photo_url(base, "http://169.254.169.254/latest/meta-data/"),
        None
    );
    assert_eq!(resolve_photo_url(base, "//attacker.tld/img.png"), None);

    // Token header validation
    let empty_headers = HeaderMap::new();
    assert!(matches!(
        extract_token(&empty_headers),
        Err(ApiError::MissingToken)
    ));

    let mut valid_headers = HeaderMap::new();
    valid_headers.insert(
        "Token",
        HeaderValue::from_static("9A8B7C6D5E4F.worker-node_1:0"),
    );
    assert_eq!(
        extract_token(&valid_headers).expect("valid JSESSIONID"),
        "9A8B7C6D5E4F.worker-node_1:0"
    );

    let mut injected_headers = HeaderMap::new();
    injected_headers.insert(
        "Token",
        HeaderValue::from_static("abc123; Admin=true; Path=/"),
    );
    assert!(matches!(
        extract_token(&injected_headers),
        Err(ApiError::InvalidToken)
    ));
}

#[test]
fn extracts_sidebar_command_id_from_webaurion_pages() {
    let absences_script = r#"<script>chargerSousMenu = function() {PrimeFaces.ab({s:"form:j_idt45",f:"form",p:"form:j_idt45",u:"form:sidebar",pa:arguments[0]});}</script>"#;
    assert_eq!(extract_sidebar_command_id(absences_script), "form:j_idt45");

    let main_menu_script = r#"<script>chargerSousMenu = function() {PrimeFaces.ab({s:'form:j_idt52',f:'form',p:'form:j_idt52',u:'form:sidebar'});}</script>"#;
    assert_eq!(extract_sidebar_command_id(main_menu_script), "form:j_idt52");

    assert_eq!(
        extract_sidebar_command_id("<html><body>no sidebar script</body></html>"),
        "form:j_idt52"
    );
}
