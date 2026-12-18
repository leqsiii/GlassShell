//! Reusable "What's New" feature highlights registry.
//!
//! For any future release, update `CURRENT_HIGHLIGHTS` (and its i18n keys) and bump
//! `Cargo.toml` version — the post-update popup and *Settings → General* card update
//! automatically without rewriting UI code.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureHighlight {
    pub id: &'static str,
    pub title_key: &'static str,
    pub desc_key: &'static str,
    /// Stable tab id (`"topbar"`, `"spaces"`, `"notifications"`, `"general"`, `"animations"`).
    pub target_tab_id: &'static str,
    pub is_new: bool,
}

pub const CURRENT_HIGHLIGHTS: &[FeatureHighlight] = &[
    FeatureHighlight {
        id: "glass_island",
        title_key: "wn.island_title",
        desc_key: "wn.island_desc",
        target_tab_id: "topbar",
        is_new: true,
    },
    FeatureHighlight {
        id: "spaces_grid",
        title_key: "wn.spaces_title",
        desc_key: "wn.spaces_desc",
        target_tab_id: "spaces",
        is_new: true,
    },
    FeatureHighlight {
        id: "top_center_notif",
        title_key: "wn.notif_title",
        desc_key: "wn.notif_desc",
        target_tab_id: "notifications",
        is_new: true,
    },
    FeatureHighlight {
        id: "widgets_v2",
        title_key: "wn.widgets_title",
        desc_key: "wn.widgets_desc",
        target_tab_id: "general",
        is_new: true,
    },
    FeatureHighlight {
        id: "smooth_720hz",
        title_key: "wn.motion_title",
        desc_key: "wn.motion_desc",
        target_tab_id: "animations",
        is_new: true,
    },
];

/// Returns `true` when the user has already used GlassShell before and hasn't seen `current_ver`.
pub fn should_show_whats_new_popup(
    is_first_run: bool,
    last_seen_version: &str,
    current_ver: &str,
) -> bool {
    !is_first_run && last_seen_version.trim() != current_ver.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_new_triggers_only_on_unseen_version_after_first_run() {
        assert!(!should_show_whats_new_popup(true, "", "1.0.2"));
        assert!(should_show_whats_new_popup(false, "", "1.0.2"));
        assert!(should_show_whats_new_popup(false, "1.0.1", "1.0.2"));
        assert!(!should_show_whats_new_popup(false, "1.0.2", "1.0.2"));
    }
}
