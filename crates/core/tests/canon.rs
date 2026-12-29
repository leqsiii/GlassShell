//! Rules of `docs/PROJECT_CANON.md` that a test can check.

mod support;

use glass_core::spring::SpringConfig;
use glass_core::{footprint, UiLang};
use std::collections::BTreeSet;
use support::{read, repo, rust_files, without_tests};

/// What each crate may use. A new crate is added here on purpose, together with its layer.
const LAYERS: &[(&str, &[&str])] = &[
    ("core", &[]),
    ("gfx", &["core"]),
    ("win_shell", &["core"]),
    ("dock", &["core", "gfx", "win_shell"]),
    ("launchpad", &["core", "gfx", "win_shell"]),
    ("powertools", &["core", "gfx", "win_shell"]),
    ("settings_ui", &["core", "gfx", "win_shell"]),
    ("spotlight", &["core", "gfx", "win_shell"]),
    ("widgets", &["core", "gfx", "win_shell"]),
    ("topbar", &["core", "gfx", "win_shell", "powertools"]),
];

/// In a `src` folder of the workspace. The path above it does not count: a clone may live in `src`.
fn is_shipped(file: &std::path::Path) -> bool {
    file.strip_prefix(repo())
        .is_ok_and(|inside| inside.components().any(|c| c.as_os_str() == "src"))
}

/// Every `<open>"text"` in the shipped code of all crates.
fn literals_after(open: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for file in rust_files(&repo().join("crates")) {
        if !is_shipped(&file) {
            continue;
        }
        let src = read(&file);
        let code = without_tests(&src);
        for (at, _) in code.match_indices(open) {
            if let Some(rest) = code[at + open.len()..].trim_start().strip_prefix('"') {
                found.extend(rest.split_once('"').map(|(text, _)| text.to_owned()));
            }
        }
    }
    found
}

#[test]
fn crates_use_only_the_layers_below() {
    for entry in std::fs::read_dir(repo().join("crates")).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if name == "app" {
            continue;
        }
        let allowed = LAYERS
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("add `{name}` to LAYERS"))
            .1;
        for line in read(&entry.path().join("Cargo.toml")).lines() {
            let dep = line.split(['=', '.', ' ']).next().unwrap_or_default();
            if let Some(dep) = dep.strip_prefix("glass_") {
                assert!(allowed.contains(&dep), "`{name}` must not use `{dep}`");
            }
        }
    }
}

