use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

struct CacheEntry<V> {
    value: V,
    bytes: usize,
    last_used: Instant,
    access_seq: u64,
}

/// Bounded LRU cache enforcing entry count, total byte budget, and optional idle TTL.
pub struct BoundedLruCache<K, V> {
    entries: HashMap<K, CacheEntry<V>>,
    max_entries: usize,
    max_bytes: usize,
    ttl: Option<Duration>,
    total_bytes: usize,
    seq: u64,
}

impl<K: Eq + Hash + Clone, V> BoundedLruCache<K, V> {
    pub fn new(max_entries: usize, max_bytes: usize, ttl: Option<Duration>) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries,
            max_bytes,
            ttl,
            total_bytes: 0,
            seq: 0,
        }
    }

    pub fn set_limits(&mut self, max_entries: usize, max_bytes: usize, ttl: Option<Duration>) {
        self.max_entries = max_entries;
        self.max_bytes = max_bytes;
        self.ttl = ttl;
        self.prune_expired();
        self.evict_to_fit(0);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.peek(key).is_some()
    }

    pub fn peek(&self, key: &K) -> Option<&V> {
        let entry = self.entries.get(key)?;
        if let Some(ttl) = self.ttl {
            if entry.last_used.elapsed() > ttl {
                return None;
            }
        }
        Some(&entry.value)
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        let now = Instant::now();
        if let Some(ttl) = self.ttl {
            if let Some(entry) = self.entries.get(key) {
                if now.saturating_duration_since(entry.last_used) > ttl {
                    if let Some(removed) = self.entries.remove(key) {
                        self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
                    }
                    return None;
                }
            }
        }
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = now;
            entry.access_seq = seq;
            return Some(&entry.value);
        }
        None
    }

    pub fn insert(&mut self, key: K, value: V, bytes: usize) {
        self.prune_expired();

        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }

        if self.max_entries == 0 || (self.max_bytes > 0 && bytes > self.max_bytes) {
            return;
        }

        self.evict_to_fit(bytes);

        self.seq = self.seq.wrapping_add(1);
        let entry = CacheEntry {
            value,
            bytes,
            last_used: Instant::now(),
            access_seq: self.seq,
        };
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.entries.insert(key, entry);
    }

    pub fn retain<F>(&mut self, mut predicate: F)
    where
        F: FnMut(&K, &V) -> bool,
    {
        let expired_ttl = self.ttl;
        let now = Instant::now();
        let mut kept_bytes = 0usize;
        self.entries.retain(|k, entry| {
            let not_expired = expired_ttl
                .map(|t| now.saturating_duration_since(entry.last_used) <= t)
                .unwrap_or(true);
            let keep = not_expired && predicate(k, &entry.value);
            if keep {
                kept_bytes = kept_bytes.saturating_add(entry.bytes);
            }
            keep
        });
        self.total_bytes = kept_bytes;
    }

    pub fn prune_expired(&mut self) {
        let Some(ttl) = self.ttl else {
            return;
        };
        let now = Instant::now();
        let mut kept_bytes = 0usize;
        self.entries.retain(|_, entry| {
            let keep = now.saturating_duration_since(entry.last_used) <= ttl;
            if keep {
                kept_bytes = kept_bytes.saturating_add(entry.bytes);
            }
            keep
        });
        self.total_bytes = kept_bytes;
    }

    fn evict_to_fit(&mut self, incoming_bytes: usize) {
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || (self.max_bytes > 0
                    && self.total_bytes.saturating_add(incoming_bytes) > self.max_bytes))
        {
            let lru_key = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.access_seq)
                .map(|(k, _)| k.clone());
            let Some(k) = lru_key else {
                break;
            };
            if let Some(removed) = self.entries.remove(&k) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used_on_entry_limit() {
        let mut cache = BoundedLruCache::new(2, 1024, None);
        cache.insert("a".to_string(), 1, 10);
        cache.insert("b".to_string(), 2, 10);
        assert_eq!(cache.get(&"a".to_string()), Some(&1));
        cache.insert("c".to_string(), 3, 10);

        assert_eq!(cache.len(), 2);
        assert!(cache.contains_key(&"a".to_string()));
        assert!(!cache.contains_key(&"b".to_string()));
        assert!(cache.contains_key(&"c".to_string()));
    }

    #[test]
    fn enforces_byte_budget() {
        let mut cache = BoundedLruCache::new(10, 100, None);
        cache.insert(1, vec![0u8; 40], 40);
        cache.insert(2, vec![0u8; 40], 40);
        assert_eq!(cache.total_bytes(), 80);

        cache.insert(3, vec![0u8; 40], 40);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.total_bytes(), 80);
        assert!(!cache.contains_key(&1));
        assert!(cache.contains_key(&2));
        assert!(cache.contains_key(&3));
    }

    #[test]
    fn skips_single_item_larger_than_max_bytes() {
        let mut cache = BoundedLruCache::new(4, 64, None);
        cache.insert("huge".to_string(), vec![0u8; 128], 128);
        assert!(cache.is_empty());
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn expires_entries_after_ttl() {
        let mut cache = BoundedLruCache::new(4, 1024, Some(Duration::from_millis(15)));
        cache.insert("k".to_string(), 42, 8);
        assert_eq!(cache.get(&"k".to_string()), Some(&42));
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(cache.get(&"k".to_string()), None);
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn set_limits_shrinks_existing_cache() {
        let mut cache = BoundedLruCache::new(5, 500, None);
        for i in 0..5 {
            cache.insert(i, i, 50);
        }
        assert_eq!(cache.len(), 5);
        assert_eq!(cache.total_bytes(), 250);

        cache.set_limits(3, 120, None);
        assert!(cache.len() <= 2);
        assert!(cache.total_bytes() <= 120);
    }
}
