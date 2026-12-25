use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use url::Url;

const MAX_JITTER_MS: u64 = 250;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoiseProfile {
    pub name: String,
    pub rps: f64,
    pub burst: usize,
    pub max_per_host: usize,
    pub max_global: usize,
    pub jitter: f64,
    pub cache_ttl_secs: u64,
    pub max_retries: usize,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub user_agent: Option<String>,
}

impl NoiseProfile {
    pub fn by_name(name: &str, user_agent: Option<String>) -> Self {
        let low = name.trim().to_ascii_lowercase();
        let mut p = match low.as_str() {
            "quiet" => Self {
                name: "quiet".into(),
                rps: 2.0,
                burst: 4,
                max_per_host: 1,
                max_global: 8,
                jitter: 0.5,
                cache_ttl_secs: 60,
                max_retries: 3,
                base_delay_ms: 2000,
                max_delay_ms: 60_000,
                user_agent: None,
            },
            "balanced" => Self {
                name: "balanced".into(),
                rps: 5.0,
                burst: 10,
                max_per_host: 2,
                max_global: 16,
                jitter: 0.2,
                cache_ttl_secs: 30,
                max_retries: 3,
                base_delay_ms: 1000,
                max_delay_ms: 30_000,
                user_agent: None,
            },
            "aggressive" => Self {
                name: "aggressive".into(),
                rps: 20.0,
                burst: 40,
                max_per_host: 4,
                max_global: 32,
                jitter: 0.1,
                cache_ttl_secs: 10,
                max_retries: 2,
                base_delay_ms: 500,
                max_delay_ms: 10_000,
                user_agent: None,
            },
            _ => Self {
                name: "off".into(),
                rps: 0.0,
                burst: 0,
                max_per_host: 0,
                max_global: 0,
                jitter: 0.0,
                cache_ttl_secs: 0,
                max_retries: 0,
                base_delay_ms: 0,
                max_delay_ms: 0,
                user_agent: None,
            },
        };
        if p.name != "off" {
            p.user_agent = user_agent;
        }
        p
    }

    pub fn is_off(&self) -> bool {
        self.rps <= 0.0
    }
}

struct HostBucket {
    sem: Arc<Semaphore>,
    tokens: f64,
    last_refill: Instant,
    not_before: Instant,
    sent: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HostStats {
    pub host: String,
    pub sent: u64,
}

#[derive(Clone)]
pub struct EgressGovernor {
    inner: Arc<RwLock<GovernorInner>>,
}

struct GovernorInner {
    profile: NoiseProfile,
    global_sem: Arc<Semaphore>,
    hosts: Mutex<HashMap<String, Arc<Mutex<HostBucket>>>>,
    get_cache: Mutex<HashMap<String, (Instant, String)>>,
}

impl EgressGovernor {
    pub fn new(profile: NoiseProfile) -> Self {
        let global_cap = profile.max_global.max(1);
        Self {
            inner: Arc::new(RwLock::new(GovernorInner {
                profile,
                global_sem: Arc::new(Semaphore::new(global_cap)),
                hosts: Mutex::new(HashMap::new()),
                get_cache: Mutex::new(HashMap::new()),
            })),
        }
    }

    pub fn profile(&self) -> NoiseProfile {
        self.inner.read().unwrap().profile.clone()
    }

    pub fn set_profile(&self, profile: NoiseProfile) {
        let global_cap = profile.max_global.max(1);
        let mut w = self.inner.write().unwrap();
        *w = GovernorInner {
            profile,
            global_sem: Arc::new(Semaphore::new(global_cap)),
            hosts: Mutex::new(HashMap::new()),
            get_cache: Mutex::new(HashMap::new()),
        };
    }

    pub fn stats(&self) -> Vec<HostStats> {
        let r = self.inner.read().unwrap();
        let hosts = r.hosts.lock().unwrap();
        let mut out: Vec<HostStats> = hosts
            .iter()
            .map(|(h, b)| HostStats {
                host: h.clone(),
                sent: b.lock().unwrap().sent,
            })
            .collect();
        out.sort_by(|a, b| b.sent.cmp(&a.sent));
        out
    }

    pub fn host_key(raw_url: &str) -> String {
        if let Ok(u) = Url::parse(raw_url) {
            let host = u.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
            if let Some(port) = u.port() {
                return format!("{}:{}", host, port);
            }
            return host;
        }
        raw_url.to_ascii_lowercase()
    }

