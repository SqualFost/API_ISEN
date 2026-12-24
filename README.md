# API_ISEN (Rust)

API REST asynchrone en **Rust** (`axum` + `reqwest` + `scraper` + `quick-xml`) pour scraper l'ENT WebAurion de l'**ISEN Méditerranée** (`https://ent.isen-mediterranee.fr/`), utilisée par l'application web [ENT ISEN Méditerranée](https://ent-isen.vercel.app/) ([`ENT_ISEN`](https://github.com/SqualFost/ENT_ISEN)).

## Améliorations par rapport à l'API Go d'origine (`AYDEV-FR/ISEN-API`)
- **Profil complet sans décalage** : parsing DOM par libellés (`.ev_libelle` dans `TeacherPage.xhtml`) sur **Informations générales** et **Complément** en un seul aller-retour (tous les champs Bac, spécialités, lycée, dernier diplôme, parents, droit à l'image, 4 adresses, multi-téléphones/emails parents et **photo de profil**).
- **Photo de profil étudiant** : récupération automatique de l'image depuis WebAurion (data URI `data:image/...;base64,...` dans `/v1/personal-informations` et endpoint binaire dédié `/v1/personal-informations/photo`).
- **Sérialisation par session (`JSESSIONID`)** : un verrou asynchrone par token évite les collisions `javax.faces.ViewState` et les erreurs HTTP 500 PrimeFaces lors d'appels parallèles.
- **Pool HTTP + cache menu + cache TTL en mémoire** : réutilisation TLS/keep-alive, mise en cache du `form:sidebar_menuid`, et cache par endpoint (`?refresh=true` pour forcer le rafraîchissement).
- **Corrections de format** : tableaux JSON jamais `null` (`[]`), plus de champs `code`/`name` inversés sur `/v1/notations/class`.

## Documentation interactive (Swagger / OpenAPI 3)

- **Swagger UI** : `GET /swagger/` (redirection automatique depuis `/` et `/v1`)
- **Spécification OpenAPI JSON** : `GET /api-docs/openapi.json`

## Endpoints

| Méthode | Chemin | En-tête | Description |
| :--- | :--- | :--- | :--- |
| `GET` | `/swagger/` | — | Interface interactive Swagger UI |
| `GET` | `/api-docs/openapi.json` | — | Schéma OpenAPI 3.1 au format JSON |
| `GET` | `/health` | — | État du service (`200 OK`) |
| `POST` | `/v1/token` | — | Connexion WebAurion (`{ "username", "password" }`), renvoie le `JSESSIONID` (protégé par rate-limit IP) |
| `GET` | `/v1/session` | `Token` | Vérifie si le jeton de session WebAurion est actif (`{ "valid": true }`) |
| `POST` | `/v1/logout` | `Token` | Invalide immédiatement tous les caches mémoire associés au jeton |
| `GET` | `/v1/agenda` | `Token` | Emploi du temps (`?start=&end=&refresh=`) |
| `GET` | `/v1/agenda/event/{eventId}` | `Token` | Détails d'un cours (`?refresh=`) |
| `GET` | `/v1/notations` | `Token` | Notes personnelles (`?refresh=`) |
| `GET` | `/v1/notations/class` | `Token` | Statistiques de promo (`?refresh=`) |
| `GET` | `/v1/absences` | `Token` | Liste des absences (`?refresh=`) |
| `GET` | `/v1/personal-informations` | `Token` | Dossier étudiant complet avec photo en data URI (`?refresh=`) |
| `GET` | `/v1/personal-informations/photo` | `Token` | Photo de profil binaire (`image/jpeg`, `image/png`, etc.) (`?refresh=`) |

## Variables d'environnement

| Variable | Défaut | Description |
| :--- | :--- | :--- |
| `HOST` | `0.0.0.0` | Adresse d'écoute |
| `PORT` | `8080` | Port HTTP |
| `AURION_BASE_URL` | `https://ent.isen-mediterranee.fr` | URL de base WebAurion |
| `CACHE_TTL_SECS` | `120` | Durée du cache mémoire en secondes (`0` pour désactiver) |
| `HTTP_TIMEOUT_SECS` | `30` | Timeout des requêtes vers WebAurion |
| `ALLOWED_ORIGINS` | `*` (toutes) | Liste d'origines CORS autorisées séparées par des virgules (ex. `https://ent-isen.vercel.app,http://localhost:3000`) |

## Lancer en local

```bash
cargo run --release
```

## Vérification

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
