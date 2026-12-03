use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

pub const DEFAULT_AURION_BASE_URL: &str = "https://ent.isen-mediterranee.fr";
pub const SIDEBAR_CACHE_TTL_SECS: u64 = 1800;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub aurion_base_url: String,
    pub cache_ttl: Duration,
    pub http_timeout: Duration,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            port: 8080,
            aurion_base_url: DEFAULT_AURION_BASE_URL.to_string(),
            cache_ttl: Duration::from_secs(120),
            http_timeout: Duration::from_secs(30),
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
        cfg
    }
}

#[derive(Clone)]
struct CachedEntry<T> {
    value: T,
    expires_at: Instant,
}

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub http_client: Client,
    pub login_client: Client,
    token_locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
    sidebar_cache: Arc<RwLock<HashMap<String, CachedEntry<String>>>>,
    response_cache: Arc<RwLock<HashMap<String, CachedEntry<Value>>>>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Result<Self, reqwest::Error> {
        let http_client = Client::builder()
            .timeout(config.http_timeout)
            .pool_idle_timeout(Duration::from_secs(60))
            .user_agent("Mozilla/5.0 (compatible; API-ISEN-Rust/0.1)")
            .build()?;

        let login_client = Client::builder()
            .timeout(config.http_timeout)
            .redirect(Policy::none())
            .user_agent("Mozilla/5.0 (compatible; API-ISEN-Rust/0.1)")
            .build()?;

        Ok(Self {
            config,
            http_client,
            login_client,
            token_locks: Arc::new(RwLock::new(HashMap::new())),
            sidebar_cache: Arc::new(RwLock::new(HashMap::new())),
            response_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Returns a per-token async mutex so WebAurion JSF requests for the same
    /// JSESSIONID execute serially without causing PrimeFaces ViewState collisions.
    pub async fn token_lock(&self, token: &str) -> Arc<Mutex<()>> {
        if let Some(lock) = self.token_locks.read().await.get(token).cloned() {
            return lock;
        }
        let mut locks = self.token_locks.write().await;
        locks
            .entry(token.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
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
        if guard.len() > 2048 {
            let now = Instant::now();
            guard.retain(|_, v| v.expires_at > now);
        }
        guard.insert(key, entry);
    }

    pub async fn invalidate_sidebar_id(&self, token: &str, menu_key: &str) {
        let key = format!("{token}::{menu_key}");
        self.sidebar_cache.write().await.remove(&key);
    }

    pub async fn get_cached_response(&self, cache_key: &str) -> Option<Value> {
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
            value,
            expires_at: Instant::now() + self.config.cache_ttl,
        };
        let mut guard = self.response_cache.write().await;
        if guard.len() > 2048 {
            let now = Instant::now();
            guard.retain(|_, v| v.expires_at > now);
        }
        guard.insert(cache_key, entry);
    }

    pub async fn invalidate_token(&self, token: &str) {
        let prefix = format!("{token}::");
        self.sidebar_cache
            .write()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.response_cache
            .write()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
    }
}