    /// Wait for a per-host token + jitter + concurrency permits before issuing a target request.
    pub async fn pace(&self, raw_url: &str) {
        let (profile, host_bucket, global_sem) = {
            let r = self.inner.read().unwrap();
            if r.profile.is_off() {
                return;
            }
            let key = Self::host_key(raw_url);
            let mut map = r.hosts.lock().unwrap();
            let b = map
                .entry(key)
                .or_insert_with(|| {
                    Arc::new(Mutex::new(HostBucket {
                        sem: Arc::new(Semaphore::new(r.profile.max_per_host.max(1))),
                        tokens: r.profile.burst.max(1) as f64,
                        last_refill: Instant::now(),
                        not_before: Instant::now(),
                        sent: 0,
                    }))
                })
                .clone();
            (r.profile.clone(), b, r.global_sem.clone())
        };

        let host_sem = host_bucket.lock().unwrap().sem.clone();
        let _host_permit = host_sem.acquire_owned().await.ok();
        let _global_permit = global_sem.acquire_owned().await.ok();

        let wait_dur = {
            let mut b = host_bucket.lock().unwrap();
            let now = Instant::now();
            let elapsed = now.duration_since(b.last_refill).as_secs_f64();
            b.tokens = (b.tokens + elapsed * profile.rps).min(profile.burst.max(1) as f64);
            b.last_refill = now;

            let token_wait = if b.tokens >= 1.0 {
                b.tokens -= 1.0;
                Duration::ZERO
            } else {
                let needed = 1.0 - b.tokens;
                b.tokens = 0.0;
                Duration::from_secs_f64(needed / profile.rps)
            };
            let backoff_wait = if b.not_before > now {
                b.not_before.duration_since(now)
            } else {
                Duration::ZERO
            };
            let max_jitter_ms = ((profile.jitter / profile.rps) * 1000.0)
                .min(MAX_JITTER_MS as f64)
                .max(0.0) as u64;
            let jitter_ms = if max_jitter_ms > 0 {
                rand::thread_rng().gen_range(0..=max_jitter_ms)
            } else {
                0
            };
            b.sent += 1;
            token_wait.max(backoff_wait) + Duration::from_millis(jitter_ms)
        };

        if !wait_dur.is_zero() {
            tokio::time::sleep(wait_dur).await;
        }
    }

    /// Record a 429/503 backoff window for a host.
    pub fn record_backoff(&self, raw_url: &str, retry_after_secs: Option<u64>) {
        let r = self.inner.read().unwrap();
        if r.profile.is_off() {
            return;
        }
        let key = Self::host_key(raw_url);
        let delay_ms = retry_after_secs
            .map(|s| (s * 1000).min(r.profile.max_delay_ms))
            .unwrap_or(r.profile.base_delay_ms);
        if let Some(b) = r.hosts.lock().unwrap().get(&key) {
            let mut guard = b.lock().unwrap();
            guard.not_before = Instant::now() + Duration::from_millis(delay_ms);
        };
    }

    pub fn cache_get(&self, cache_key: &str) -> Option<String> {
        let r = self.inner.read().unwrap();
        if r.profile.is_off() || r.profile.cache_ttl_secs == 0 {
            return None;
        }
        let mut cache = r.get_cache.lock().unwrap();
        if let Some((exp, body)) = cache.get(cache_key) {
            if Instant::now() < *exp {
                return Some(body.clone());
            }
            cache.remove(cache_key);
        }
        None
    }

    /// Forget every stored answer: the application may have changed.
    pub fn cache_clear(&self) {
        self.inner.read().unwrap().get_cache.lock().unwrap().clear();
    }

    pub fn cache_put(&self, cache_key: String, value: String) {
        let r = self.inner.read().unwrap();
        if r.profile.is_off() || r.profile.cache_ttl_secs == 0 {
            return;
        }
        let exp = Instant::now() + Duration::from_secs(r.profile.cache_ttl_secs);
        r.get_cache.lock().unwrap().insert(cache_key, (exp, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_governor_profiles_and_cache() {
        let gov = EgressGovernor::new(NoiseProfile::by_name("quiet", None));
        assert_eq!(gov.profile().rps, 2.0);
        gov.cache_put("GET:https://example.com".into(), "ok".into());
        assert_eq!(gov.cache_get("GET:https://example.com").as_deref(), Some("ok"));
        gov.pace("https://example.com/a").await;
        assert_eq!(gov.stats()[0].sent, 1);
    }
}
