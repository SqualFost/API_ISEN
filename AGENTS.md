# AGENTS.md — Guide pour les agents IA

Ce fichier décrit les conventions, l'architecture et les invariants à respecter avant de modifier le dépôt **API_ISEN** (API REST Rust/Axum qui scrape l'ENT WebAurion de l'ISEN Méditerranée, consommée directement par le navigateur depuis l'ENT Next.js).

## 1. Architecture & invariants critiques

- **Proxy de scraping sans état persistant** : l'API ne possède ni base de données ni stockage disque. Tout l'état vit en mémoire dans `AppState` (`src/state.rs`) : verrous par jeton, cache du menu sidebar, cache de réponses TTL, sessions Planning, empreintes d'événements, sessions vérifiées et compteurs de rate-limit. Un redémarrage doit toujours être sans conséquence.
- **Sécurité & identifiants** : le mot de passe ne transite que par `POST /v1/token` vers WebAurion (`src/aurion/auth.rs`) ; ne **jamais** le logger, le mettre en cache ni le renvoyer. Le seul secret manipulé ensuite est le `JSESSIONID`, transmis par le client dans l'en-tête `Token` et validé par `extract_token` / `is_valid_token_format` (charset `[A-Za-z0-9._:-]`, ≤ 256 caractères, anti-injection de cookie). Toute URL dérivée du HTML WebAurion (ex. photo) doit passer par une validation same-origin type `resolve_photo_url` (anti-SSRF / exfiltration de cookie).
- **Sérialisation par jeton obligatoire** : WebAurion (JSF/PrimeFaces) casse si deux requêtes partagent un `javax.faces.ViewState` en parallèle. Toute lecture qui navigue dans WebAurion doit passer par `cached_token_fetch` (`src/routes/mod.rs`), qui prend `state.token_lock(token)`, gère le cache (`?refresh=true` pour le contourner), marque la session vérifiée et invalide tout sur `ApiError::SessionExpired`.
- **Caches mémoire bornés** : chaque `HashMap` de `AppState` a un plafond (`MAX_*`) et une purge par expiration (`enforce_cached_map_cap`). Toute nouvelle structure en mémoire doit être bornée **et** nettoyée dans `invalidate_token` (appelé par `/v1/logout` et à l'expiration de session).
- **Erreurs normalisées** : tous les handlers renvoient `Result<_, ApiError>` (`src/error.rs`). Les détails internes (`UpstreamError`, `ParseError`) sont loggés via `tracing` mais **jamais** exposés au client, qui reçoit `{ "error": "<message FR>" }` avec le statut adéquat (401 / 429 / 502 / 504…).
- **Contrat JSON stable** : l'ENT dépend du format des réponses. Champs en `camelCase` (`#[serde(rename_all = "camelCase")]`), tableaux jamais `null` (toujours `[]`), `#[serde(default)]` sur les champs optionnels. Tout changement de payload est un changement cassant côté front (`src/types/isen.ts` de l'ENT).

## 2. Cartographie rapide du code

