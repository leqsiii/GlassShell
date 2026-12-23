//! Reusable "What's New" feature highlights registry.
//!
//! For any future release, update `CURRENT_HIGHLIGHTS` (and its i18n keys) and bump
//! `Cargo.toml` version — the post-update popup and *Settings → General* card update
//! automatically without rewriting UI code.

use crate::semver::SemVer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureHighlight {
    pub id: &'static str,
    pub title_key: &'static str,
    pub desc_key: &'static str,
    /// Stable tab id (`"general"`, `"dock"`, `"previews"`, `"topbar"`, `"spaces"`,
    /// `"appearance"`, `"animations"`, `"performance"`, `"battery"`, `"powertools"`,
    /// `"notifications"`, `"backup"`, `"footprint"`, `"updates"`).
    pub target_tab_id: &'static str,
    pub is_new: bool,
}

pub const CURRENT_HIGHLIGHTS: &[FeatureHighlight] = &[
    FeatureHighlight {
        id: "start_menu",
        title_key: "wn.start_title",
        desc_key: "wn.start_desc",
        target_tab_id: "general",
        is_new: true,
    },
    FeatureHighlight {
        id: "multi_monitor",
        title_key: "wn.screens_title",
        desc_key: "wn.screens_desc",
        target_tab_id: "displays",
        is_new: true,
    },
    FeatureHighlight {
        id: "visual_redesign",
        title_key: "wn.design_title",
        desc_key: "wn.design_desc",
        target_tab_id: "appearance",
        is_new: true,
    },
    FeatureHighlight {
        id: "device_battery",
        title_key: "wn.battery_title",
        desc_key: "wn.battery_desc",
        target_tab_id: "battery",
        is_new: true,
    },
    FeatureHighlight {
        id: "notification_history",
        title_key: "wn.notif_title",
        desc_key: "wn.notif_desc",
        target_tab_id: "notifications",
        is_new: true,
    },
    FeatureHighlight {
        id: "setup_and_updates",
        title_key: "wn.setup_title",
        desc_key: "wn.setup_desc",
        target_tab_id: "general",
        is_new: true,
    },
    FeatureHighlight {
        id: "reliability",
        title_key: "wn.fixes_title",
        desc_key: "wn.fixes_desc",
        target_tab_id: "dock",
        is_new: true,
    },
];

/// Returns `true` when the user has already used GlassShell before and upgraded to a newer
/// `current_ver` (never firing on downgrades, matching versions, or first run).
pub fn should_show_whats_new_popup(
    is_first_run: bool,
    last_seen_version: &str,
    current_ver: &str,
) -> bool {
    if is_first_run {
        return false;
    }
    let cur = current_ver.trim();
    let seen = last_seen_version.trim();
    if cur.is_empty() {
        return false;
    }
    if seen.is_empty() {
        return true;
    }
    match (SemVer::parse(seen), SemVer::parse(cur)) {
        (Some(seen_v), Some(cur_v)) => cur_v > seen_v,
        _ => seen != cur,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_new_triggers_only_on_upgrade_after_first_run() {
        assert!(!should_show_whats_new_popup(true, "", "1.0.2"));
        assert!(should_show_whats_new_popup(false, "", "1.0.2"));
        assert!(should_show_whats_new_popup(false, "1.0.1", "1.0.2"));
        assert!(should_show_whats_new_popup(false, "v1.0.1", "1.0.2"));
        assert!(!should_show_whats_new_popup(false, "1.0.2", "1.0.2"));
        // Downgrade must not re-pop What's New
        assert!(!should_show_whats_new_popup(false, "1.1.0", "1.0.2"));
        assert!(!should_show_whats_new_popup(false, "1.0.1", ""));
    }
}
