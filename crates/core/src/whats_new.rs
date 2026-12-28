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
    /// `"appearance"`, `"animations"`, `"music"`, `"performance"`, `"battery"`, `"powertools"`,
    /// `"notifications"`, `"backup"`, `"footprint"`, `"updates"`).
    pub target_tab_id: &'static str,
    pub is_new: bool,
}

pub const CURRENT_HIGHLIGHTS: &[FeatureHighlight] = &[
    FeatureHighlight {
        id: "cursor_blur",
        title_key: "anim.cursor_blur",
        desc_key: "anim.cursor_blur_desc",
        target_tab_id: "animations",
        is_new: true,
    },
    FeatureHighlight {
        id: "lyrics",
        title_key: "wn.lyrics_title",
        desc_key: "wn.lyrics_desc",
        target_tab_id: "music",
        is_new: true,
    },
    FeatureHighlight {
        id: "island_menu",
        title_key: "wn.island_title",
        desc_key: "wn.island_desc",
        target_tab_id: "island",
        is_new: true,
    },
    FeatureHighlight {
        id: "start_menu",
        title_key: "wn.start_title",
        desc_key: "wn.start_desc",
        target_tab_id: "start_menu",
        is_new: false,
    },
    FeatureHighlight {
        id: "recent_files",
        title_key: "wn.recent_title",
        desc_key: "wn.recent_desc",
        target_tab_id: "dock",
        is_new: false,
    },
    FeatureHighlight {
        id: "devices",
        title_key: "wn.devices_title",
        desc_key: "wn.devices_desc",
        target_tab_id: "battery",
        is_new: false,
    },
    FeatureHighlight {
        id: "since_1_1",
        title_key: "wn.since_title",
        desc_key: "wn.since_desc",
        target_tab_id: "general",
        is_new: false,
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
    fn every_highlight_has_its_texts() {
        for item in CURRENT_HIGHLIGHTS {
            for key in [item.title_key, item.desc_key] {
                assert_ne!(crate::UiLang::En.t(key), key, "no text for {key}");
            }
        }
    }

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
