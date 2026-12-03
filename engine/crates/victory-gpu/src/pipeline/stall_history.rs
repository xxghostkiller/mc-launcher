//! Scheduling hints for graphics recipes the title actually waited on. Live
//! PSOs are still made by the normal path with the current process's samplers.
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};

const FILE: &str = "foreground-stalls-v1.txt";
const LIMIT: usize = 128;
pub(super) const THRESHOLD_MS: u32 = 200;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MAX_V5_PSO_HISTORY"))
}

fn valid(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn load(dir: &Path) -> Vec<String> {
    let mut text = String::new();
    // One final newline per key. Ignore a partial, oversized or malformed history.
    let max = LIMIT * 33;
    let Some(size) = std::fs::File::open(dir.join(FILE)).ok()
        .and_then(|file| file.take((max + 1) as u64).read_to_string(&mut text).ok()) else { return Vec::new() };
    if size > max || !text.ends_with('\n') { return Vec::new(); }
    let keys: Vec<_> = text.lines().map(str::to_owned).collect();
    if keys.len() <= LIMIT && keys.iter().all(|k| valid(k)) { keys } else { Vec::new() }
}

fn previous() -> &'static [String] {
    static KEYS: OnceLock<Vec<String>> = OnceLock::new();
    if let Some(keys) = KEYS.get() { return keys; }
    let Some(dir) = super::library::folder() else { return &[] };
    KEYS.get_or_init(|| load(&dir))
}

pub(super) fn prioritized(key: &str) -> bool {
    previous().iter().any(|k| k == key)
}

// At most one entry per recipe even when several threads waited on it.
// Order by the longest individual wait, breaking ties by the exact key.
static OBSERVED: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
static ADVANCED: AtomicU64 = AtomicU64::new(0);
static FIRST_USE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn advanced() { ADVANCED.fetch_add(1, Ordering::Relaxed); }

pub(super) fn first_use(ready: bool) {
    FIRST_USE[usize::from(ready)].fetch_add(1, Ordering::Relaxed);
}

fn remember(observed: &mut BTreeMap<String, u32>, key: &str, ms: u32) {
    if ms < THRESHOLD_MS { return; }
    if let Some(peak) = observed.get_mut(key) {
        *peak = (*peak).max(ms);
        return;
    }
    observed.insert(key.to_owned(), ms);
    if observed.len() > LIMIT {
        let remove = observed.iter().min_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))).unwrap().0.clone();
        observed.remove(&remove);
    }
}

pub(super) fn observe(key: &str, ms: u32) {
    remember(&mut OBSERVED.lock().unwrap_or_else(|e| e.into_inner()), key, ms);
}

fn encode(observed: &BTreeMap<String, u32>, previous: &[String]) -> String {
    let mut ranked: Vec<_> = observed.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let keys = ranked.into_iter().map(|(k, _)| k).chain(previous.iter().filter(|k| !observed.contains_key(*k)));
    let mut text = String::new();
    for key in keys.take(LIMIT) { text.push_str(key); text.push('\n'); }
    text
}

/// Called at normal cache shutdown; no file writes from a waiting draw.
pub(super) fn save() {
    let Some(dir) = super::library::folder() else { return };
    let observed = OBSERVED.lock().unwrap_or_else(|e| e.into_inner());
    tracing::info!(target: "victory_v3", prior_keys=previous().len(), advanced=ADVANCED.load(Ordering::Relaxed),
        ready_at_first_use=FIRST_USE[1].load(Ordering::Relaxed), pending_or_failed_at_first_use=FIRST_USE[0].load(Ordering::Relaxed),
        observed_keys=observed.len(), "V5 graphics stall scheduling");
    if observed.is_empty() { return; }
    let text = encode(&observed, previous());
    drop(observed);
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| super::library::write_atomically(&dir.join(FILE), text.as_bytes())) {
        tracing::warn!(error = %e, "graphics pipeline scheduling hints could not be saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stall_history_is_bounded_deterministic_and_keeps_recent_observations() {
        let mut a = BTreeMap::new();
        let mut b = BTreeMap::new();
        for i in 0..160u32 { remember(&mut a, &format!("{i:032x}"), 200 + i % 5); }
        for i in (0..160u32).rev() { remember(&mut b, &format!("{i:032x}"), 200 + i % 5); }
        assert_eq!(a, b); assert_eq!(a.len(), LIMIT);
        let key = format!("{:032x}", 1000);
        remember(&mut a, &key, 199); assert!(!a.contains_key(&key));
        remember(&mut a, &key, 1000); remember(&mut a, &key, 250);
        assert_eq!(a[&key], 1000);
        assert_eq!(encode(&a, &[]).lines().next(), Some(key.as_str()));
        a.clear(); remember(&mut a, &key, 202);
        assert_eq!(encode(&a, &[key.clone(), format!("{:032x}", 7)]).lines().count(), 2);
    }

    #[test]
    fn stall_history_round_trips_and_refuses_incomplete_or_oversize_input() {
        let dir = std::env::temp_dir().join(format!("victory-stall-history-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join(FILE);
        let key = format!("{:032x}", 123);
        assert!(load(&dir).is_empty());
        for bad in [key.clone(), "not-a-key\n".to_owned(), format!("{key}\n").repeat(LIMIT + 1)] {
            std::fs::write(&path, bad).unwrap(); assert!(load(&dir).is_empty());
        }
        super::super::library::write_atomically(&path, format!("{key}\n").as_bytes()).unwrap();
        assert_eq!(load(&dir), [key]);
        std::fs::remove_file(path).unwrap(); std::fs::remove_dir(dir).unwrap();
    }
}
