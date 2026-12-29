//! Offer to take over the data of an older install.

use super::*;

pub(super) enum LegacyChoice {
    Nothing,
    Declined,
    Imported(std::path::PathBuf),
    Kept(std::path::PathBuf),
}

/// Offers to move the old `%APPDATA%` data into the portable folder, and moves it on a yes.
pub(super) fn offer_legacy_migration(config: &AppConfig) -> LegacyChoice {
    let cur_paths = paths::current_paths();
    if !cur_paths.is_portable() {
        return LegacyChoice::Nothing;
    }
    let Some((legacy_dir, legacy_bytes)) =
        paths::has_migratable_legacy_appdata(&cur_paths.data_dir)
    else {
        return LegacyChoice::Nothing;
    };
    let lang = detect_os_lang(&config.general.language);
    let eff_theme = effective_theme_for(config);
    if !glass_settings_ui::show_legacy_migration_sheet(legacy_bytes, lang, &eff_theme) {
        return LegacyChoice::Declined;
    }
    match paths::migrate_and_cleanup_legacy_appdata(&legacy_dir, &cur_paths.data_dir) {
        Ok(rep) => {
            log_msg(
                LogLevel::Info,
                "migration",
                &format!(
                    "Migrated {} legacy file(s) ({} bytes verified); kept_conflicts={}; legacy_removed={}",
                    rep.copied_files,
                    rep.verified_bytes,
                    rep.kept_conflicts,
                    rep.removed_legacy_dir
                ),
            );
            if rep.imported_config {
                LegacyChoice::Imported(legacy_dir)
            } else {
                LegacyChoice::Kept(legacy_dir)
            }
        }
        Err(e) => {
            log_msg(
                LogLevel::Warn,
                "migration",
                &format!("Legacy AppData migration aborted safely: {e}"),
            );
            LegacyChoice::Nothing
        }
    }
}

pub(super) fn apply_legacy_choice(config: &mut AppConfig, choice: LegacyChoice) {
    match choice {
        LegacyChoice::Nothing => return,
        LegacyChoice::Declined => {}
        LegacyChoice::Imported(dir) | LegacyChoice::Kept(dir) => {
            config.rebase_paths(&dir, &paths::current_paths().data_dir);
        }
    }
    config.general.legacy_appdata_prompt_dismissed = true;
    if let Err(e) = config.save() {
        log_msg(
            LogLevel::Error,
            "migration",
            &format!("Config not saved after migration prompt: {e}"),
        );
    }
}
