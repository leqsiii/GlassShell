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
        id: "desktop_drag",
        title_key: "wn.drag_title",
        desc_key: "wn.drag_desc",
        target_tab_id: "topbar",
        is_new: true,
    },
    FeatureHighlight {
        id: "music_effects",
        title_key: "wn.viz_title",
        desc_key: "wn.viz_desc",
        target_tab_id: "appearance",
        is_new: true,
    },
    FeatureHighlight {
        id: "dock_edge",
        title_key: "wn.edge_title",
        desc_key: "wn.edge_desc",
        target_tab_id: "dock",
        is_new: true,
    },
    FeatureHighlight {
        id: "button_light",
        title_key: "wn.light_title",
        desc_key: "wn.light_desc",
        target_tab_id: "topbar",
        is_new: true,
    },
    FeatureHighlight {
        id: "layout_switch",
        title_key: "wn.layout_title",
        desc_key: "wn.layout_desc",
        target_tab_id: "general",
        is_new: true,
    },
    FeatureHighlight {
        id: "smoother",
        title_key: "wn.smooth_title",
        desc_key: "wn.smooth_desc",
        target_tab_id: "dock",
        is_new: true,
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
