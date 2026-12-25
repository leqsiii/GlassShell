//! The user's own names for Bluetooth devices. Windows keeps its names: only GlassShell shows these.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const DEVICE_NAMES_FILE: &str = "device_names.toml";
pub const MAX_DEVICE_NAME_CHARS: usize = 40;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Names {
    #[serde(default)]
    names: BTreeMap<String, String>,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Changes with every saved name, so copies of names know to refresh.
pub fn device_names_generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

fn file() -> PathBuf {
    crate::paths::current_paths()
        .config_dir()
        .join(DEVICE_NAMES_FILE)
}

fn load() -> Names {
    crate::battery_history::read_toml(&file(), "bluetooth")
}

/// Trims, drops control characters and limits the length.
fn clean(name: &str) -> String {
    let visible: String = name.chars().filter(|c| !c.is_control()).collect();
    visible.trim().chars().take(MAX_DEVICE_NAME_CHARS).collect()
}

pub fn device_name_override(address: u64) -> Option<String> {
    let mut guard = NAMES.lock().ok()?;
    let names = guard.get_or_insert_with(load);
    names.names.get(&format!("{address:012X}")).cloned()
}

/// An empty name goes back to the one Windows reports.
pub fn set_device_name(address: u64, name: &str) -> std::io::Result<()> {
    if crate::config::AppConfig::is_uninstalling() {
        return Ok(());
    }
    let Ok(mut guard) = NAMES.lock() else {
        return Err(std::io::Error::other("device names are unavailable"));
    };
    let current = guard.get_or_insert_with(load);
    let mut names = current.clone();
    let key = format!("{address:012X}");
    let name = clean(name);
    if name.is_empty() {
        names.names.remove(&key);
    } else {
        names.names.insert(key, name);
    }
    let text = toml::to_string(&names).map_err(std::io::Error::other)?;
    crate::battery_history::write_replace(&file(), &text)?;
    // Shown only once it is on disk.
    *current = names;
    GENERATION.fetch_add(1, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_names() {
        assert_eq!(clean("  My\tbuds\n "), "Mybuds");
        assert_eq!(clean("   "), "");
        assert_eq!(
            clean(&"ы".repeat(60)).chars().count(),
            MAX_DEVICE_NAME_CHARS
        );
    }
}