| Dossier / Fichier | Rôle |
| --- | --- |
| `src/main.rs` | Point d'entrée : `tracing`, `AppConfig::from_env()`, `AppState::new`, `build_router`, arrêt gracieux. |
| `src/lib.rs` | Expose les modules publics (utilisés par `tests/`). |
| `src/state.rs` | `AppConfig` (variables d'env), `AppState` (clients HTTP `http_client` / `login_client` / `photo_client`, caches bornés, rate-limit login `15 req / 300 s` par IP). |
| `src/error.rs` | `ApiError` (messages FR) + mapping `IntoResponse` → `ErrorBody`. |
| `src/models.rs` | Structs `Serialize`/`Deserialize`/`ToSchema` des payloads (`ScheduleEvent`, `Notation`, `Absence`, `PersonalInformations`…). |
| `src/openapi.rs` | `ApiDoc` utoipa + schéma de sécurité `ApiKeyAuth` (en-tête `Token`). |
| `src/routes/mod.rs` | `build_router` (CORS, Swagger, routes), `extract_token`, `cached_token_fetch`, `RefreshQuery`, `/health`. Garder les handlers fins. |
| `src/routes/{auth,agenda,notations,absences,personal}.rs` | Handlers HTTP annotés `#[utoipa::path]` : orchestration navigation → scraping → parsing → cache. |
| `src/aurion/mod.rs` | URLs WebAurion (`*_url`), chemins de menu (`MENU_*`), `map_reqwest_error`. |
| `src/aurion/auth.rs` | Login WebAurion et extraction du `JSESSIONID`. |
| `src/aurion/navigate.rs` | Navigation sidebar PrimeFaces (`navigate_to_menu`), `ViewState`, détection page de login, `verify_session`. |
| `src/aurion/schedule.rs` | Métadonnées Planning (form id, cibles `eventSelect`), récupération JSON du `LazyScheduleModel` et modales d'événement. |
| `src/aurion/table.rs` | Pagination / scraping des `p-datatable` (`scrap_table`, `*_form_fields`). |
| `src/aurion/xml.rs` | Parsing des `partial-response` PrimeFaces (`parse_partial_response`). |
| `src/parsers/*.rs` | Parsers **purs** HTML/JSON → modèles (`scraper`), sans I/O ni état. |
| `tests/parsers_test.rs` | Tests d'intégration sur fixtures HTML/XML inline + spec OpenAPI + garde-fous sécurité. |
| `Dockerfile` | Build multi-stage (`rust:1-slim-bookworm`) pour Cloud Run, `cargo build --release --locked`. |

## 3. Règles de scraping & parsing WebAurion

- **Séparer I/O et parsing** : les appels réseau vivent dans `src/aurion/` et `src/routes/`, la transformation HTML → struct dans `src/parsers/` sous forme de fonctions pures `fn(&str) -> T`. Toute nouvelle extraction doit être testable sans réseau.
- **Parsing par libellés, pas par position** : cibler les libellés visibles (ex. `.ev_libelle` du profil) ou les en-têtes de colonnes plutôt que des index fixes ; WebAurion insère/retire régulièrement des champs. Ne jamais paniquer sur un HTML inattendu : renvoyer des valeurs par défaut / `[]`, ou `ApiError::ParseError` si la page est inexploitable.
- **Pas d'identifiants JSF en dur** : les ids PrimeFaces (`form:j_idtXXX`, cibles `execute`/`render` de `eventSelect`, id du menu sidebar) changent entre déploiements. Les extraire dynamiquement du HTML (cf. `extract_event_select_targets`, `extract_planning_metadata`) et invalider le cache associé si la navigation échoue.
- **Détection d'expiration** : une redirection vers `/login` ou une page de login HTML à la place d'un `partial-response` doit produire `ApiError::SessionExpired` (`is_login_page`, `parse_partial_response`), jamais un 502.
- **Ne pas mettre en cache les résultats vides suspects** (ex. modale d'événement vide, `is_empty_event_details`) : ils proviennent souvent d'un `ViewState` désynchronisé.
- **Dates & fuseau** : l'agenda utilise `chrono` + `chrono-tz` (`Europe/Paris`) ; les bornes par défaut sont calculées dans `resolve_schedule_bounds`. Conserver les formats texte renvoyés par WebAurion pour les notes et absences (dates `JJ/MM/AAAA`, horaires), le formatage étant fait côté ENT.
- **Limites de taille** : borner tout contenu binaire relayé (`MAX_PHOTO_BYTES = 5 Mo`) et vérifier le type réel via `detect_image_mime`.
- **Dépendances** : `reqwest` reste en `rustls-tls` (pas d'OpenSSL dans l'image Docker). Ne pas ajouter de crate lourde sans nécessité ; `Cargo.lock` est commité et le build Docker utilise `--locked`.

## 4. Contrats HTTP, OpenAPI & tests (`tests/`)

L'ENT et la Swagger UI s'appuient sur ces contrats ; toute évolution doit rester rétro-compatible :
- **Routes publiques** : `GET /health`, `GET /swagger/` (redirection depuis `/` et `/v1`), `GET /api-docs/openapi.json`, `POST /v1/token` (`{ "username", "password" }` → `JSESSIONID` en `text/plain`, rate-limité par IP via `x-forwarded-for`).
- **Routes authentifiées (en-tête `Token`)** : `GET /v1/session`, `POST /v1/logout`, `GET /v1/agenda?start=&end=`, `GET /v1/agenda/event/{event_id}`, `GET /v1/notations`, `GET /v1/notations/class`, `GET /v1/absences`, `GET /v1/personal-informations`, `GET /v1/personal-informations/photo`. Toutes les lectures acceptent `?refresh=true`.
- **CORS** : méthodes `GET`/`POST`/`OPTIONS`, en-têtes `Token`, `Content-Type`, `Authorization`, `Cache-Control`. Toute nouvelle en-tête lue côté serveur doit être ajoutée à `build_router`. `ALLOWED_ORIGINS` vide ⇒ toutes origines.
- **Nouvel endpoint = 4 points** : handler annoté `#[utoipa::path]` (tag, `security(("ApiKeyAuth" = []))`, réponses d'erreur `ErrorBody`), route dans `build_router`, entrée dans `paths(...)` / `schemas(...)` de `src/openapi.rs`, et chemin ajouté à la liste de `generates_complete_openapi_spec`.
- **Nouvelle variable d'environnement** : la lire dans `AppConfig::from_env()` avec une valeur par défaut sûre, et la documenter dans le tableau du `README.md`.
- **Tests attendus** (`tests/parsers_test.rs`) : chaque parser ou extracteur ajouté/modifié doit avoir un test sur une fixture HTML/XML **anonymisée** (aucune vraie donnée étudiante : nom, INE, adresse, photo). Les garde-fous existants (SSRF, injection de cookie dans `Token`, détection de page de login, tableaux non `null`) ne doivent jamais être affaiblis.

## 5. Conventions Git & Versioning (SemVer)

- Commits au format **Conventional Commits** en anglais (`feat(scope): ...`, `fix(scope): ...`, `perf(scope): ...`, `refactor(scope): ...`, `docs: ...`, `chore(docker): ...`). Scopes usuels : `api`, `aurion`, `agenda`, `parsers`, `personal`, `docs`, `docker`.
- Ne pas commiter de fichiers locaux ou générés (`target/`, `.DS_Store`, `HANDOFF.md`, `.env`, fixtures contenant des données personnelles réelles).
- **Versioning SemVer (`MAJEURE.MINEURE.CORRECTIF`)** : source de vérité unique dans `Cargo.toml` (synchronisée avec `Cargo.lock` et exposée automatiquement dans la spec OpenAPI). Avant chaque commit livrant un changement de comportement :
  - **`MAJEURE` (`X.0.0`)** : changement cassant de contrat JSON/HTTP (`BREAKING CHANGE` / `!:`).
  - **`MINEURE` (`X.Y.0`)** : nouvel endpoint ou nouvelle fonctionnalité rétro-compatible (`feat(...)`).
  - **`CORRECTIF` (`X.Y.Z`)** : correctif de bug, sécurité, perf ou Docker (`fix(...)`, `perf(...)`, `refactor(...)`).
  - Ne **pas** incrémenter pour `docs:` ou `test:` seuls. Un seul bump par livraison.

## 6. Commandes de vérification obligatoires avant commit

Toujours exécuter et vérifier 0 erreur / 0 warning avant de livrer :

```bash
cargo fmt --check                          # formatage rustfmt
cargo clippy --all-targets -- -D warnings  # lint (warnings = erreurs)
cargo test                                 # tests d'intégration (tests/parsers_test.rs, 11+ tests)
cargo build --release --locked             # build identique à celui du Dockerfile
```

En cas de modification du `Dockerfile` ou des dépendances, vérifier aussi `docker build .` (les features `reqwest` d'`utoipa-swagger-ui` sont requises au build).