#[test]
fn every_text_exists_in_every_language() {
    let keys = glass_core::i18n_catalog::catalog_keys();
    let known: BTreeSet<&str> = keys.iter().copied().collect();
    assert_eq!(known.len(), keys.len(), "a key is listed twice");

    let mut wrong = Vec::new();
    for key in literals_after(".t(") {
        if key.contains('.') && !known.contains(key.as_str()) {
            wrong.push(format!("`{key}` is used but not in the catalog"));
        }
    }
    for key in keys {
        for lang in UiLang::ALL {
            let text = glass_core::i18n_catalog::translate(*lang, key).unwrap_or_default();
            if text.trim().is_empty() {
                wrong.push(format!("`{key}` is empty in {lang:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn everything_in_the_data_folder_is_in_the_footprint() {
    let manifest = footprint::collect_system_footprint(false, None);
    let mut names = literals_after("data_dir.join(");
    names.extend(literals_after("data_dir().join("));
    // Read once and moved into `Config` when an old flat folder is found.
    names.remove("config.toml");
    // Inside `Wallpapers`.
    names.remove("Custom");
    assert!(names.contains("Logs"), "the search finds nothing");
    for name in names {
        assert!(
            manifest.entries.iter().any(|e| {
                e.location
                    .rsplit(['\\', '/'])
                    .next()
                    .is_some_and(|last| last == name)
            }),
            "`{name}` is written to the data folder but `footprint.rs` does not list it"
        );
    }
}

fn spring_text(s: SpringConfig) -> String {
    let omega = s.stiffness.sqrt();
    let response = std::f32::consts::TAU / omega;
    format!("`{response:.2}s / {:.2}`", s.damping / (2.0 * omega))
}

/// The documents name the same numbers as the code.
#[test]
fn design_documents_match_the_code() {
    let docs = repo().join("docs/design");
    let motion = read(&docs.join("MOTION.md"));
    for (name, open, close) in [
        (
            "SPRING_SNAPPY",
            SpringConfig::SPRING_SNAPPY,
            SpringConfig::SPRING_SNAPPY_CLOSE,
        ),
        (
            "SPRING_DOCK_HIDE",
            SpringConfig::SPRING_DOCK_HIDE,
            SpringConfig::SPRING_DOCK_HIDE_CLOSE,
        ),
        (
            "SPRING_POPOVER",
            SpringConfig::SPRING_POPOVER,
            SpringConfig::SPRING_POPOVER_CLOSE,
        ),
        (
            "SPRING_MORPH",
            SpringConfig::SPRING_MORPH,
            SpringConfig::SPRING_MORPH_CLOSE,
        ),
        (
            "SPRING_SPACE",
            SpringConfig::SPRING_SPACE,
            SpringConfig::SPRING_SPACE_CLOSE,
        ),
    ] {
        let row = format!(
            "| `{name}` | {} | {} |",
            spring_text(open),
            spring_text(close)
        );
        assert!(motion.contains(&row), "MOTION.md section 5 needs {row}");
    }

    let source = read(&repo().join("crates/gfx/src/motion.rs"));
    let value = |name: &str| {
        let (_, rest) = source
            .split_once(&format!("pub const {name}: f32 = "))
            .unwrap_or_else(|| panic!("{name} is not in motion.rs"));
        let number = rest.split(';').next().unwrap_or_default();
        number.strip_suffix(".0").unwrap_or(number).to_owned()
    };
    for (row, names) in [
        (
            "`HOVER_IN_MS` / `HOVER_OUT_MS`",
            &["HOVER_IN_MS", "HOVER_OUT_MS"][..],
        ),
        (
            "`HOLD_TO_CONFIRM_DEFAULT_MS` / `_RELEASE_MS`",
            &["HOLD_TO_CONFIRM_DEFAULT_MS", "HOLD_TO_CONFIRM_RELEASE_MS"],
        ),
        (
            "`RECEDE_SCALE` / `LIFT_SCALE`",
            &["RECEDE_SCALE", "LIFT_SCALE"],
        ),
        ("`CARD_ENTER_SLIDE_DIP`", &["CARD_ENTER_SLIDE_DIP"]),
        ("`POPOVER_ENTER_SLIDE_DIP`", &["POPOVER_ENTER_SLIDE_DIP"]),
        (
            "`POPOVER_ENTER_SCALE` / `WINDOW_ENTER_SCALE`",
            &["POPOVER_ENTER_SCALE", "WINDOW_ENTER_SCALE"],
        ),
        (
            "`DIALOG_IN_MS` / `DIALOG_OUT_MS`",
            &["DIALOG_IN_MS", "DIALOG_OUT_MS"],
        ),
    ] {
        let numbers: Vec<String> = names.iter().map(|n| format!("`{}`", value(n))).collect();
        let row = format!("| {row} | {}", numbers.join(" / "));
        assert!(motion.contains(&row), "MOTION.md section 6 needs {row}");
    }

    let design = read(&docs.join("DESIGN.md"));
    let accent = glass_core::config::ThemeConfig::default()
        .accent_color
        .map(|c| (c * 255.0).round() as u8);
    for text in [
        format!("`R_HERO = {} DIP`", glass_core::R_HERO),
        format!("`R_POPOVER = {} DIP`", glass_core::R_POPOVER),
        format!("`R_WIDGET = {} DIP`", glass_core::R_WIDGET),
        format!("`R_WINDOW = {} DIP`", glass_core::R_WINDOW),
        format!("`R_COMPACT = {} DIP`", glass_core::R_COMPACT),
        format!("`Display {} (600)`", glass_core::T_DISPLAY),
        format!("`Page {} (600)`", glass_core::T_PAGE),
        format!("`Title {} (600)`", glass_core::T_TITLE),
        format!("`Body {} (400/500)`", glass_core::T_BODY),
        format!("`Secondary {}`", glass_core::T_SECONDARY),
        format!("`Caption {}`", glass_core::T_CAPTION),
        format!("`#{:02X}{:02X}{:02X}`", accent[0], accent[1], accent[2]),
        format!(
            "light `.{:.0}` / dark `.{:.0}`",
            glass_core::design::LIGHT_ADAPTIVE_CEILING * 100.0,
            glass_core::design::DARK_ADAPTIVE_CEILING * 100.0
        ),
    ] {
        assert!(design.contains(&text), "DESIGN.md needs {text}");
    }
}

/// Links between the documents, and the source files the canon names.
#[test]
fn links_in_the_documents_work() {
    let root = repo();
    for doc in [
        "docs/PROJECT_CANON.md",
        "docs/DESIGN_CODE.md",
        "docs/INTERFACE_LOGIC.md",
        "docs/CODEBASE_MAP.md",
        "docs/ARCHITECTURE.md",
        "docs/design/DESIGN.md",
        "docs/design/MOTION.md",
        "docs/design/PLATFORM.md",
    ] {
        let path = root.join(doc);
        let text = read(&path);
        for link in text.split("](").skip(1) {
            let target = link.split([')', '#']).next().unwrap_or_default();
            if target.is_empty() || target.contains("://") {
                continue;
            }
            assert!(
                path.with_file_name(target).exists(),
                "{doc}: the link to `{target}` is broken"
            );
        }
        if doc.ends_with("PROJECT_CANON.md") || doc.ends_with("DESIGN_CODE.md") {
            for quoted in text.split('`').skip(1).step_by(2) {
                if quoted.starts_with("crates/") && !quoted.contains(['<', '*', '{']) {
                    assert!(root.join(quoted).exists(), "{doc}: no file `{quoted}`");
                }
            }
        }
    }
}

/// `DESIGN_CODE.md` and `INTERFACE_LOGIC.md` are followed step by step, so a renamed function or a changed size there sends
/// the next feature to the wrong place.
#[test]
fn the_design_code_matches_the_source() {
    let doc = read(&repo().join("docs/DESIGN_CODE.md"));
    let logic = read(&repo().join("docs/INTERFACE_LOGIC.md"));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    let mut known = BTreeSet::new();
    for file in rust_files(&repo().join("crates")) {
        known.extend(read(&file).split(|c| !is_word(c)).map(str::to_owned));
    }
    let mut checked = 0;
    let mut wrong = Vec::new();
    // Every second part is a code block, and in the rest every second part is a code name.
    let texts = [&doc, &logic].map(|d| d.split("```").step_by(2));
    for text in texts.into_iter().flatten() {
        for quoted in text.split('`').skip(1).step_by(2) {
            if quoted.ends_with(".md") || !quoted.chars().all(|c| is_word(c) || ":.!".contains(c)) {
                continue;
            }
            for word in quoted.split(|c| !is_word(c)).filter(|w| !w.is_empty()) {
                checked += 1;
                if !known.contains(word) {
                    wrong.push(format!("`{quoted}`"));
                }
            }
        }
    }
    assert!(checked > 100, "the search finds nothing");
    assert!(
        wrong.is_empty(),
        "DESIGN_CODE.md or INTERFACE_LOGIC.md names what the code does not have: {}",
        wrong.join(", ")
    );

    use glass_core::design as d;
    for (name, value) in [
        ("R_HERO", d::R_HERO),
        ("R_POPOVER", d::R_POPOVER),
        ("R_WIDGET", d::R_WIDGET),
        ("R_WINDOW", d::R_WINDOW),
        ("R_COMPACT", d::R_COMPACT),
        ("R_KEYCAP", d::R_KEYCAP),
        ("T_DISPLAY", d::T_DISPLAY),
        ("T_PAGE", d::T_PAGE),
        ("T_TITLE", d::T_TITLE),
        ("T_BODY", d::T_BODY),
        ("T_SECONDARY", d::T_SECONDARY),
        ("T_CAPTION", d::T_CAPTION),
    ] {
        let text = format!("`{name}` {value}");
        assert!(doc.contains(&text), "DESIGN_CODE.md needs {text}");
    }
}

/// The shipped code of one source file.
/// The code of a file and of the modules in the folder with its name.
fn code_of(file: &str) -> String {
    let path = repo().join("crates").join(file);
    let mut code = without_tests(&read(&path)).to_owned();
    let modules = path.with_extension("");
    if modules.is_dir() {
        for module in rust_files(&modules) {
            code.push_str(without_tests(&read(&module)));
        }
    }
    code
}

/// A panel of the bar that takes the foreground makes the active app blink and the bar say
/// "Finder". `present_popup` shows it without that.
#[test]
fn bar_popups_leave_the_foreground_to_the_active_app() {
    for file in [
        "topbar/src/control_center.rs",
        "topbar/src/flyouts.rs",
        "topbar/src/power_menu.rs",
        "topbar/src/weather_flyout.rs",
    ] {
        let code = code_of(file);
        assert!(code.contains("present_popup(hwnd)"), "{file}");
        assert!(!code.contains(" SetForegroundWindow("), "{file}");
        // Without the foreground the key state of the thread is out of date: use `is_key_down`.
        assert!(!code.contains("GetKeyState("), "{file}");
    }
}

/// Black text on light glass over a dark app cannot be read, so floating glass picks its ink from
/// what lies under it.
#[test]
fn floating_glass_reads_what_lies_under_it() {
    for file in [
        "dock/src/preview.rs",
        "powertools/src/alt_tab.rs",
        "powertools/src/layout_indicator.rs",
        "powertools/src/notif_banner.rs",
        "powertools/src/quick_look.rs",
        "powertools/src/toast.rs",
        "spotlight/src/overlay.rs",
        "spotlight/src/start.rs",
        "topbar/src/control_center.rs",
        "topbar/src/flyouts.rs",
        "topbar/src/media_banner.rs",
        "topbar/src/power_menu.rs",
        "topbar/src/tray_tooltip.rs",
        "topbar/src/weather_flyout.rs",
    ] {
        let code = code_of(file);
        assert!(
            ["::sampled(", "over_backdrop(", "sample_screen("]
                .iter()
                .any(|call| code.contains(call)),
            "{file}"
        );
    }
}

/// The command queue waits while a popup or Settings is open. A theme picked there must still
/// reach the whole screen, under one cover.
#[test]
fn a_theme_picked_in_a_popup_covers_the_screen_first() {
    for file in ["topbar/src/control_center.rs", "topbar/src/flyouts.rs"] {
        let code = code_of(file);
        let start = code.find("fn toggle_theme_inline").expect(file);
        let body = &code[start..];
        let cover = body.find("cover_for_popup()").expect(file);
        let change = body.find("dark_mode = ").expect(file);
        assert!(cover < change, "{file}");
    }
}

/// `ResizeBuffers` empties the picture until the next frame, and the Top Bar blinked.
#[test]
fn a_window_never_blinks_when_it_changes_its_size() {
    for file in rust_files(&repo().join("crates")) {
        if is_shipped(&file) {
            let src = read(&file);
            assert!(
                !without_tests(&src).contains(".ResizeBuffers("),
                "{}",
                file.display()
            );
        }
    }
}

/// Reserving screen space waits for Explorer. Done inside a call to Explorer it never ends.
#[test]
fn a_display_change_never_waits_for_explorer_inside_another_wait() {
    for file in ["dock/src/window.rs", "topbar/src/bar.rs"] {
        assert!(
            code_of(file).contains("deferred::postpone_display_change(hwnd, msg, wparam)"),
            "{file}"
        );
    }
}

/// Reserving the space sends a settings change. A bar that answers it with a new reservation
/// keeps the shell busy for ever.
#[test]
fn a_settings_change_alone_does_not_reserve_the_space_again() {
    assert!(code_of("topbar/src/bar.rs")
        .contains("st.recompute_display_metrics(msg == WM_DISPLAYCHANGE);"));
    let dock = code_of("dock/src/window.rs");
    let arm = dock
        .find("WM_SETTINGCHANGE => {")
        .expect("the Dock handles it");
    assert!(dock[arm..].contains("if host.recompute_display_metrics(false) {"));
}

/// The Dock, the bar and the widgets hold copies that can be old. They report a change, `app` merges
/// it into the live config and writes it (`docs/INTERFACE_LOGIC.md`, section 4).
#[test]
fn only_the_owner_of_the_config_writes_it() {
    for crate_name in ["dock", "topbar", "widgets", "spotlight", "launchpad"] {
        for file in rust_files(&repo().join("crates").join(crate_name).join("src")) {
            let src = read(&file);
            for call in ["config.save()", "cfg.save()"] {
                assert!(
                    !without_tests(&src).contains(call),
                    "{} writes its own copy of the config: report ConfigChanged",
                    file.display()
                );
            }
        }
    }
}

/// Every dialog is the same opaque sheet (`docs/design/DESIGN.md`, section 2).
#[test]
fn no_dialog_is_glass() {
    let mut dialogs = 0;
    for file in rust_files(&repo().join("crates")) {
        let src = read(&file);
        let src = without_tests(&src);
        if !is_shipped(&file)
            || !src.contains("draw_dialog_frame(")
            || file.ends_with("gfx/src/components.rs")
        {
            continue;
        }
        dialogs += 1;
        assert!(
            src.contains("DesignTokens::solid_window("),
            "{} draws a dialog without the opaque tokens",
            file.display()
        );
        for glass in [
            "DesignTokens::from_theme(",
            "DesignTokens::sampled(",
            "RoundedBlurBackdrop",
            "GlassBackdropWindow",
        ] {
            assert!(!src.contains(glass), "{} uses {glass}", file.display());
        }
    }
    assert!(dialogs >= 10, "only {dialogs} dialogs found");
}

/// `taskkill` closes the visible windows. The shell quits then, it does not go on without a bar.
#[test]
fn closing_a_visible_shell_window_quits_the_shell() {
    for file in [
        "dock/src/window.rs",
        "topbar/src/bar.rs",
        "topbar/src/standalone_island.rs",
        "widgets/src/manager.rs",
    ] {
        assert!(code_of(file).contains("quits_on_close(msg)"), "{file}");
    }
}

/// Text, display and mono: the three families with their fallbacks are chosen in one place.
#[test]
fn font_families_are_named_in_one_place() {
    for file in rust_files(&repo().join("crates")) {
        if !is_shipped(&file) || file.ends_with("gfx/src/surface.rs") {
            continue;
        }
        let src = read(&file);
        for name in ["\"Segoe UI", "\"Cascadia", "CreateTextFormat("] {
            assert!(
                !without_tests(&src).contains(name),
                "{} picks its own font: use `create_font_ex`",
                file.display()
            );
        }
    }
}
