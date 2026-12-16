use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

pub const DEFAULT_AURION_BASE_URL: &str = "https://ent.isen-mediterranee.fr";
pub const SIDEBAR_CACHE_TTL_SECS: u64 = 1800;
pub const PLANNING_SESSION_TTL_SECS: u64 = 1200;
pub const EVENT_FINGERPRINT_TTL_SECS: u64 = 21600;
pub const LOGIN_RATE_LIMIT_MAX: u32 = 15;
pub const LOGIN_RATE_LIMIT_WINDOW_SECS: u64 = 300;

const MAX_TOKEN_LOCKS: usize = 2048;
const MAX_SIDEBAR_CACHE_ENTRIES: usize = 2048;
const MAX_RESPONSE_CACHE_ENTRIES: usize = 2048;
const MAX_PLANNING_SESSIONS: usize = 1024;
const MAX_EVENT_FINGERPRINTS: usize = 4096;
const MAX_VERIFIED_SESSIONS: usize = 2048;
const MAX_LOGIN_IP_BUCKETS: usize = 2048;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub aurion_base_url: String,
    pub cache_ttl: Duration,
    pub http_timeout: Duration,
    pub allowed_origins: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            port: 8080,
            aurion_base_url: DEFAULT_AURION_BASE_URL.to_string(),
            cache_ttl: Duration::from_secs(120),
            http_timeout: Duration::from_secs(30),
            allowed_origins: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(host) = std::env::var("HOST") {
            if !host.trim().is_empty() {
                cfg.host = host;
            }
        }
        if let Ok(port) = std::env::var("PORT") {
            if let Ok(parsed) = port.parse::<u16>() {
                cfg.port = parsed;
            }
        }
        if let Ok(base_url) = std::env::var("AURION_BASE_URL") {
            let trimmed = base_url.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                cfg.aurion_base_url = trimmed.to_string();
            }
        }
        if let Ok(ttl) = std::env::var("CACHE_TTL_SECS") {
            if let Ok(secs) = ttl.parse::<u64>() {
                cfg.cache_ttl = Duration::from_secs(secs);
            }
        }
        if let Ok(timeout) = std::env::var("HTTP_TIMEOUT_SECS") {
            if let Ok(secs) = timeout.parse::<u64>() {
                cfg.http_timeout = Duration::from_secs(secs.max(5));
            }
        }
        if let Ok(origins) = std::env::var("ALLOWED_ORIGINS") {
            cfg.allowed_origins = origins
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "*")
                .map(str::to_string)
                .collect();
        }
        cfg
    }
}

#[derive(Clone)]
struct CachedEntry<T> {
    value: T,
    expires_at: Instant,
}

fn enforce_cached_map_cap<T>(map: &mut HashMap<String, CachedEntry<T>>, max_cap: usize) {
    if map.len() < max_cap {
        return;
    }
    let now = Instant::now();
    map.retain(|_, v| v.expires_at > now);
    while map.len() >= max_cap {
        let Some(oldest_key) = map
            .iter()
            .min_by_key(|(_, v)| v.expires_at)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        map.remove(&oldest_key);
    }
}

#[derive(Debug, Clone)]
pub struct PlanningSession {
    pub form_id: String,
    pub execute_target: String,
    pub render_target: String,
    pub view_state: String,
    pub updated_at: Instant,
}

#[derive(Debug, Clone)]
pub struct EventFingerprint {
    pub start: String,
    pub end: String,
    pub title: String,
}

