//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-cache.ts`: the process-wide
//! page cache of WebFetch (15 minutes per URL, 50 MiB, least recently used first out).
//!
//! The JavaScript `Map` keeps insertion order and a read moves the entry to the end; here the
//! entries are a list in that order. Time is the wall clock in milliseconds (`Date.now()`).

use std::sync::{Mutex, OnceLock};

use crate::tool::handlers::webfetch_constants::{CACHE_MAX_BYTES, CACHE_TTL_MS};
use crate::tool::handlers::webfetch_types::CachedFetchContent;

struct CacheEntry {
    key: String,
    value: CachedFetchContent,
    expires_at: i64,
}

#[derive(Default)]
struct Cache {
    entries: Vec<CacheEntry>,
    bytes: usize,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Empties the cache (tests).
pub fn clear_web_fetch_cache_for_tests() {
    let mut cache = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.entries.clear();
    cache.bytes = 0;
}

/// The cached page of `key`, if it has not expired; a hit becomes the most recent entry.
pub fn get_web_fetch_cache(key: &str) -> Option<CachedFetchContent> {
    let mut cache = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let position = cache.entries.iter().position(|entry| entry.key == key)?;
    let entry = cache.entries.remove(position);
    if entry.expires_at <= now_ms() {
        cache.bytes = cache.bytes.saturating_sub(entry.value.size_bytes);
        return None;
    }
    let value = entry.value.clone();
    cache.entries.push(entry);
    Some(value)
}

/// Caches `value` under `key` (pages larger than the whole cache are not kept), then drops
/// expired entries and the oldest ones until the cache fits.
pub fn put_web_fetch_cache(key: &str, value: CachedFetchContent) {
    if value.size_bytes > CACHE_MAX_BYTES {
        return;
    }
    let mut cache = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let size = value.size_bytes;
    let entry = CacheEntry {
        key: key.to_string(),
        value,
        expires_at: now_ms() + CACHE_TTL_MS,
    };
    match cache
        .entries
        .iter()
        .position(|existing| existing.key == key)
    {
        // `Map.set` on an existing key keeps its place.
        Some(position) => {
            let previous = std::mem::replace(&mut cache.entries[position], entry);
            cache.bytes = cache.bytes.saturating_sub(previous.value.size_bytes);
        }
        None => cache.entries.push(entry),
    }
    cache.bytes += size;
    prune_cache(&mut cache);
}

fn prune_cache(cache: &mut Cache) {
    let now = now_ms();
    let mut freed = 0;
    cache.entries.retain(|entry| {
        let keep = entry.expires_at > now;
        if !keep {
            freed += entry.value.size_bytes;
        }
        keep
    });
    cache.bytes = cache.bytes.saturating_sub(freed);
    while cache.bytes > CACHE_MAX_BYTES && !cache.entries.is_empty() {
        let oldest = cache.entries.remove(0);
        cache.bytes = cache.bytes.saturating_sub(oldest.value.size_bytes);
    }
}