type TokenLockEntry = (Arc<Mutex<()>>, Instant);

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub http_client: Client,
    pub login_client: Client,
    pub photo_client: Client,
    token_locks: Arc<RwLock<HashMap<String, TokenLockEntry>>>,
    sidebar_cache: Arc<RwLock<HashMap<String, CachedEntry<String>>>>,
    response_cache: Arc<RwLock<HashMap<String, CachedEntry<Arc<Value>>>>>,
    planning_sessions: Arc<RwLock<HashMap<String, PlanningSession>>>,
    event_fingerprints: Arc<RwLock<HashMap<String, CachedEntry<EventFingerprint>>>>,
    verified_sessions: Arc<RwLock<HashMap<String, CachedEntry<()>>>>,
    login_attempts: Arc<RwLock<HashMap<String, (u32, Instant)>>>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Result<Self, reqwest::Error> {
        let connect_timeout = Duration::from_secs(10).min(config.http_timeout);

        let http_client = Client::builder()
            .connect_timeout(connect_timeout)
            .timeout(config.http_timeout)
            .pool_idle_timeout(Duration::from_secs(60))
            .user_agent("Mozilla/5.0 (compatible; API-ISEN-Rust/0.1)")
            .build()?;

        let login_client = Client::builder()
            .connect_timeout(connect_timeout)
            .timeout(config.http_timeout)
            .redirect(Policy::none())
            .user_agent("Mozilla/5.0 (compatible; API-ISEN-Rust/0.1)")
            .build()?;

        let photo_client = Client::builder()
            .connect_timeout(connect_timeout)
            .timeout(config.http_timeout)
            .redirect(Policy::none())
            .user_agent("Mozilla/5.0 (compatible; API-ISEN-Rust/0.1)")
            .build()?;

        Ok(Self {
            config,
            http_client,
            login_client,
            photo_client,
            token_locks: Arc::new(RwLock::new(HashMap::new())),
            sidebar_cache: Arc::new(RwLock::new(HashMap::new())),
            response_cache: Arc::new(RwLock::new(HashMap::new())),
            planning_sessions: Arc::new(RwLock::new(HashMap::new())),
            event_fingerprints: Arc::new(RwLock::new(HashMap::new())),
            verified_sessions: Arc::new(RwLock::new(HashMap::new())),
            login_attempts: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Returns a per-token async mutex so WebAurion JSF requests for the same
    /// JSESSIONID execute serially without causing PrimeFaces ViewState collisions.
    pub async fn token_lock(&self, token: &str) -> Arc<Mutex<()>> {
        {
            let guard = self.token_locks.read().await;
            if let Some((lock, last_used)) = guard.get(token) {
                if last_used.elapsed() < Duration::from_secs(60) {
                    return lock.clone();
                }
            }
        }

        let now = Instant::now();
        let mut locks = self.token_locks.write().await;
        if let Some((lock, last_used)) = locks.get_mut(token) {
            *last_used = now;
            return lock.clone();
        }

        if locks.len() >= MAX_TOKEN_LOCKS {
            let max_idle = Duration::from_secs(SIDEBAR_CACHE_TTL_SECS);
            locks.retain(|_, (lock, last_used)| {
                Arc::strong_count(lock) > 1 || last_used.elapsed() < max_idle
            });
            while locks.len() >= MAX_TOKEN_LOCKS {
                let Some(oldest_idle_key) = locks
                    .iter()
                    .filter(|(_, (lock, _))| Arc::strong_count(lock) == 1)
                    .min_by_key(|(_, (_, last_used))| *last_used)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                locks.remove(&oldest_idle_key);
            }
        }

        let lock = Arc::new(Mutex::new(()));
        locks.insert(token.to_string(), (lock.clone(), now));
        lock
    }

    pub async fn check_login_rate_limit(&self, ip: &str) -> bool {
        let now = Instant::now();
        let window = Duration::from_secs(LOGIN_RATE_LIMIT_WINDOW_SECS);
        let mut guard = self.login_attempts.write().await;

        if !guard.contains_key(ip) && guard.len() >= MAX_LOGIN_IP_BUCKETS {
            guard.retain(|_, (_, expires_at)| *expires_at > now);
            while guard.len() >= MAX_LOGIN_IP_BUCKETS {
                let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, (_, expires_at))| *expires_at)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                guard.remove(&oldest_key);
            }
        }

        let entry = guard.entry(ip.to_string()).or_insert((0, now + window));
        if now >= entry.1 {
            *entry = (1, now + window);
            return true;
        }
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= LOGIN_RATE_LIMIT_MAX
    }

    pub async fn is_token_verified(&self, token: &str) -> bool {
        let guard = self.verified_sessions.read().await;
        guard
            .get(token)
            .is_some_and(|entry| Instant::now() < entry.expires_at)
    }

    pub async fn mark_token_verified(&self, token: &str) {
        let ttl = self.config.cache_ttl.max(Duration::from_secs(120));
        let mut guard = self.verified_sessions.write().await;
        enforce_cached_map_cap(&mut guard, MAX_VERIFIED_SESSIONS);
        guard.insert(
            token.to_string(),
            CachedEntry {
                value: (),
                expires_at: Instant::now() + ttl,
            },
        );
    }

    pub async fn get_cached_sidebar_id(&self, token: &str, menu_key: &str) -> Option<String> {
        let key = format!("{token}::{menu_key}");
        let guard = self.sidebar_cache.read().await;
        guard.get(&key).and_then(|entry| {
            if Instant::now() < entry.expires_at {
                Some(entry.value.clone())
            } else {
                None
            }
        })
    }

    pub async fn set_cached_sidebar_id(&self, token: &str, menu_key: &str, sidebar_id: String) {
        let key = format!("{token}::{menu_key}");
        let entry = CachedEntry {
            value: sidebar_id,
            expires_at: Instant::now() + Duration::from_secs(SIDEBAR_CACHE_TTL_SECS),
        };
        let mut guard = self.sidebar_cache.write().await;
        enforce_cached_map_cap(&mut guard, MAX_SIDEBAR_CACHE_ENTRIES);
        guard.insert(key, entry);
    }

    pub async fn invalidate_sidebar_id(&self, token: &str, menu_key: &str) {
        let key = format!("{token}::{menu_key}");
        self.sidebar_cache.write().await.remove(&key);
    }

    pub async fn get_cached_response(&self, cache_key: &str) -> Option<Arc<Value>> {
        if self.config.cache_ttl.is_zero() {
            return None;
        }
        let guard = self.response_cache.read().await;
        guard.get(cache_key).and_then(|entry| {
            if Instant::now() < entry.expires_at {
                Some(entry.value.clone())
            } else {
                None
            }
        })
    }

    pub async fn set_cached_response(&self, cache_key: String, value: Value) {
        if self.config.cache_ttl.is_zero() {
            return;
        }
        let entry = CachedEntry {
            value: Arc::new(value),
            expires_at: Instant::now() + self.config.cache_ttl,
        };
        let mut guard = self.response_cache.write().await;
        enforce_cached_map_cap(&mut guard, MAX_RESPONSE_CACHE_ENTRIES);
        guard.insert(cache_key, entry);
    }

    pub async fn get_planning_session(&self, token: &str) -> Option<PlanningSession> {
        let guard = self.planning_sessions.read().await;
        guard.get(token).and_then(|s| {
            if s.updated_at.elapsed() < Duration::from_secs(PLANNING_SESSION_TTL_SECS) {
                Some(s.clone())
            } else {
                None
            }
        })
    }

    pub async fn set_planning_session(&self, token: &str, mut session: PlanningSession) {
        session.updated_at = Instant::now();
        let mut guard = self.planning_sessions.write().await;
        if !guard.contains_key(token) && guard.len() >= MAX_PLANNING_SESSIONS {
            let max_age = Duration::from_secs(PLANNING_SESSION_TTL_SECS);
            guard.retain(|_, v| v.updated_at.elapsed() < max_age);
            while guard.len() >= MAX_PLANNING_SESSIONS {
                let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, v)| v.updated_at)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                guard.remove(&oldest_key);
            }
        }
        guard.insert(token.to_string(), session);
    }

    pub async fn update_planning_view_state(&self, token: &str, view_state: String) {
        let mut guard = self.planning_sessions.write().await;
        if let Some(existing) = guard.get_mut(token) {
            existing.view_state = view_state;
            existing.updated_at = Instant::now();
        }
    }

    pub async fn clear_planning_session(&self, token: &str) {
        self.planning_sessions.write().await.remove(token);
    }

    pub async fn set_event_fingerprints(
        &self,
        token: &str,
        events: &[crate::models::ScheduleEvent],
    ) {
        let expires_at = Instant::now() + Duration::from_secs(EVENT_FINGERPRINT_TTL_SECS);
        let mut guard = self.event_fingerprints.write().await;
        for ev in events {
            let id = ev.id.trim();
            if id.is_empty() {
                continue;
            }
            let key = format!("{token}::{id}");
            if !guard.contains_key(&key) {
                enforce_cached_map_cap(&mut guard, MAX_EVENT_FINGERPRINTS);
            }
            guard.insert(
                key,
                CachedEntry {
                    value: EventFingerprint {
                        start: ev.start.clone(),
                        end: ev.end.clone(),
                        title: ev.title.clone(),
                    },
                    expires_at,
                },
            );
        }
    }

    pub async fn get_event_fingerprint(
        &self,
        token: &str,
        event_id: &str,
    ) -> Option<EventFingerprint> {
        let key = format!("{token}::{event_id}");
        let guard = self.event_fingerprints.read().await;
        guard.get(&key).and_then(|entry| {
            if Instant::now() < entry.expires_at {
                Some(entry.value.clone())
            } else {
                None
            }
        })
    }

    pub async fn invalidate_token(&self, token: &str) {
        let prefix = format!("{token}::");
        self.verified_sessions.write().await.remove(token);
        self.sidebar_cache
            .write()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.response_cache
            .write()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.planning_sessions.write().await.remove(token);
        self.event_fingerprints
            .write()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        let mut locks = self.token_locks.write().await;
        if let Some((lock, _)) = locks.get(token) {
            if Arc::strong_count(lock) == 1 {
                locks.remove(token);
            }
        }
    }
}
