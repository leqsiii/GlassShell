use glass_core::{AppConfig, PinnedApp, Spring, SpringConfig};
use glass_win_shell::{
    detect_os_lang, expand_cmd_env_vars, extract_process_start_exe, game_store_launcher_family,
    has_scoping_launch_args, has_store_game_launch_args, is_generic_launcher_exe_name,
    lookup_cached_exe_display_name, lookup_shortcut_by_aumid, lookup_shortcut_by_exe,
    lookup_shortcut_by_squirrel_exe, parse_command_line_exe_and_args, resolve_app_aumid_for_exe,
    split_cmd_tokens, WindowInfo,
};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockItemKind {
    StartMenu,
    Launchpad,
    Search,
    Pinned {
        path: String,
        args: String,
        aumid: Option<String>,
    },
    RunningApp {
        exe_path: String,
    },
    Calendar,
    MinimizedWindow {
        hwnd: isize,
        exe_path: String,
    },
    Separator,
    UserSeparator {
        pinned_idx: usize,
    },
    RecycleBin,
}

#[derive(Debug, Clone)]
pub struct DockItem {
    pub id: String,
    pub label: String,
    pub kind: DockItemKind,
    pub icon_key: String,
    pub windows: Vec<WindowInfo>,
    pub size_spring: Spring,
    pub bounce_spring: Spring,
    pub layout_cx: f32,
    pub layout_bottom: f32,
    pub layout_size: f32,
}

impl DockItem {
    pub fn is_running(&self) -> bool {
        !self.windows.is_empty()
    }

    pub fn is_active(&self) -> bool {
        self.windows.iter().any(|w| w.is_active)
    }

    /// Open, but with nothing on screen.
    pub fn is_minimized(&self) -> bool {
        self.is_running() && self.windows.iter().all(|w| w.is_minimized)
    }

    /// State the mark under the icon shows: 0 closed, 1 minimized, 2 open, 3 in front.
    fn mark_level(&self) -> f32 {
        if !self.is_running() || matches!(self.kind, DockItemKind::MinimizedWindow { .. }) {
            0.0
        } else if self.is_active() {
            3.0
        } else if self.is_minimized() {
            1.0
        } else {
            2.0
        }
    }

    pub fn is_separator(&self) -> bool {
        matches!(
            self.kind,
            DockItemKind::Separator | DockItemKind::UserSeparator { .. }
        )
    }

    /// The window a click goes to. One of another virtual desktop only if none is on this one.
    pub fn primary_hwnd(&self) -> Option<isize> {
        self.windows
            .iter()
            .min_by_key(|w| (!w.is_active, w.on_other_desktop, w.is_minimized))
            .map(|w| w.hwnd)
    }

    /// The window after the active one, if the app has several on this virtual desktop.
    pub fn next_window_here(&self) -> Option<isize> {
        let here: Vec<&WindowInfo> = self
            .windows
            .iter()
            .filter(|w| !w.on_other_desktop)
            .collect();
        let active = here.iter().position(|w| w.is_active)?;
        (here.len() > 1).then(|| here[(active + 1) % here.len()].hwnd)
    }
}

pub struct DockLayoutMetrics {
    pub pill_left: f32,
    pub pill_top: f32,
    pub pill_width: f32,
    pub pill_height: f32,
}

/// Computes the concentric inner icon corner radius from the outer Dock pill radius,
/// edge padding, and icon size (`R_outer = R_inner + padding`, clamped to `[4.0, icon_size * 0.36]`).
pub fn concentric_inner_radius(outer_radius: f32, edge_padding: f32, icon_size: f32) -> f32 {
    (outer_radius - edge_padding).clamp(4.0, (icon_size * 0.36).max(4.0))
}

/// Width of a separator, in DIP.
const SEPARATOR_WIDTH: f32 = 14.0;

/// Smallest share of the configured size the icons shrink to on a full Dock.
const MIN_FIT_SCALE: f32 = 0.35;

/// Dock measures in use, in DIP: the configured ones, or smaller when the icons don't fit the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockFit {
    pub icon_size: f32,
    pub max_icon_size: f32,
    pub icon_spacing: f32,
    pub magnification_range: f32,
    pub padding_y: f32,
    pub bottom_margin: f32,
}

pub struct DockModel {
    pub config: AppConfig,
    /// Widest the Dock may get on its screen, in DIP.
    pub available_width: f32,
    pub items: Vec<DockItem>,
    pub hovered_index: Option<usize>,
    pub pressed_index: Option<usize>,
    pub mouse_x: Option<f32>,
    /// `mouse_x` after a short low-pass: whole-pixel cursor steps never reach the wave.
    wave_x: Option<f32>,
    pub drop_hover_x: Option<f32>,
    pub dragging_pinned_idx: Option<usize>,
    pub drag_cursor_x: Option<f32>,
    pub preview_visible: bool,
    pub tooltip_alpha: Spring,
    pub tooltip_index: Option<usize>,
    /// Item id and level (`None`: no sound) shown in place of its tooltip while the pointer
    /// stays on it.
    pub volume_note: Option<(String, Option<f32>)>,
    /// The bar of that read-out, gliding to the new level.
    pub volume_fill: Spring,
    pub visible_slide: Spring,
    pub hover_envelope: Spring,
    pub cursor_prism: Spring,
    pub cursor_prism_x: Spring,
    pub last_prism_x: Option<f32>,
    pub drop_target_item_idx: Option<usize>,
    pub media_playing: bool,
    pub menu_locked: bool,
    pub is_fullscreen_hidden: bool,
    initial_sync_done: bool,
    /// Animated `mark_level` by item id; an item that was never open has none.
    marks: HashMap<String, Spring>,
}

fn normalize_full_path(path: &str) -> String {
    expand_cmd_env_vars(path.trim())
        .trim()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn normalize_exe_basename(path: &str) -> String {
    let lower = normalize_full_path(path);
    Path::new(&lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&lower)
        .to_string()
}

fn normalize_args(args: &str) -> String {
    split_cmd_tokens(args).join(" ").to_ascii_lowercase()
}

fn non_empty_trimmed_opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn exe_stem_from_key(key: &str) -> String {
    let stripped = key
        .strip_prefix("exe:")
        .or_else(|| key.strip_prefix("aumid:"))
        .or_else(|| key.strip_prefix("cmd:"))
        .unwrap_or(key);
    let head = stripped.split('|').next().unwrap_or(stripped);
    let fname = Path::new(head)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(head);
    fname.strip_suffix(".exe").unwrap_or(fname).to_string()
}

fn is_shell_icon_host(exe_lower: &str) -> bool {
    is_generic_launcher_exe_name(exe_lower)
        || matches!(
            exe_lower,
            "explorer.exe" | "shell32.dll" | "imageres.dll" | "applicationframehost.exe"
        )
}

fn is_packaged_app_window(w: &WindowInfo) -> bool {
    if !w.aumid.contains('!') {
        return false;
    }
    let norm = normalize_full_path(&w.exe_path);
    norm.ends_with("applicationframehost.exe")
        || norm.contains(r"\windowsapps\")
        || norm.contains(r"\windows\systemapps\")
        || norm.contains(r"\windows\immersivecontrolpanel\")
}

/// Resolves the canonical Dock label, icon key, and `PinnedApp` payload for a live window using
/// Windows Shell identity (`PKEY_AppUserModel_ID`, `RelaunchCommand`, packaged AUMID, and the
/// cached Start Menu shortcut index) with zero hardcoded app lists.
pub fn resolve_canonical_window_app(w: &WindowInfo) -> (String, String, PinnedApp) {
    let pretty_exe_fallback = || {
        if w.exe_name.eq_ignore_ascii_case("explorer") {
            "Finder".to_string()
        } else if !w.relaunch_display_name.trim().is_empty() {
            w.relaunch_display_name.trim().to_string()
        } else if let Some(ver_name) = lookup_cached_exe_display_name(&w.exe_path) {
            ver_name
        } else {
            w.exe_name.clone()
        }
    };

    if !w.aumid.trim().is_empty() {
        if let Some(sc) = lookup_shortcut_by_aumid(&w.aumid) {
            let launch_path = if !sc.target_path.is_empty() {
                sc.target_path.clone()
            } else {
                sc.lnk_path.clone()
            };
            let icon_key = sc
                .icon_path
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| launch_path.clone());
            let pin = PinnedApp {
                name: sc.name.clone(),
                path: launch_path,
                args: sc.args,
                icon_path: sc.icon_path,
                aumid: sc.aumid.or_else(|| non_empty_trimmed_opt(&w.aumid)),
            };
            return (sc.name, icon_key, pin);
        }
        if is_packaged_app_window(w) {
            let shell_uri = format!("shell:AppsFolder\\{}", w.aumid.trim());
            let label = pretty_exe_fallback();
            let pin = PinnedApp {
                name: label.clone(),
                path: shell_uri.clone(),
                args: String::new(),
                icon_path: Some(shell_uri.clone()),
                aumid: Some(w.aumid.trim().to_string()),
            };
            return (label, shell_uri, pin);
        }
    }

    if let Some((relaunch_exe, relaunch_args)) =
        parse_command_line_exe_and_args(&w.relaunch_command)
    {
        let sc_opt = (!has_scoping_launch_args(&relaunch_args))
            .then(|| lookup_shortcut_by_exe(&relaunch_exe))
            .flatten();
        let label = if let Some(ref sc) = sc_opt {
            sc.name.clone()
        } else {
            pretty_exe_fallback()
        };
        let icon_key = sc_opt
            .as_ref()
            .and_then(|s| s.icon_path.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| relaunch_exe.clone());
        let aumid = non_empty_trimmed_opt(&w.aumid)
            .or_else(|| sc_opt.as_ref().and_then(|s| s.aumid.clone()));
        let pin = PinnedApp {
            name: label.clone(),
            path: relaunch_exe,
            args: relaunch_args,
            icon_path: sc_opt.and_then(|s| s.icon_path),
            aumid,
        };
        return (label, icon_key, pin);
    }

    if !w.exe_path.trim().is_empty() {
        if let Some(sc) = lookup_shortcut_by_exe(&w.exe_path) {
            let label = if normalize_exe_basename(&sc.target_path) == "explorer.exe" {
                "Finder".to_string()
            } else {
                sc.name.clone()
            };
            let icon_key = sc
                .icon_path
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sc.target_path.clone());
            let pin = PinnedApp {
                name: label.clone(),
                path: sc.target_path,
                args: sc.args,
                icon_path: sc.icon_path,
                aumid: sc.aumid.or_else(|| non_empty_trimmed_opt(&w.aumid)),
            };
            return (label, icon_key, pin);
        }
    }

    let label = pretty_exe_fallback();
    let icon_key = if !w.exe_path.trim().is_empty() {
        w.exe_path.clone()
    } else {
        format!("hwnd:{}", w.hwnd)
    };
    let pin = PinnedApp {
        name: label.clone(),
        path: w.exe_path.clone(),
        args: String::new(),
        icon_path: None,
        aumid: non_empty_trimmed_opt(&w.aumid),
    };
    (label, icon_key, pin)
}

/// Computes the canonical grouping key for a live window using Windows Shell identity:
/// `PKEY_AppUserModel_ID` / packaged AUMID -> `PKEY_AppUserModel_RelaunchCommand` ->
/// canonical full executable path -> HWND fallback.
pub fn window_group_key(w: &WindowInfo) -> String {
    let aumid = w.aumid.trim();
    if !aumid.is_empty() {
        return format!("aumid:{}", aumid.to_ascii_lowercase());
    }
    if let Some((relaunch_exe, relaunch_args)) =
        parse_command_line_exe_and_args(&w.relaunch_command)
    {
        let exe_norm = normalize_full_path(&relaunch_exe);
        let fname = normalize_exe_basename(&exe_norm);
        let args_norm = normalize_args(&relaunch_args);
        if is_generic_launcher_exe_name(&fname) || has_scoping_launch_args(&args_norm) {
            if let Some(sq) = extract_process_start_exe(&relaunch_args) {
                return format!("sq:{sq}");
            }
            return format!("cmd:{exe_norm}|{args_norm}");
        }
        return format!("exe:{exe_norm}");
    }
    if !w.exe_path.trim().is_empty() {
        return format!("exe:{}", normalize_full_path(&w.exe_path));
    }
    format!("hwnd:{}", w.hwnd)
}

/// Resolves a pinned app's effective Windows `AppUserModelId` without touching disk:
/// explicit `PinnedApp.aumid` -> `shell:AppsFolder\` suffix -> cached Start Menu shortcut index
/// (only for unscoped `.exe` or Squirrel `--processStart` pins).
fn pinned_effective_aumid(pinned: &PinnedApp) -> Option<String> {
    if let Some(ref a) = pinned.aumid {
        let trimmed = a.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_ascii_lowercase());
        }
    }
    let low_path = pinned.path.trim().to_ascii_lowercase();
    if let Some(suffix) = low_path.strip_prefix("shell:appsfolder\\") {
        let trimmed = suffix.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(sq_exe) = extract_process_start_exe(&pinned.args) {
        if let Some(a) = lookup_shortcut_by_squirrel_exe(&sq_exe).and_then(|s| s.aumid) {
            return Some(a.to_ascii_lowercase());
        }
    }
    if low_path.ends_with(".exe") && !has_scoping_launch_args(&pinned.args) {
        let fname = normalize_exe_basename(&low_path);
        if !is_generic_launcher_exe_name(&fname) {
            if let Some(a) = resolve_app_aumid_for_exe(&pinned.path) {
                return Some(a.to_ascii_lowercase());
            }
        }
    }
    None
}

/// The `AppUserModelId` whose Jump List belongs to this Dock item.
pub(crate) fn dock_item_aumid(item: &DockItem) -> Option<String> {
    if let DockItemKind::Pinned { path, args, aumid } = &item.kind {
        let pin = PinnedApp {
            name: String::new(),
            path: path.clone(),
            args: args.clone(),
            icon_path: None,
            aumid: aumid.clone(),
        };
        if let Some(id) = pinned_effective_aumid(&pin) {
            return Some(id);
        }
    }
    let from_window = item
        .windows
        .first()
        .and_then(|w| resolve_canonical_window_app(w).2.aumid);
    from_window.or_else(|| {
        // Explorer often sets no id on its windows; this is the one Windows files them under.
        let path = match &item.kind {
            DockItemKind::Pinned { path, args, .. } if args.trim().is_empty() => path,
            DockItemKind::RunningApp { exe_path } => exe_path,
            _ => return None,
        };
        (normalize_exe_basename(&path.to_ascii_lowercase()).trim_end_matches(".exe") == "explorer")
            .then(|| "Microsoft.Windows.Explorer".to_string())
    })
}

fn aumids_conflict(pin_aumid: Option<&str>, win_aumid: &str) -> bool {
    let w = win_aumid.trim();
    match (pin_aumid.map(str::trim).filter(|s| !s.is_empty()), w) {
        (Some(p), w) if !w.is_empty() => !p.eq_ignore_ascii_case(w),
        _ => false,
    }
}

/// Computes a stable identity key for a `PinnedApp` so deduplication, pinning, and unpinning
/// cleanly separate UWP/Store apps, browser PWAs, store game shortcuts, and Squirrel launchers.
pub fn pinned_identity_key(entry: &PinnedApp) -> String {
    if entry.is_separator() {
        return String::new();
    }
    if let Some(ref aumid) = entry.aumid {
        let a = aumid.trim().to_ascii_lowercase();
        if !a.is_empty() {
            return format!("aumid:{a}");
        }
    }
    let low_path = normalize_full_path(&entry.path);
    if let Some(suffix) = low_path.strip_prefix("shell:appsfolder\\") {
        let a = suffix.trim();
        if !a.is_empty() {
            return format!("aumid:{a}");
        }
    }
    if let Some(target_exe) = extract_process_start_exe(&entry.args) {
        return format!("sq:{target_exe}");
    }
    let args_norm = normalize_args(&entry.args);
    if low_path.ends_with(".exe") {
        let fname = normalize_exe_basename(&low_path);
        if is_generic_launcher_exe_name(&fname) || has_scoping_launch_args(&args_norm) {
            format!("host:{low_path}|{args_norm}")
        } else {
            format!("exe:{low_path}")
        }
    } else if args_norm.is_empty() {
        format!("path:{low_path}")
    } else {
        format!("path:{low_path}|{args_norm}")
    }
}

/// Checks whether two `PinnedApp` entries refer to the same underlying Windows application,
/// even when one entry was saved as a legacy bare `.exe` (`aumid: None`) and the other comes
/// from a `.lnk` / Launchpad shortcut carrying an explicit `aumid: Some(...)`.
pub fn pinned_entries_match(a: &PinnedApp, b: &PinnedApp) -> bool {
    if a.is_separator() || b.is_separator() {
        return false;
    }
    let ka = pinned_identity_key(a);
    let kb = pinned_identity_key(b);
    if !ka.is_empty() && ka == kb {
        return true;
    }

    let eff_a = pinned_effective_aumid(a);
    let eff_b = pinned_effective_aumid(b);
    if let (Some(ref aa), Some(ref bb)) = (&eff_a, &eff_b) {
        return aa.eq_ignore_ascii_case(bb);
    }

    let path_a = normalize_full_path(&a.path);
    let path_b = normalize_full_path(&b.path);
    let args_a = normalize_args(&a.args);
    let args_b = normalize_args(&b.args);
    let scope_a = has_scoping_launch_args(&args_a);
    let scope_b = has_scoping_launch_args(&args_b);

    let sq_a = extract_process_start_exe(&a.args);
    let sq_b = extract_process_start_exe(&b.args);
    if let (Some(sa), Some(sb)) = (&sq_a, &sq_b) {
        return sa == sb;
    }
    if let Some(ref sa) = sq_a {
        if path_b.ends_with(".exe") && !scope_b && normalize_exe_basename(&path_b) == *sa {
            return true;
        }
    }
    if let Some(ref sb) = sq_b {
        if path_a.ends_with(".exe") && !scope_a && normalize_exe_basename(&path_a) == *sb {
            return true;
        }
    }

    if path_a.ends_with(".exe") && path_b == path_a {
        let fname = normalize_exe_basename(&path_a);
        if is_generic_launcher_exe_name(&fname) {
            return !args_a.is_empty() && args_a == args_b;
        }
        return args_a == args_b || (!scope_a && !scope_b);
    }

    false
}

/// Builds the full set of Launchpad `launch_path` strings corresponding to currently pinned Dock
/// items (covering resolved `.exe` paths, original `.lnk` paths, `shell:AppsFolder\<AUMID>`, and
/// cached Start Menu shortcuts) so Launchpad's `is_pinned` badge stays 100% accurate.
pub fn collect_dock_pinned_launchpad_keys(pinned_apps: &[PinnedApp]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(pinned_apps.len() * 2);
    let mut push_unique = |s: &str| {
        let trimmed = s.trim();
        if !trimmed.is_empty() && !out.iter().any(|e| e.eq_ignore_ascii_case(trimmed)) {
            out.push(trimmed.to_string());
        }
    };
    for p in pinned_apps {
        if p.is_separator() {
            continue;
        }
        push_unique(&p.path);
        let expanded_path = expand_cmd_env_vars(&p.path);
        push_unique(&expanded_path);
        if let Some(ref ic) = p.icon_path {
            let ic_low = ic.trim().to_ascii_lowercase();
            if ic_low.ends_with(".lnk")
                || ic_low.ends_with(".url")
                || ic_low.ends_with(".appref-ms")
                || ic_low.starts_with("shell:appsfolder\\")
            {
                push_unique(ic);
            }
        }
        if let Some(aumid) = pinned_effective_aumid(p) {
            push_unique(&format!("shell:AppsFolder\\{aumid}"));
            if let Some(sc) = lookup_shortcut_by_aumid(&aumid) {
                push_unique(&sc.lnk_path);
                push_unique(&sc.target_path);
            }
        }
        if let Some(sq) = extract_process_start_exe(&p.args) {
            if let Some(sc) = lookup_shortcut_by_squirrel_exe(&sq) {
                push_unique(&sc.lnk_path);
            }
        } else if expanded_path.to_ascii_lowercase().ends_with(".exe")
            && !has_scoping_launch_args(&p.args)
        {
            if let Some(sc) = lookup_shortcut_by_exe(&expanded_path) {
                push_unique(&sc.lnk_path);
            }
        }
    }
    out
}

/// Pass 1 authoritative match (exact AUMID, exact `RelaunchCommand`, or exact executable identity)
/// strictly enforcing conflicting-AUMID and scoping-arg boundaries.
fn pinned_matches_group_exact(
    pinned: &PinnedApp,
    pin_aumid: Option<&str>,
    sample: &WindowInfo,
) -> bool {
    let win_aumid = sample.aumid.trim();
    if let Some(pa) = pin_aumid {
        if !win_aumid.is_empty() {
            return pa.eq_ignore_ascii_case(win_aumid);
        }
    }

    let low_path = normalize_full_path(&pinned.path);
    let pin_args_norm = normalize_args(&pinned.args);
    let pin_has_scoping = has_scoping_launch_args(&pin_args_norm);

    if let Some((relaunch_exe, relaunch_args)) =
        parse_command_line_exe_and_args(&sample.relaunch_command)
    {
        let r_exe_norm = normalize_full_path(&relaunch_exe);
        let r_args_norm = normalize_args(&relaunch_args);
        let r_has_scoping = has_scoping_launch_args(&r_args_norm);

        if low_path.ends_with(".exe")
            && r_exe_norm == low_path
            && (r_args_norm == pin_args_norm || (!r_has_scoping && !pin_has_scoping))
        {
            return true;
        }
        if let (Some(pin_sq), Some(win_sq)) = (
            extract_process_start_exe(&pinned.args),
            extract_process_start_exe(&relaunch_args),
        ) {
            if pin_sq == win_sq {
                return true;
            }
        }
        // If the window explicitly declares scoping args (e.g. browser PWA `--app-id=...`),
        // never let an unscoped pin steal it via bare exe filename below.
        if r_has_scoping && !pin_has_scoping {
            return false;
        }
    }

    if !low_path.ends_with(".exe") {
        return false;
    }

    // Store game shortcuts like `steam.exe -applaunch 730` must never match the store client itself.
    if game_store_launcher_family(&low_path).is_some() && has_store_game_launch_args(&pin_args_norm)
    {
        return false;
    }

    // Squirrel pins (`Update.exe --processStart Discord.exe`) match the versioned target exe name.
    if let Some(target_exe) = extract_process_start_exe(&pinned.args) {
        let win_fname = normalize_exe_basename(&sample.exe_path);
        return !win_fname.is_empty() && win_fname == target_exe;
    }

    if pin_has_scoping {
        return false;
    }

    let win_exe_norm = normalize_full_path(&sample.exe_path);
    if win_exe_norm.is_empty() {
        return false;
    }
    if win_exe_norm == low_path {
        return true;
    }

    // Windows 11 execution-alias compatibility (e.g. `System32\notepad.exe` launching
    // `WindowsApps\Microsoft.WindowsNotepad_...\Notepad.exe`): allow basename match only when
    // neither side carries a conflicting AUMID or scoping args, and the exe isn't a generic host.
    let pin_fname = normalize_exe_basename(&low_path);
    let win_fname = normalize_exe_basename(&win_exe_norm);
    !is_generic_launcher_exe_name(&pin_fname) && pin_fname == win_fname
}

/// Pass 2 conservative fallback for legacy `.lnk`/`.appref-ms`/`shell:AppsFolder\` entries
/// without explicit AUMID metadata, plus same-family helper pairing (e.g. `steam.exe` <->
/// `steamwebhelper.exe`) ONLY when the running window exposes no explicit AUMID or RelaunchCommand.
fn pinned_matches_group_fallback(
    pinned: &PinnedApp,
    pin_aumid: Option<&str>,
    group_key: &str,
    sample: &WindowInfo,
) -> bool {
    if aumids_conflict(pin_aumid, &sample.aumid) {
        return false;
    }
    let low_path = normalize_full_path(&pinned.path);
    let pin_args_low = pinned.args.trim().to_ascii_lowercase();
    let pin_has_scoping = has_scoping_launch_args(&pin_args_low);

    if let Some((_, relaunch_args)) = parse_command_line_exe_and_args(&sample.relaunch_command) {
        if has_scoping_launch_args(&relaunch_args) && !pin_has_scoping {
            return false;
        }
    }

    // 2a. Exact store-client UI/helper fallback (ONLY when neither AUMID nor RelaunchCommand
    // matched and the window has no explicit identity of its own — never absorbs any game!).
    if low_path.ends_with(".exe")
        && !has_store_game_launch_args(&pin_args_low)
        && sample.aumid.trim().is_empty()
        && sample.relaunch_command.trim().is_empty()
    {
        if let Some(pin_fam) = game_store_launcher_family(&low_path) {
            if game_store_launcher_family(&sample.exe_path) == Some(pin_fam) {
                return true;
            }
        }
    }

    // 2b. Non-shell icon_path `.exe` match (for legacy shortcut pins without target AUMID).
    if !pin_has_scoping {
        if let Some(ref ic) = pinned.icon_path {
            let ic_low = normalize_full_path(ic);
            if ic_low.ends_with(".exe") {
                let ic_exe = normalize_exe_basename(&ic_low);
                let win_exe = normalize_exe_basename(&sample.exe_path);
                if !is_shell_icon_host(&ic_exe) && !win_exe.is_empty() && ic_exe == win_exe {
                    return true;
                }
            }
        }
    }

    // 2c. Legacy `.lnk` / `.appref-ms` / `shell:AppsFolder\` name fallback.
    let is_shortcut_or_aumid = low_path.ends_with(".lnk")
        || low_path.ends_with(".appref-ms")
        || low_path.starts_with("shell:appsfolder\\");
    if is_shortcut_or_aumid && !pin_has_scoping {
        let g_stem = alnum_lower(&exe_stem_from_key(group_key));
        let w_name = alnum_lower(&sample.exe_name);
        let p_name = alnum_lower(&pinned.name);
        if g_stem.len() >= 3 && (p_name == g_stem || (!w_name.is_empty() && p_name == w_name)) {
            return true;
        }
        if low_path.ends_with(".lnk") {
            let l_stem = Path::new(&low_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(alnum_lower)
                .unwrap_or_default();
            if g_stem.len() >= 3 && l_stem == g_stem {
                return true;
            }
        }
        if low_path.starts_with("shell:appsfolder\\") && g_stem.len() >= 4 {
            let suffix = &low_path["shell:appsfolder\\".len()..];
            let matched_token = suffix
                .split(|c: char| !c.is_alphanumeric())
                .filter(|t| !t.is_empty())
                .any(|tok| alnum_lower(tok) == g_stem);
            if matched_token {
                return true;
            }
        }
    }
    false
}

/// Time constant of the cursor low-pass that drives the magnification wave.
const WAVE_SMOOTH_SECS: f32 = 0.022;
/// How late the wave locks to the cursor while the Dock is still opening up.
const FOLLOW_POWER: i32 = 2;

impl DockModel {
    pub fn new(config: AppConfig) -> Self {
        let slide_cfg = SpringConfig::scaled_dock_hide(
            config.dock.slide_speed * config.animations.effective_intensity(),
            false,
        );
        let mut model = Self {
            config,
            items: Vec::new(),
            hovered_index: None,
            pressed_index: None,
            mouse_x: None,
            wave_x: None,
            drop_hover_x: None,
            dragging_pinned_idx: None,
            drag_cursor_x: None,
            preview_visible: false,
            tooltip_alpha: Spring::new(0.0, glass_gfx::popover_spring(true)),
            tooltip_index: None,
            volume_note: None,
            volume_fill: Spring::new(0.0, glass_gfx::popover_spring(true)),
            visible_slide: Spring::new(0.0, slide_cfg),
            available_width: f32::INFINITY,
            hover_envelope: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            cursor_prism: Spring::new(0.0, SpringConfig::POINTER_LIGHT),
            cursor_prism_x: Spring::new(0.0, SpringConfig::POINTER_LIGHT_X),
            last_prism_x: None,
            drop_target_item_idx: None,
            media_playing: false,
            menu_locked: false,
            is_fullscreen_hidden: false,
            initial_sync_done: false,
            marks: HashMap::new(),
        };
        model.sync_windows(&[]);
        model.initial_sync_done = true;
        model
    }

    /// Synchronizes live Windows apps into Dock items with **stable horizontal ordering**
    /// (never reshuffling unpinned icons when Z-order/focus changes).
    /// Returns `true` only if visible items, running/active state, or window counts changed.
    pub fn sync_windows(&mut self, live_windows: &[WindowInfo]) -> bool {
        let prev_sig: Vec<(String, String, String, bool, bool, usize)> = self
            .items
            .iter()
            .map(|it| {
                (
                    it.id.clone(),
                    it.label.clone(),
                    it.icon_key.clone(),
                    it.is_running(),
                    it.is_active(),
                    it.windows.len(),
                )
            })
            .collect();

        // Remember previous visual order for unpinned running apps & minimized tiles so
        // EnumWindows Z-order fluctuations never cause icons to jump or twitch!
        let prev_run_order: Vec<String> = self
            .items
            .iter()
            .filter_map(|it| it.id.strip_prefix("run:").map(|s| s.to_string()))
            .collect();
        let prev_min_order: Vec<isize> = self
            .items
            .iter()
            .filter_map(|it| match it.kind {
                DockItemKind::MinimizedWindow { hwnd, .. } => Some(hwnd),
                _ => None,
            })
            .collect();

        let old_springs: HashMap<String, (Spring, Spring)> = self
            .items
            .iter()
            .map(|item| (item.id.clone(), (item.size_spring, item.bounce_spring)))
            .collect();

        // Keep the previous frame's layout anchors so a window event burst during app startup
        // does not reset magnification/hover/preview geometry to zero for surviving items.
        let old_layout: HashMap<String, (f32, f32, f32)> = self
            .items
            .iter()
            .map(|item| {
                (
                    item.id.clone(),
                    (item.layout_cx, item.layout_bottom, item.layout_size),
                )
            })
            .collect();
        let old_run_hwnds: HashMap<String, Vec<isize>> = self
            .items
            .iter()
            .filter_map(|it| {
                if !matches!(it.kind, DockItemKind::RunningApp { .. }) {
                    return None;
                }
                let key = it.id.strip_prefix("run:")?.to_string();
                Some((key, it.windows.iter().map(|w| w.hwnd).collect()))
            })
            .collect();

        let base_size = self.fit().icon_size;

        let mut groups: HashMap<String, Vec<WindowInfo>> = HashMap::new();
        let mut live_group_order: Vec<String> = Vec::new();

        for w in live_windows {
            let key = window_group_key(w);
            if !groups.contains_key(&key) {
                live_group_order.push(key.clone());
            }
            groups.entry(key).or_default().push(w.clone());
        }

        // A starting app can change its shell identity key (`hwnd:`/`exe:` -> `aumid:`/`cmd:`).
        // Reuse the previous RunningApp id when the group still holds one of its hwnds so order,
        // springs and layout survive the key transition, and never duplicate an old id.
        let mut key_aliases: HashMap<String, String> = HashMap::new();
        let mut aliased_old_keys: HashMap<String, bool> = HashMap::new();
        for old_k in &prev_run_order {
            if groups.contains_key(old_k) || aliased_old_keys.contains_key(old_k) {
                continue;
            }
            let Some(hwnds) = old_run_hwnds.get(old_k) else {
                continue;
            };
            let matched = live_group_order.iter().find(|k| {
                !prev_run_order.contains(k)
                    && !key_aliases.contains_key(*k)
                    && groups
                        .get(*k)
                        .is_some_and(|ws| ws.iter().any(|w| hwnds.contains(&w.hwnd)))
            });
            if let Some(k) = matched {
                key_aliases.insert(k.clone(), old_k.clone());
                aliased_old_keys.insert(old_k.clone(), true);
            }
        }

        // Preserve existing order first, append genuinely new apps at the end
        let mut group_order: Vec<String> = Vec::with_capacity(live_group_order.len());
        for old_k in &prev_run_order {
            if groups.contains_key(old_k) {
                if !group_order.contains(old_k) {
                    group_order.push(old_k.clone());
                }
            } else if let Some(k) = live_group_order.iter().find(|k| {
                !group_order.contains(*k)
                    && key_aliases.get(*k).map_or(k.as_str(), String::as_str) == old_k
            }) {
                group_order.push(k.clone());
            }
        }
        for k in live_group_order {
            if !group_order.contains(&k) {
                group_order.push(k);
            }
        }

        let mut new_items: Vec<DockItem> = Vec::new();
        let mut consumed_keys: HashMap<String, bool> = HashMap::new();

        let animate_new = self.initial_sync_done;
        let make_springs = |id: &str| -> (Spring, Spring) {
            if let Some(&(s, b)) = old_springs.get(id) {
                (s, b)
            } else {
                let mut sz = Spring::new(
                    if animate_new {
                        base_size * 0.45
                    } else {
                        base_size
                    },
                    SpringConfig::MACOS_MAGNIFY,
                );
                sz.set_target(base_size);
                (sz, Spring::new(0.0, SpringConfig::MACOS_BOUNCE))
            }
        };

        let lang = detect_os_lang(&self.config.general.language);

        // 0a. Start Menu button (leftmost, matching user's screenshot)
        if self.config.dock.show_start_button {
            let (s, b) = make_springs("sys:start");
            new_items.push(DockItem {
                id: "sys:start".to_string(),
                label: lang.t("dock.start_menu").to_string(),
                kind: DockItemKind::StartMenu,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 0b. Launchpad button (second from left, matching user's screenshot)
        if self.config.dock.show_launchpad_button {
            let (s, b) = make_springs("sys:launchpad");
            new_items.push(DockItem {
                id: "sys:launchpad".to_string(),
                label: lang.t("set.launchpad_title").to_string(),
                kind: DockItemKind::Launchpad,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 0c. Spotlight Search button (instant Start-like search right in the Dock)
        if self.config.dock.show_search_button && self.config.general.spotlight_enabled {
            let (s, b) = make_springs("sys:search");
            new_items.push(DockItem {
                id: "sys:search".to_string(),
                label: lang.t("dock.search").to_string(),
                kind: DockItemKind::Search,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 1. Pinned apps & user-inserted custom separators — two-pass Windows Shell matching:
        // Pass 1 claims exact AUMID / RelaunchCommand / executable matches; Pass 2 handles
        // legacy shortcuts and identity-less store-helper fallbacks.
        let pin_aumids: Vec<Option<String>> = self
            .config
            .dock
            .pinned_apps
            .iter()
            .map(|p| {
                if p.is_separator() {
                    None
                } else {
                    pinned_effective_aumid(p)
                }
            })
            .collect();
        let mut pinned_matched_key: Vec<Option<String>> =
            vec![None; self.config.dock.pinned_apps.len()];
        for (pinned_idx, pinned) in self.config.dock.pinned_apps.iter().enumerate() {
            if pinned.is_separator() {
                continue;
            }
            let pin_aumid = pin_aumids[pinned_idx].as_deref();
            let matched_key = group_order
                .iter()
                .find(|k| {
                    !consumed_keys.contains_key(*k)
                        && groups
                            .get(*k)
                            .and_then(|ws| ws.first())
                            .is_some_and(|sample| {
                                pinned_matches_group_exact(pinned, pin_aumid, sample)
                            })
                })
                .cloned();
            if let Some(mk) = matched_key {
                consumed_keys.insert(mk.clone(), true);
                pinned_matched_key[pinned_idx] = Some(mk);
            }
        }
        for (pinned_idx, pinned) in self.config.dock.pinned_apps.iter().enumerate() {
            if pinned.is_separator() || pinned_matched_key[pinned_idx].is_some() {
                continue;
            }
            let pin_aumid = pin_aumids[pinned_idx].as_deref();
            let matched_key = group_order
                .iter()
                .find(|k| {
                    !consumed_keys.contains_key(*k)
                        && groups
                            .get(*k)
                            .and_then(|ws| ws.first())
                            .is_some_and(|sample| {
                                pinned_matches_group_fallback(pinned, pin_aumid, k, sample)
                            })
                })
                .cloned();
            if let Some(mk) = matched_key {
                consumed_keys.insert(mk.clone(), true);
                pinned_matched_key[pinned_idx] = Some(mk);
            }
        }

        for (pinned_idx, pinned) in self.config.dock.pinned_apps.iter().enumerate() {
            if pinned.is_separator() {
                new_items.push(DockItem {
                    id: format!("usep:{pinned_idx}"),
                    label: String::new(),
                    kind: DockItemKind::UserSeparator { pinned_idx },
                    icon_key: String::new(),
                    windows: Vec::new(),
                    size_spring: Spring::new(14.0, SpringConfig::MACOS_MAGNIFY),
                    bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: 14.0,
                });
                continue;
            }
            let id = format!("pinned:{}", pinned_identity_key(pinned));
            let windows = pinned_matched_key[pinned_idx]
                .as_ref()
                .and_then(|mk| groups.get(mk))
                .cloned()
                .unwrap_or_default();

            let (size_spring, bounce_spring) = make_springs(&id);
            new_items.push(DockItem {
                id,
                label: pinned.name.clone(),
                kind: DockItemKind::Pinned {
                    path: pinned.path.clone(),
                    args: pinned.args.clone(),
                    aumid: pinned.aumid.clone(),
                },
                icon_key: pinned
                    .icon_path
                    .clone()
                    .unwrap_or_else(|| pinned.path.clone()),
                windows,
                size_spring,
                bounce_spring,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 2. Unpinned running apps (resolved through canonical Windows Shell identity)
        let mut unpinned_running = Vec::new();
        for key in group_order {
            if consumed_keys.contains_key(&key) {
                continue;
            }
            if let Some(wins) = groups.remove(&key) {
                if let Some(first) = wins.first() {
                    let id_key = key_aliases
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| key.clone());
                    let id = format!("run:{}", id_key);
                    let (size_spring, bounce_spring) = make_springs(&id);
                    let (label, icon_key, _) = resolve_canonical_window_app(first);
                    unpinned_running.push(DockItem {
                        id,
                        label,
                        kind: DockItemKind::RunningApp {
                            exe_path: first.exe_path.clone(),
                        },
                        icon_key,
                        windows: wins,
                        size_spring,
                        bounce_spring,
                        layout_cx: 0.0,
                        layout_bottom: 0.0,
                        layout_size: base_size,
                    });
                }
            }
        }

        if !unpinned_running.is_empty() {
            // Never two lines side by side after a user-placed separator.
            if new_items.last().is_some_and(|item| !item.is_separator()) {
                new_items.push(Self::make_separator("sep:running"));
            }
            new_items.extend(unpinned_running);
        }

        // 3. Optional Right Utility Section (hidden by default for a clean, minimal macOS-style Dock)
        if self.config.dock.show_right_section {
            let minimized_list: Vec<&WindowInfo> = if self.config.dock.show_minimized_windows {
                let mut ordered: Vec<&WindowInfo> = Vec::new();
                for old_h in &prev_min_order {
                    if let Some(w) = live_windows
                        .iter()
                        .find(|w| w.is_minimized && w.hwnd == *old_h)
                    {
                        ordered.push(w);
                    }
                }
                for w in live_windows.iter().filter(|w| w.is_minimized) {
                    if !ordered.iter().any(|e| e.hwnd == w.hwnd) {
                        ordered.push(w);
                    }
                }
                ordered.into_iter().take(6).collect()
            } else {
                Vec::new()
            };

            let has_right_section = self.config.dock.show_calendar_tile
                || !minimized_list.is_empty()
                || self.config.dock.show_recycle_bin;
            if has_right_section && new_items.last().is_some_and(|item| !item.is_separator()) {
                new_items.push(Self::make_separator("sep:right"));
            }

            if self.config.dock.show_calendar_tile {
                let (s, b) = make_springs("sys:calendar");
                new_items.push(DockItem {
                    id: "sys:calendar".to_string(),
                    label: lang.t("widgets.kind_calendar").to_string(),
                    kind: DockItemKind::Calendar,
                    icon_key: String::new(),
                    windows: Vec::new(),
                    size_spring: s,
                    bounce_spring: b,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }

            for min_w in minimized_list {
                let id = format!("min:{}", min_w.hwnd);
                let (s, b) = make_springs(&id);
                let icon_key = if !min_w.exe_path.is_empty() {
                    min_w.exe_path.clone()
                } else {
                    format!("hwnd:{}", min_w.hwnd)
                };
                new_items.push(DockItem {
                    id,
                    label: min_w.title.clone(),
                    kind: DockItemKind::MinimizedWindow {
                        hwnd: min_w.hwnd,
                        exe_path: min_w.exe_path.clone(),
                    },
                    icon_key,
                    windows: vec![min_w.clone()],
                    size_spring: s,
                    bounce_spring: b,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }

            if self.config.dock.show_recycle_bin {
                let (trash_size, trash_bounce) = make_springs("sys:recycle_bin");
                new_items.push(DockItem {
                    id: "sys:recycle_bin".to_string(),
                    label: lang.t("dock.recycle_bin").to_string(),
                    kind: DockItemKind::RecycleBin,
                    icon_key: "sys:recycle_bin".to_string(),
                    windows: Vec::new(),
                    size_spring: trash_size,
                    bounce_spring: trash_bounce,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }
        }

        for item in &mut new_items {
            if let Some(&(cx, bottom, size)) = old_layout.get(&item.id) {
                item.layout_cx = cx;
                item.layout_bottom = bottom;
                item.layout_size = size;
            }
        }

        let changed = prev_sig.len() != new_items.len()
            || prev_sig.iter().zip(new_items.iter()).any(|(old, cur)| {
                old.0 != cur.id
                    || old.1 != cur.label
                    || old.2 != cur.icon_key
                    || old.3 != cur.is_running()
                    || old.4 != cur.is_active()
                    || old.5 != cur.windows.len()
            });

        self.items = new_items;
        let marks_changed = self.sync_marks();
        if let Some(idx) = self.hovered_index {
            if idx >= self.items.len() {
                self.hovered_index = None;
            }
        }
        changed || marks_changed
    }

    /// Points every mark at its item's state. Returns `true` if one has to move.
    fn sync_marks(&mut self) -> bool {
        let mut old = std::mem::take(&mut self.marks);
        let mut changed = false;
        for item in &self.items {
            let level = item.mark_level();
            let mut mark = match old.remove(&item.id) {
                Some(mark) => mark,
                None if level == 0.0 => continue,
                None => Spring::new(0.0, glass_gfx::morph_spring(true)),
            };
            if mark.target != level {
                mark.config = glass_gfx::morph_spring(level > mark.target);
                mark.set_target(level);
                changed = true;
            }
            self.marks.insert(item.id.clone(), mark);
        }
        changed
    }

    /// Mark to draw under `item` now, `None` when there is nothing to see.
    pub fn mark(&self, item: &DockItem) -> Option<glass_gfx::StateMark> {
        let level = self.marks.get(&item.id)?.value;
        (level > 0.01).then(|| glass_gfx::StateMark::at_level(level))
    }

    fn make_separator(id: &str) -> DockItem {
        DockItem {
            id: id.to_string(),
            label: String::new(),
            kind: DockItemKind::Separator,
            icon_key: String::new(),
            windows: Vec::new(),
            size_spring: Spring::new(14.0, SpringConfig::MACOS_MAGNIFY),
            bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
            layout_cx: 0.0,
            layout_bottom: 0.0,
            layout_size: 14.0,
        }
    }

    pub fn set_mouse_position(&mut self, x: Option<f32>) {
        self.mouse_x = x;
        if x.is_none() {
            self.hovered_index = None;
            self.tooltip_alpha.set_target(0.0);
        }
    }

    pub fn trigger_bounce(&mut self, index: usize) {
        if let Some(item) = self.items.get_mut(index) {
            item.bounce_spring.impulse(-680.0);
        }
    }

    pub fn pin_app(&mut self, name: String, path: String) {
        let _ = self.pin_app_entry(
            PinnedApp {
                name,
                path,
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            None,
        );
    }

    /// Pins an app (from Desktop drag-drop, Launchpad, or context menu) at an optional index.
    /// Returns `Some(pinned_index)` if newly inserted (or moved), `None` if already pinned at the same spot.
    pub fn pin_app_entry(&mut self, entry: PinnedApp, insert_at: Option<usize>) -> Option<usize> {
        if entry.is_separator() || pinned_identity_key(&entry).is_empty() {
            return None;
        }
        if let Some(existing_idx) = self
            .config
            .dock
            .pinned_apps
            .iter()
            .position(|p| pinned_entries_match(p, &entry))
        {
            // Enrich legacy bare `.exe` pins in place when a shortcut supplies AUMID / custom icon.
            if let Some(existing) = self.config.dock.pinned_apps.get_mut(existing_idx) {
                if existing.aumid.is_none() && entry.aumid.is_some() {
                    existing.aumid = entry.aumid.clone();
                }
                if existing.icon_path.is_none() && entry.icon_path.is_some() {
                    existing.icon_path = entry.icon_path.clone();
                }
            }
            if let Some(target_idx) = insert_at {
                let clamped = target_idx.min(self.config.dock.pinned_apps.len().saturating_sub(1));
                if clamped != existing_idx {
                    let moved = self.config.dock.pinned_apps.remove(existing_idx);
                    self.config.dock.pinned_apps.insert(clamped, moved);
                    return Some(clamped);
                }
            }
            return None;
        }
        let idx = insert_at
            .map(|i| i.min(self.config.dock.pinned_apps.len()))
            .unwrap_or(self.config.dock.pinned_apps.len());
        self.config.dock.pinned_apps.insert(idx, entry);
        Some(idx)
    }

    /// Computes which index in `config.dock.pinned_apps` corresponds to a horizontal drop coordinate.
    pub fn drop_insert_pinned_index(&self, x_dip: f32) -> usize {
        let mut pinned_seen = 0usize;
        for item in &self.items {
            if matches!(
                item.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if x_dip < item.layout_cx {
                    return pinned_seen;
                }
                pinned_seen += 1;
            }
        }
        pinned_seen
    }

    pub fn add_separator(&mut self, insert_at: Option<usize>) {
        let idx = insert_at
            .map(|i| i.min(self.config.dock.pinned_apps.len()))
            .unwrap_or(self.config.dock.pinned_apps.len());
        self.config
            .dock
            .pinned_apps
            .insert(idx, PinnedApp::separator());
    }

    pub fn remove_separator(&mut self, pinned_idx: usize) {
        if let Some(p) = self.config.dock.pinned_apps.get(pinned_idx) {
            if p.is_separator() {
                self.config.dock.pinned_apps.remove(pinned_idx);
            }
        }
    }

    /// Hit-tests icons AND user-added separators (used for right-click context menu).
    pub fn hit_test_context_item(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.hit_test_icon(x, y) {
            return Some(i);
        }
        for (i, item) in self.items.iter().enumerate() {
            if matches!(item.kind, DockItemKind::UserSeparator { .. })
                && (x - item.layout_cx).abs() <= 10.0
                && y >= item.layout_bottom - self.fit().icon_size - 8.0
                && y <= item.layout_bottom + 10.0
            {
                return Some(i);
            }
        }
        None
    }

    /// Returns the horizontal DIP coordinate for the glowing insertion indicator during drag-and-drop.
    pub fn drop_indicator_x(&self) -> Option<f32> {
        let x_dip = self.drop_hover_x?;
        let spacing = self.fit().icon_spacing;
        let pinned_items: Vec<&DockItem> = self
            .items
            .iter()
            .filter(|it| {
                matches!(
                    it.kind,
                    DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
                )
            })
            .collect();
        if pinned_items.is_empty() {
            // Place right after Start/Launchpad if no pinned apps exist
            if let Some(last_sys) = self.items.iter().rev().find(|it| {
                matches!(
                    it.kind,
                    DockItemKind::StartMenu | DockItemKind::Launchpad | DockItemKind::Search
                )
            }) {
                return Some(last_sys.layout_cx + last_sys.layout_size * 0.5 + spacing * 0.5);
            }
            return Some(x_dip);
        }
        for it in &pinned_items {
            if x_dip < it.layout_cx {
                return Some(it.layout_cx - it.layout_size * 0.5 - spacing * 0.5);
            }
        }
        let Some(last) = pinned_items.last() else {
            return Some(x_dip);
        };
        Some(last.layout_cx + last.layout_size * 0.5 + spacing * 0.5)
    }

    pub fn unpin_app(&mut self, path: &str) {
        self.unpin_app_entry(path, "", None);
    }

    pub fn unpin_app_entry(&mut self, path: &str, args: &str, aumid: Option<&str>) {
        let probe = PinnedApp {
            name: String::new(),
            path: path.to_string(),
            args: args.to_string(),
            icon_path: None,
            aumid: aumid.map(|s| s.to_string()),
        };
        if pinned_identity_key(&probe).is_empty() {
            return;
        }
        self.config
            .dock
            .pinned_apps
            .retain(|p| p.is_separator() || !pinned_entries_match(p, &probe));
    }

    pub fn pinned_index_for_item(&self, item_idx: usize) -> Option<usize> {
        let item = self.items.get(item_idx)?;
        if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
            return (pinned_idx < self.config.dock.pinned_apps.len()).then_some(pinned_idx);
        }
        if !matches!(item.kind, DockItemKind::Pinned { .. }) {
            return None;
        }
        let pinned_pos = self.items[..=item_idx]
            .iter()
            .filter(|it| {
                matches!(
                    it.kind,
                    DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
                )
            })
            .count()
            .checked_sub(1)?;
        (pinned_pos < self.config.dock.pinned_apps.len()).then_some(pinned_pos)
    }

    pub fn item_index_for_pinned(&self, pinned_idx: usize) -> Option<usize> {
        let mut cur = 0usize;
        for (i, it) in self.items.iter().enumerate() {
            if matches!(
                it.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if cur == pinned_idx {
                    return Some(i);
                }
                cur += 1;
            }
        }
        None
    }

    /// Reorders a pinned app or user separator inside the Dock in-place, preserving
    /// its spring animation state and attached running windows.
    pub fn move_pinned_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.config.dock.pinned_apps.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let Some(from_item_idx) = self.item_index_for_pinned(from) else {
            return false;
        };
        let Some(to_item_idx) = self.item_index_for_pinned(to) else {
            return false;
        };

        let entry = self.config.dock.pinned_apps.remove(from);
        self.config.dock.pinned_apps.insert(to, entry);

        let item = self.items.remove(from_item_idx);
        self.items.insert(to_item_idx, item);

        let mut cur = 0usize;
        for it in &mut self.items {
            if matches!(
                it.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if let DockItemKind::UserSeparator { pinned_idx } = &mut it.kind {
                    *pinned_idx = cur;
                    it.id = format!("usep:{cur}");
                }
                cur += 1;
            }
        }
        true
    }

    pub fn reorder_target_for_x(&self, x_dip: f32, cur_pinned_idx: usize) -> usize {
        if cur_pinned_idx > 0 {
            if let Some(left_i) = self.item_index_for_pinned(cur_pinned_idx - 1) {
                if let Some(left_it) = self.items.get(left_i) {
                    if x_dip < left_it.layout_cx - 4.0 {
                        return cur_pinned_idx - 1;
                    }
                }
            }
        }
        if cur_pinned_idx + 1 < self.config.dock.pinned_apps.len() {
            if let Some(right_i) = self.item_index_for_pinned(cur_pinned_idx + 1) {
                if let Some(right_it) = self.items.get(right_i) {
                    if x_dip > right_it.layout_cx + 4.0 {
                        return cur_pinned_idx + 1;
                    }
                }
            }
        }
        cur_pinned_idx
    }

    pub fn update_and_layout(
        &mut self,
        dt: f32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> (bool, DockLayoutMetrics) {
        let (still_animating, _content_animating, metrics) =
            self.update_and_layout_detailed(dt, canvas_width, canvas_height);
        (still_animating, metrics)
    }

    /// Steps all Dock springs and returns `(still_animating, content_animating, metrics)` so the
    /// host can skip D2D rasterization on pure vertical auto-hide `visible_slide` frames.
    pub fn update_and_layout_detailed(
        &mut self,
        dt: f32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> (bool, bool, DockLayoutMetrics) {
        let cfg = &self.config.dock;
        let fit = self.fit();
        let base_size = fit.icon_size;
        let max_size = fit.max_icon_size;
        let motion = glass_gfx::global_motion();
        let anim_off = !motion.enabled;
        let reduced = motion.reduced_motion;
        let eff_max = if reduced {
            base_size + (max_size - base_size) * 0.28
        } else {
            max_size
        };
        let range = fit.magnification_range;
        let spacing = fit.icon_spacing;
        let pad_x = cfg.padding_x;
        let pad_y = cfg.padding_y;

        let resting_total: f32 = self
            .items
            .iter()
            .map(|it| if it.is_separator() { 14.0 } else { base_size })
            .sum::<f32>()
            + spacing * (self.items.len().saturating_sub(1) as f32);

        let resting_start_x = (canvas_width - resting_total) * 0.5;
        let mut cursor_x = resting_start_x;
        let mut wave_moving = false;
        self.wave_x = match (self.drop_hover_x.or(self.mouse_x), self.wave_x) {
            (Some(to), Some(from)) if !(anim_off || reduced) => {
                let next = from + (to - from) * (1.0 - (-dt / WAVE_SMOOTH_SECS).exp());
                if (to - next).abs() > 0.02 {
                    wave_moving = true;
                    Some(next)
                } else {
                    Some(to)
                }
            }
            (to, _) => to,
        };
        let active_mx = self.wave_x;
        // Smooth entry/exit magnification envelope (`SPRING_SNAPPY`, 100% interruptible) so
        // first cursor entry into the Dock edge never snaps in 1 frame.
        if !self.menu_locked {
            // The Dock opens up gently and lets go fast.
            self.hover_envelope.config = if active_mx.is_some() {
                glass_gfx::space_spring(true)
            } else {
                glass_gfx::snappy_spring(true)
            };
            self.hover_envelope
                .set_target(if active_mx.is_some() { 1.0 } else { 0.0 });
        }
        let mag_dt = dt;
        let mut content_animating = wave_moving;
        if anim_off || reduced {
            self.hover_envelope.snap(self.hover_envelope.target);
        } else if self.hover_envelope.step(mag_dt) {
            content_animating = true;
        }
        let env = self.hover_envelope.value.clamp(0.0, 1.0);

        if !self.menu_locked {
            for item in &mut self.items {
                if item.is_separator() {
                    cursor_x += 14.0 + spacing;
                    continue;
                }

                let rest_cx = cursor_x + base_size * 0.5;
                // Blend resting center with current live center so wide Docks stay locked to cursor.
                let ref_cx = if item.layout_cx > 0.0 {
                    rest_cx * 0.55 + item.layout_cx * 0.45
                } else {
                    rest_cx
                };
                cursor_x += base_size + spacing;

                if let Some(mx) = active_mx {
                    let dist = (mx - ref_cx).abs();
                    if dist < range {
                        let factor = 0.5 * (1.0 + (std::f32::consts::PI * dist / range).cos());
                        let target = base_size + (eff_max - base_size) * factor * env;
                        item.size_spring.set_target(target);
                    } else {
                        item.size_spring.set_target(base_size);
                    }
                } else {
                    item.size_spring.set_target(base_size);
                }
            }
        }

        // While the cursor is over the Dock the wave must not trail it: the envelope already eases
        // the entry, so sizes converge on their targets as it opens (1:1 once fully open). Leaving
        // is left to the size springs.
        let follow = if !self.menu_locked && active_mx.is_some() {
            env.powi(FOLLOW_POWER)
        } else {
            0.0
        };

        // Apply `animations.intensity` only once (`visible_slide` already uses `scaled_dock_hide`).
        for item in &mut self.items {
            if !item.is_separator() {
                if anim_off {
                    item.size_spring.snap(item.size_spring.target);
                    item.bounce_spring.snap(item.bounce_spring.target);
                } else {
                    let before = item.size_spring.value;
                    item.size_spring.config = motion.paced(SpringConfig::MACOS_MAGNIFY);
                    let moving = item.size_spring.step(dt);
                    if follow > 0.0 {
                        let size = &mut item.size_spring;
                        size.value += (size.target - size.value) * follow;
                        size.velocity *= 1.0 - follow;
                    }
                    // The second term keeps frames coming until the layout feedback settles.
                    if moving || (item.size_spring.value - before).abs() > 0.01 {
                        content_animating = true;
                    }
                    if reduced {
                        item.bounce_spring.snap(0.0);
                    } else if item.bounce_spring.step(dt) {
                        content_animating = true;
                    }
                }
            }
        }
        for mark in self.marks.values_mut() {
            if anim_off || reduced {
                mark.snap(mark.target);
            } else if mark.step(dt) {
                content_animating = true;
            }
        }
        let mut slide_moving = false;
        if anim_off {
            self.visible_slide.snap(self.visible_slide.target);
        } else if self.visible_slide.step(dt) {
            slide_moving = true;
        }
        let calm_prism = SpringConfig::POINTER_LIGHT;
        let calm_prism_x = SpringConfig::POINTER_LIGHT_X;
        if let Some(mx) = active_mx {
            if self.last_prism_x.is_none() || self.cursor_prism.value <= 0.02 {
                self.cursor_prism_x.snap(mx);
            }
            self.last_prism_x = Some(mx);
            self.cursor_prism_x.config = calm_prism_x;
            self.cursor_prism_x.set_target(mx);
            self.cursor_prism.config = calm_prism;
            self.cursor_prism.set_target(1.0);
        } else {
            self.cursor_prism.config = calm_prism;
            self.cursor_prism.set_target(0.0);
        }
        if anim_off || reduced {
            self.cursor_prism.snap(self.cursor_prism.target);
            self.cursor_prism_x.snap(self.cursor_prism_x.target);
        } else {
            if self.cursor_prism.step(dt) {
                content_animating = true;
            }
            if self.cursor_prism.value > 0.005 && self.cursor_prism_x.step(dt) {
                content_animating = true;
            }
        }

        let content_width: f32 = self
            .items
            .iter()
            .map(|it| {
                if it.is_separator() {
                    14.0
                } else {
                    it.size_spring.value
                }
            })
            .sum::<f32>()
            + spacing * (self.items.len().saturating_sub(1) as f32);

        let pill_width = (content_width + pad_x * 2.0).max(80.0);
        let pill_height = base_size + pad_y * 2.0 + 4.0;
        let pill_left = (canvas_width - pill_width) * 0.5;
        let pill_top = canvas_height - cfg.bottom_margin - pill_height + self.visible_slide.value;
        let icon_baseline_y = pill_top + pill_height - pad_y - 4.0;

        let mut x = pill_left + pad_x;
        let mut new_hovered = None;
        let mut best_dist = f32::MAX;
        for (i, item) in self.items.iter_mut().enumerate() {
            if item.is_separator() {
                item.layout_size = 14.0;
                item.layout_cx = x + 7.0;
                item.layout_bottom = icon_baseline_y;
                x += 14.0 + spacing;
            } else {
                let sz = item.size_spring.value;
                item.layout_size = sz;
                item.layout_cx = x + sz * 0.5;
                let bounce_y = item.bounce_spring.value.min(0.0);
                item.layout_bottom = icon_baseline_y + bounce_y;
                x += sz + spacing;

                // Hit-test hovered icon using ACTUAL magnified layout coordinates (zero drift!)
                if let Some(mx) = self.mouse_x {
                    let dist = (mx - item.layout_cx).abs();
                    if dist <= sz * 0.5 + spacing * 0.55 && dist < best_dist {
                        best_dist = dist;
                        new_hovered = Some(i);
                    }
                }
            }
        }

        self.hovered_index = new_hovered;
        if self.volume_note.as_ref().is_some_and(|(id, _)| {
            new_hovered.and_then(|i| self.items.get(i)).map(|i| &i.id) != Some(id)
        }) {
            self.volume_note = None;
        }
        if let Some(idx) = new_hovered {
            if !self.menu_locked {
                self.tooltip_index = Some(idx);
                self.tooltip_alpha.config = glass_gfx::popover_spring(true);
                self.tooltip_alpha.set_target(1.0);
            } else {
                self.tooltip_alpha.config = glass_gfx::popover_spring(false);
                self.tooltip_alpha.set_target(0.0);
            }
        } else {
            self.tooltip_alpha.config = glass_gfx::popover_spring(false);
            self.tooltip_alpha.set_target(0.0);
        }
        if anim_off {
            self.volume_fill.snap(self.volume_fill.target);
        } else if self.volume_fill.step(dt) {
            content_animating = true;
        }
        if anim_off {
            self.tooltip_alpha.snap(self.tooltip_alpha.target);
        } else if self.tooltip_alpha.step(dt) {
            content_animating = true;
        }

        let still_animating = content_animating || slide_moving;
        (
            still_animating,
            content_animating,
            DockLayoutMetrics {
                pill_left,
                pill_top,
                pill_width,
                pill_height,
            },
        )
    }

    /// Unified hitbox matching live magnified icon centers with zero inter-icon dead zones.
    pub fn hit_test_icon(&self, x: f32, y: f32) -> Option<usize> {
        let half_gap = self.fit().icon_spacing * 0.55;
        let mut best: Option<(usize, f32)> = None;
        for (i, item) in self.items.iter().enumerate() {
            if item.is_separator() {
                continue;
            }
            let half = item.layout_size * 0.5 + half_gap;
            let left = item.layout_cx - half;
            let right = item.layout_cx + half;
            let top = item.layout_bottom - item.layout_size - 6.0;
            let bottom = item.layout_bottom + 12.0;
            if x >= left && x <= right && y >= top && y <= bottom {
                let d = (x - item.layout_cx).abs();
                if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|(idx, _)| idx)
    }

    /// Measures that keep the whole Dock on its screen, with the wave under the pointer included.
    pub fn fit(&self) -> DockFit {
        let cfg = &self.config.dock;
        let separators = self.items.iter().filter(|it| it.is_separator()).count();
        let icons = (self.items.len() - separators) as f32;
        let gaps = self.items.len().saturating_sub(1) as f32;
        let max_icon_size = cfg.max_icon_size.max(cfg.icon_size);
        let range = cfg.magnification_range.max(1.0);

        // Everything that shrinks with the icons, and what keeps its size.
        let scaled = icons * cfg.icon_size
            + gaps * cfg.icon_spacing
            + Self::wave_growth(cfg.icon_size, max_icon_size, cfg.icon_spacing, range);
        let fixed = separators as f32 * SEPARATOR_WIDTH + cfg.padding_x * 2.0;
        let scale = if scaled + fixed <= self.available_width {
            1.0
        } else {
            ((self.available_width - fixed) / scaled.max(1.0)).clamp(MIN_FIT_SCALE, 1.0)
        };
        DockFit {
            icon_size: cfg.icon_size * scale,
            max_icon_size: max_icon_size * scale,
            icon_spacing: cfg.icon_spacing * scale,
            magnification_range: range * scale,
            padding_y: cfg.padding_y,
            bottom_margin: cfg.bottom_margin,
        }
    }

    /// How much wider the magnified icons make the Dock. The wave is a raised cosine, so its area is
    /// its height times half its width.
    fn wave_growth(icon_size: f32, max_icon_size: f32, spacing: f32, range: f32) -> f32 {
        (max_icon_size - icon_size) * (range / (icon_size + spacing).max(1.0) + 1.0)
    }

    pub fn resting_pill_width(&self) -> f32 {
        let fit = self.fit();
        let content: f32 = self
            .items
            .iter()
            .map(|it| {
                if it.is_separator() {
                    SEPARATOR_WIDTH
                } else {
                    fit.icon_size
                }
            })
            .sum::<f32>()
            + fit.icon_spacing * (self.items.len().saturating_sub(1) as f32);
        (content + self.config.dock.padding_x * 2.0).max(80.0)
    }

    /// Part of the Dock's window that shows and takes clicks at rest: `(left, top, right, bottom)`
    /// in DIP. The slide is left out on purpose: the region clips what is drawn, so one that
    /// followed a Dock on its way in would leave bare glass on the screen.
    pub fn resting_region(
        &self,
        canvas_w: f32,
        canvas_h: f32,
        pill_w: f32,
    ) -> (f32, f32, f32, f32) {
        let fit = self.fit();
        let pill_w = pill_w.max(self.resting_pill_width());
        let pill_h = fit.icon_size + fit.padding_y * 2.0 + 4.0;
        let pill_top = canvas_h - fit.bottom_margin - pill_h;
        let baseline = pill_top + pill_h - fit.padding_y - 4.0;
        // A bouncing icon may stand higher than the pill.
        let top = self
            .items
            .iter()
            .filter(|it| !it.is_separator())
            .map(|it| baseline + it.bounce_spring.value.min(0.0) - it.layout_size)
            .fold(pill_top, f32::min);
        let left = (canvas_w - pill_w) * 0.5;
        (left - 12.0, top - 8.0, left + pill_w + 12.0, canvas_h)
    }

    pub fn max_possible_pill_width(&self) -> f32 {
        let fit = self.fit();
        let wave = Self::wave_growth(
            fit.icon_size,
            fit.max_icon_size,
            fit.icon_spacing,
            fit.magnification_range,
        );
        self.resting_pill_width() + wave + 28.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_layout_places_start_launchpad_and_custom_separators_without_right_clutter() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Explorer".into(),
                path: r"C:\Windows\explorer.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp::separator(),
            PinnedApp {
                name: "Notepad".into(),
                path: r"C:\Windows\System32\notepad.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let (_anim, metrics) = model.update_and_layout(0.016, 1200.0, 140.0);

        assert!(metrics.pill_width > 160.0);
        assert!(matches!(model.items[0].kind, DockItemKind::StartMenu));
        assert!(matches!(model.items[1].kind, DockItemKind::Launchpad));
        assert!(model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::UserSeparator { pinned_idx: 1 })));
        assert!(!model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::RecycleBin | DockItemKind::Calendar)));
    }

    #[test]
    fn dock_handles_15_windows_cleanly_without_right_section() {
        let cfg = AppConfig::default();
        let mut model = DockModel::new(cfg);

        let mut live = Vec::new();
        for i in 0..15 {
            live.push(WindowInfo {
                hwnd: 1000 + i as isize,
                title: format!("App Window {i}"),
                exe_path: format!(r"C:\Apps\app_{i}.exe"),
                exe_name: format!("app_{i}"),
                is_minimized: i < 8,
                is_active: i == 10,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            });
        }
        model.sync_windows(&live);
        model.set_mouse_position(Some(600.0));
        let (_anim, metrics) = model.update_and_layout(0.016, 1400.0, 140.0);

        let min_count = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::MinimizedWindow { .. }))
            .count();
        assert_eq!(min_count, 0);
        assert!(metrics.pill_width.is_finite() && metrics.pill_width > 400.0);

        // Verify strictly increasing horizontal centers with no NaN or overlap glitches
        let mut prev_x = f32::NEG_INFINITY;
        for it in &model.items {
            assert!(it.layout_cx.is_finite() && it.layout_cx > prev_x);
            prev_x = it.layout_cx;
        }
    }

    #[test]
    fn desktop_drop_inserts_at_exact_slot_and_deduplicates() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Explorer".into(),
                path: r"C:\Windows\explorer.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Notepad".into(),
                path: r"C:\Windows\System32\notepad.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let _ = model.update_and_layout(0.016, 1200.0, 140.0);

        let inserted = model.pin_app_entry(
            PinnedApp {
                name: "Calc".into(),
                path: r"C:\Windows\System32\calc.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            Some(1),
        );
        assert_eq!(inserted, Some(1));
        assert_eq!(model.config.dock.pinned_apps.len(), 3);
        assert_eq!(model.config.dock.pinned_apps[1].name, "Calc");

        // Dropping the exact same app at the exact same spot is a no-op
        let dup = model.pin_app_entry(
            PinnedApp {
                name: "Calc".into(),
                path: r"C:\Windows\System32\calc.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            Some(1),
        );
        assert_eq!(dup, None);
        assert_eq!(model.config.dock.pinned_apps.len(), 3);
    }

    #[test]
    fn z_order_shuffle_keeps_unpinned_icons_stable_and_returns_no_diff() {
        let cfg = AppConfig::default();
        let mut model = DockModel::new(cfg);

        let w_a = WindowInfo {
            hwnd: 1,
            title: "Alpha".into(),
            exe_path: r"C:\Apps\alpha.exe".into(),
            exe_name: "alpha".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        let w_b = WindowInfo {
            hwnd: 2,
            title: "Beta".into(),
            exe_path: r"C:\Apps\beta.exe".into(),
            exe_name: "beta".into(),
            is_minimized: false,
            is_active: false,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        assert!(model.sync_windows(&[w_a.clone(), w_b.clone()]));
        let order_before: Vec<String> = model
            .items
            .iter()
            .filter(|i| i.id.starts_with("run:"))
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(
            order_before,
            vec![r"run:exe:c:\apps\alpha.exe", r"run:exe:c:\apps\beta.exe"]
        );

        // Same windows in reversed Z-order -> visual order must remain identical & return no diff!
        let changed = model.sync_windows(&[w_b, w_a]);
        assert!(!changed);
        let order_after: Vec<String> = model
            .items
            .iter()
            .filter(|i| i.id.starts_with("run:"))
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(order_after, order_before);
    }

    #[test]
    fn primary_hwnd_prefers_open_window_over_earlier_minimized_window() {
        let item = DockItem {
            id: "test".into(),
            label: "Browser".into(),
            icon_key: String::new(),
            kind: DockItemKind::RunningApp {
                exe_path: String::new(),
            },
            windows: vec![
                WindowInfo {
                    hwnd: 101,
                    title: "Minimized".into(),
                    exe_path: String::new(),
                    exe_name: "browser".into(),
                    is_minimized: true,
                    is_active: false,
                    on_other_desktop: false,
                    aumid: String::new(),
                    relaunch_command: String::new(),
                    relaunch_display_name: String::new(),
                },
                WindowInfo {
                    hwnd: 202,
                    title: "Visible".into(),
                    exe_path: String::new(),
                    exe_name: "browser".into(),
                    is_minimized: false,
                    is_active: false,
                    on_other_desktop: false,
                    aumid: String::new(),
                    relaunch_command: String::new(),
                    relaunch_display_name: String::new(),
                },
            ],
            size_spring: Spring::new(54.0, SpringConfig::MACOS_MAGNIFY),
            bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
            layout_cx: 0.0,
            layout_bottom: 0.0,
            layout_size: 54.0,
        };
        assert_eq!(item.primary_hwnd(), Some(202));
    }

    #[test]
    fn dock_concentric_inner_radius_matches_outer_minus_padding() {
        assert!((concentric_inner_radius(22.0, 10.0, 54.0) - 12.0).abs() < 1e-5);
        assert!((concentric_inner_radius(18.0, 8.0, 54.0) - 10.0).abs() < 1e-5);
        assert_eq!(concentric_inner_radius(8.0, 10.0, 54.0), 4.0);
        assert!((concentric_inner_radius(40.0, 6.0, 54.0) - 54.0 * 0.36).abs() < 1e-5);
    }

    #[test]
    fn pinned_items_reorder_in_place_and_preserve_windows_and_separators() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Edge".into(),
                path: r"C:\Apps\msedge.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp::separator(),
            PinnedApp {
                name: "Steam".into(),
                path: r"C:\Apps\steam.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Spotify".into(),
                path: r"C:\Apps\spotify.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 55,
            title: "Steam".into(),
            exe_path: r"C:\Apps\steam.exe".into(),
            exe_name: "steam".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);

        let steam_item_idx = model
            .items
            .iter()
            .position(|it| it.label == "Steam")
            .expect("Steam item expected");
        assert_eq!(model.pinned_index_for_item(steam_item_idx), Some(2));
        assert_eq!(model.item_index_for_pinned(2), Some(steam_item_idx));
        // System buttons before pinned apps are not reorderable pinned indices
        assert_eq!(model.pinned_index_for_item(0), None);

        // Move Steam (pinned 2) to pinned 0 (left of Edge and separator)
        assert!(model.move_pinned_item(2, 0));
        let names: Vec<&str> = model
            .config
            .dock
            .pinned_apps
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["Steam", "Edge", "", "Spotify"]);
        assert!(model.config.dock.pinned_apps[2].is_separator());
        // Steam's running window stayed attached after move
        let moved_steam_item = model.item_index_for_pinned(0).unwrap();
        assert_eq!(model.items[moved_steam_item].label, "Steam");
        assert_eq!(model.items[moved_steam_item].primary_hwnd(), Some(55));
        // Separator moved from pinned_idx 1 -> 2 and got re-indexed
        let sep_item = model.item_index_for_pinned(2).unwrap();
        assert!(matches!(
            model.items[sep_item].kind,
            DockItemKind::UserSeparator { pinned_idx: 2 }
        ));
    }

    #[test]
    fn hiding_start_button_recalculates_capsule_hitboxes_and_reorder() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = true;
        cfg.dock.show_launchpad_button = true;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Edge".into(),
                path: r"C:\Apps\edge.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Steam".into(),
                path: r"C:\Apps\steam.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[]);
        let (_, metrics_with_start) = model.update_and_layout(0.016, 1400.0, 140.0);
        assert!(matches!(model.items[0].kind, DockItemKind::StartMenu));
        assert_eq!(model.pinned_index_for_item(0), None);

        // Hide Start button live (no restart)
        model.config.dock.show_start_button = false;
        model.sync_windows(&[]);
        let (_, metrics_without_start) = model.update_and_layout(0.016, 1400.0, 140.0);

        assert!(!model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::StartMenu)));
        assert!(matches!(model.items[0].kind, DockItemKind::Launchpad));
        assert!(
            metrics_without_start.pill_width < metrics_with_start.pill_width - 20.0,
            "hiding Start button must shrink capsule width ({} vs {})",
            metrics_without_start.pill_width,
            metrics_with_start.pill_width
        );

        // Hitbox for first pinned app (Edge) matches its updated layout coordinates
        let edge_idx = model.item_index_for_pinned(0).expect("Edge item expected");
        let edge = &model.items[edge_idx];
        assert_eq!(
            model.hit_test_icon(edge.layout_cx, edge.layout_bottom - edge.layout_size * 0.5),
            Some(edge_idx)
        );
        // Drag-reorder still maps pinned indices accurately without Start button
        assert!(model.move_pinned_item(1, 0));
        assert_eq!(model.config.dock.pinned_apps[0].name, "Steam");
        assert_eq!(model.config.dock.pinned_apps[1].name, "Edge");
    }

    #[test]
    fn pinned_shortcuts_aumids_and_squirrel_merge_without_duplicates() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Telegram".into(),
                path: r"C:\Users\u\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Telegram Desktop\Telegram.lnk".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Antigravity".into(),
                path: r"shell:AppsFolder\Google.Antigravity_abc!Antigravity.App".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Discord".into(),
                path: r"C:\Users\u\AppData\Local\Discord\Update.exe".into(),
                args: "--processStart Discord.exe".into(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Code".into(),
                path: r"C:\Apps\Code.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let live = vec![
            WindowInfo {
                hwnd: 1,
                title: "Telegram".into(),
                exe_path: r"C:\Users\u\AppData\Roaming\Telegram Desktop\Telegram.exe".into(),
                exe_name: "Telegram".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 2,
                title: "Antigravity".into(),
                exe_path: r"C:\Program Files\Antigravity\Antigravity.exe".into(),
                exe_name: "Antigravity".into(),
                is_minimized: false,
                is_active: true,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 3,
                title: "Discord".into(),
                exe_path: r"C:\Users\u\AppData\Local\Discord\app-1.0.9\Discord.exe".into(),
                exe_name: "Discord".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            // Must NOT merge with pinned Code.exe!
            WindowInfo {
                hwnd: 4,
                title: "Codex".into(),
                exe_path: r"C:\Apps\Codex.exe".into(),
                exe_name: "Codex".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
        ];
        model.sync_windows(&live);

        let tg = model
            .items
            .iter()
            .find(|it| it.label == "Telegram")
            .unwrap();
        let ag = model
            .items
            .iter()
            .find(|it| it.label == "Antigravity")
            .unwrap();
        let dc = model.items.iter().find(|it| it.label == "Discord").unwrap();
        let cd = model.items.iter().find(|it| it.label == "Code").unwrap();
        assert_eq!(tg.windows.len(), 1);
        assert_eq!(ag.windows.len(), 1);
        assert_eq!(dc.windows.len(), 1);
        assert!(cd.windows.is_empty());
        // Only Codex should sit in unpinned running section!
        let running: Vec<_> = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::RunningApp { .. }))
            .collect();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].label, "Codex");
    }

    #[test]
    fn unpinned_running_apps_stay_visible_when_all_sys_buttons_and_pins_are_empty() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps.clear();

        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 77,
            title: "Notepad".into(),
            exe_path: r"C:\Windows\System32\notepad.exe".into(),
            exe_name: "Notepad".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        assert_eq!(model.items.len(), 1);
        assert!(matches!(
            model.items[0].kind,
            DockItemKind::RunningApp { .. }
        ));
        assert_eq!(model.items[0].label, "Notepad");
    }

    #[test]
    fn squirrel_update_exe_pins_do_not_collide_on_pin_or_unpin() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps.clear();
        let mut model = DockModel::new(cfg);

        let discord = PinnedApp {
            name: "Discord".into(),
            path: r"C:\Users\u\AppData\Local\Discord\Update.exe".into(),
            args: r#"--processStart "Discord.exe""#.into(),
            icon_path: None,
            aumid: None,
        };
        let slack = PinnedApp {
            name: "Slack".into(),
            path: r"C:\Users\u\AppData\Local\Slack\Update.exe".into(),
            args: "--processStart Slack.exe".into(),
            icon_path: None,
            aumid: None,
        };
        assert_eq!(model.pin_app_entry(discord.clone(), None), Some(0));
        assert_eq!(model.pin_app_entry(slack.clone(), None), Some(1));
        assert_eq!(model.config.dock.pinned_apps.len(), 2);

        // Unpinning Discord must leave Slack intact!
        model.unpin_app_entry(&discord.path, &discord.args, discord.aumid.as_deref());
        assert_eq!(model.config.dock.pinned_apps.len(), 1);
        assert_eq!(model.config.dock.pinned_apps[0].name, "Slack");
    }

    #[test]
    fn exact_exe_pin_claims_window_before_earlier_heuristic_pin() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![
            // Earlier shortcut whose name could loosely match
            PinnedApp {
                name: "Barcode".into(),
                path: r"shell:AppsFolder\Vendor.Barcode_123!Barcode.App".into(),
                args: String::new(),
                icon_path: Some(r"C:\Windows\explorer.exe".into()),
                aumid: None,
            },
            // Exact pin for Code.exe
            PinnedApp {
                name: "Code".into(),
                path: r"C:\Apps\Code.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 99,
            title: "Code".into(),
            exe_path: r"C:\Apps\Code.exe".into(),
            exe_name: "Code".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        let barcode = model.items.iter().find(|i| i.label == "Barcode").unwrap();
        let code = model.items.iter().find(|i| i.label == "Code").unwrap();
        assert!(barcode.windows.is_empty());
        assert_eq!(code.windows.len(), 1);
    }

    #[test]
    fn pinned_steam_matches_steamwebhelper_without_duplicate_icon() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 201,
            title: "Steam".into(),
            exe_path: r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe".into(),
            exe_name: "steamwebhelper".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        let steam = model.items.iter().find(|i| i.label == "Steam").unwrap();
        assert_eq!(steam.windows.len(), 1);
        assert!(model
            .items
            .iter()
            .all(|i| !matches!(i.kind, DockItemKind::RunningApp { .. })));

        // Explicit `RelaunchCommand` matches cleanly without needing any helper heuristic.
        model.sync_windows(&[WindowInfo {
            hwnd: 202,
            title: "Steam".into(),
            exe_path: r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe".into(),
            exe_name: "steamwebhelper".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#.into(),
            relaunch_display_name: String::new(),
        }]);
        let steam2 = model.items.iter().find(|i| i.label == "Steam").unwrap();
        assert_eq!(steam2.windows.len(), 1);
    }

    #[test]
    fn shared_system_dirs_never_false_merge_unrelated_apps() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Notepad".into(),
            path: r"C:\Windows\System32\notepad.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 301,
            title: "Calculator".into(),
            exe_path: r"C:\Windows\System32\calc.exe".into(),
            exe_name: "calc".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        let notepad = model.items.iter().find(|i| i.label == "Notepad").unwrap();
        assert!(notepad.windows.is_empty());
        assert_eq!(
            model
                .items
                .iter()
                .filter(|i| matches!(i.kind, DockItemKind::RunningApp { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn pinned_uwp_aumid_matches_running_uwp_window_aumid() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "My App".into(),
            path: r"shell:AppsFolder\Vendor.CustomApp_1234567890abc!App".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 401,
            title: "Window".into(),
            exe_path: r"C:\Program Files\WindowsApps\Vendor.CustomApp\host.exe".into(),
            exe_name: "host".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: "Vendor.CustomApp_1234567890abc!App".into(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        let app = model.items.iter().find(|i| i.label == "My App").unwrap();
        assert_eq!(app.windows.len(), 1);
        assert!(model
            .items
            .iter()
            .all(|i| !matches!(i.kind, DockItemKind::RunningApp { .. })));
    }

    #[test]
    fn pinned_steam_never_absorbs_steam_games_non_steam_games_or_other_launchers() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);

        // Steam closed to tray; CS2 launched by Steam and living inside Steam\steamapps\common.
        let cs2 = WindowInfo {
            hwnd: 501,
            title: "Counter-Strike 2".into(),
            exe_path: r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe".into(),
            exe_name: "cs2".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        let non_steam = WindowInfo {
            hwnd: 502,
            title: "Indie Game".into(),
            exe_path: r"D:\Games\IndieGame\indie.exe".into(),
            exe_name: "indie".into(),
            is_minimized: false,
            is_active: false,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        let ubisoft = WindowInfo {
            hwnd: 503,
            title: "Ubisoft Connect".into(),
            exe_path: r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\upc.exe".into(),
            exe_name: "upc".into(),
            is_minimized: false,
            is_active: false,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        model.sync_windows(&[cs2.clone(), non_steam.clone(), ubisoft.clone()]);

        let steam = model.items.iter().find(|i| i.label == "Steam").unwrap();
        assert!(steam.windows.is_empty());
        let running: Vec<&str> = model
            .items
            .iter()
            .filter(|i| matches!(i.kind, DockItemKind::RunningApp { .. }))
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(running, vec!["cs2", "indie", "upc"]);

        // Once Steam UI (`steamwebhelper.exe`) opens too, Steam claims only itself and CS2 stays separate.
        let steam_ui = WindowInfo {
            hwnd: 504,
            title: "Steam".into(),
            exe_path: r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe".into(),
            exe_name: "steamwebhelper".into(),
            is_minimized: false,
            is_active: false,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        };
        model.sync_windows(&[steam_ui, cs2, non_steam, ubisoft]);

        let steam_open = model.items.iter().find(|i| i.label == "Steam").unwrap();
        assert_eq!(steam_open.windows.len(), 1);
        assert_eq!(steam_open.windows[0].hwnd, 504);
        let running_after: Vec<&str> = model
            .items
            .iter()
            .filter(|i| matches!(i.kind, DockItemKind::RunningApp { .. }))
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(running_after, vec!["cs2", "indie", "upc"]);
    }

    #[test]
    fn steam_game_shortcut_args_do_not_collide_with_or_claim_steam() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        let steam_pin = PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        };
        let cs2_shortcut = PinnedApp {
            name: "Counter-Strike 2".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: "-applaunch 730".into(),
            icon_path: Some(r"C:\Program Files (x86)\Steam\steam\games\cs2.ico".into()),
            aumid: None,
        };
        assert_ne!(
            pinned_identity_key(&steam_pin),
            pinned_identity_key(&cs2_shortcut)
        );

        cfg.dock.pinned_apps = vec![cs2_shortcut, steam_pin];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 601,
            title: "Steam".into(),
            exe_path: r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe".into(),
            exe_name: "steamwebhelper".into(),
            is_minimized: false,
            is_active: true,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }]);
        let cs2 = model
            .items
            .iter()
            .find(|i| i.label == "Counter-Strike 2")
            .unwrap();
        let steam = model.items.iter().find(|i| i.label == "Steam").unwrap();
        assert!(cs2.windows.is_empty());
        assert_eq!(steam.windows.len(), 1);
    }

    #[test]
    fn shell_aumid_and_relaunch_command_separate_pwas_and_games_universally() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Microsoft Edge".into(),
                path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: Some("MSEdge".into()),
            },
            PinnedApp {
                name: "YouTube".into(),
                path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                args: "--app-id=yt123".into(),
                icon_path: None,
                aumid: Some("MSEdge._crx_yt123".into()),
            },
            PinnedApp {
                name: "Discord".into(),
                path: r"C:\Users\u\AppData\Local\Discord\Update.exe".into(),
                args: "--processStart Discord.exe".into(),
                icon_path: None,
                aumid: Some("com.squirrel.Discord.Discord".into()),
            },
            PinnedApp {
                name: "Suite App".into(),
                path: r"D:\Portable\Suite\launcher.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[
            WindowInfo {
                hwnd: 801,
                title: "Edge".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                exe_name: "msedge".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: "MSEdge".into(),
                relaunch_command: r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe""#.into(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 802,
                title: "YouTube".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                exe_name: "msedge".into(),
                is_minimized: false,
                is_active: true,
                on_other_desktop: false,
                aumid: "MSEdge._crx_yt123".into(),
                relaunch_command: r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --app-id=yt123"#.into(),
                relaunch_display_name: "YouTube".into(),
            },
            WindowInfo {
                hwnd: 803,
                title: "Spotify Web".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                exe_name: "msedge".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: "MSEdge._crx_sp456".into(),
                relaunch_command: r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --app-id=sp456"#.into(),
                relaunch_display_name: "Spotify Web".into(),
            },
            WindowInfo {
                hwnd: 804,
                title: "Discord".into(),
                exe_path: r"C:\Users\u\AppData\Local\Discord\app-1.0.9999\Discord.exe".into(),
                exe_name: "Discord".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: "com.squirrel.Discord.Discord".into(),
                relaunch_command: r#""C:\Users\u\AppData\Local\Discord\Update.exe" --processStart Discord.exe"#.into(),
                relaunch_display_name: "Discord".into(),
            },
            // Another tool inside a subdirectory of a portable suite MUST NOT merge into Suite App!
            WindowInfo {
                hwnd: 805,
                title: "Subtool".into(),
                exe_path: r"D:\Portable\Suite\tools\other_tool.exe".into(),
                exe_name: "other_tool".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
        ]);

        let edge = model
            .items
            .iter()
            .find(|i| i.label == "Microsoft Edge")
            .unwrap();
        let yt = model.items.iter().find(|i| i.label == "YouTube").unwrap();
        let dc = model.items.iter().find(|i| i.label == "Discord").unwrap();
        let suite = model.items.iter().find(|i| i.label == "Suite App").unwrap();
        assert_eq!(edge.windows[0].hwnd, 801);
        assert_eq!(yt.windows[0].hwnd, 802);
        assert_eq!(dc.windows[0].hwnd, 804);
        assert!(suite.windows.is_empty());

        let running: Vec<&str> = model
            .items
            .iter()
            .filter(|i| matches!(i.kind, DockItemKind::RunningApp { .. }))
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(running, vec!["Spotify Web", "other_tool"]);

        // Canonical pinning preserves UWP `shell:AppsFolder\<AUMID>` and PWA `RelaunchCommand`.
        let uwp_win = WindowInfo {
            hwnd: 901,
            title: "Calculator".into(),
            exe_path: r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_8wekyb3d8bbwe\CalculatorApp.exe".into(),
            exe_name: "CalculatorApp".into(),
            is_minimized: false,
            is_active: false,
            on_other_desktop: false,
            aumid: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
            relaunch_command: String::new(),
            relaunch_display_name: "Calculator".into(),
        };
        let (lbl, icon, pin) = resolve_canonical_window_app(&uwp_win);
        assert_eq!(lbl, "Calculator");
        assert_eq!(
            icon,
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        );
        assert_eq!(
            pin.path,
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        );
        assert_eq!(
            pin.aumid.as_deref(),
            Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")
        );
    }

    #[test]
    fn epic_keeps_helper_merged_and_game_separate_without_parent_hacks() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Epic Games".into(),
                path: r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            PinnedApp {
                name: "Playnite".into(),
                path: r"C:\Apps\Playnite\Playnite.DesktopApp.exe".into(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[
            WindowInfo {
                hwnd: 701,
                title: "Epic Games Launcher".into(),
                exe_path: r"C:\Program Files (x86)\Epic Games\Launcher\Engine\Binaries\Win64\EpicWebHelper.exe".into(),
                exe_name: "EpicWebHelper".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 702,
                title: "Fortnite".into(),
                exe_path: r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe".into(),
                exe_name: "FortniteClient-Win64-Shipping".into(),
                is_minimized: false,
                is_active: true,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 703,
                title: "Hades".into(),
                exe_path: r"D:\SteamLibrary\steamapps\common\Hades\x64\Hades.exe".into(),
                exe_name: "Hades".into(),
                is_minimized: false,
                is_active: false,
                on_other_desktop: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
        ]);
        let epic = model
            .items
            .iter()
            .find(|i| i.label == "Epic Games")
            .unwrap();
        let playnite = model.items.iter().find(|i| i.label == "Playnite").unwrap();
        assert_eq!(epic.windows.len(), 1);
        assert_eq!(epic.windows[0].hwnd, 701);
        assert!(playnite.windows.is_empty());
        let running: Vec<&str> = model
            .items
            .iter()
            .filter(|i| matches!(i.kind, DockItemKind::RunningApp { .. }))
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(running, vec!["FortniteClient-Win64-Shipping", "Hades"]);
    }

    #[test]
    fn legacy_exe_pin_and_lnk_aumid_pin_deduplicate_upgrade_and_unpin_cleanly() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);

        // Dropping `Steam.lnk` (which carries `Valve.Steam.Client` + `.lnk` icon) onto Dock
        // must NOT create a duplicate Steam pin — it upgrades the existing pin in place!
        let dropped_lnk = PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: Some(
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Steam\Steam.lnk".into(),
            ),
            aumid: Some("Valve.Steam.Client".into()),
        };
        assert_eq!(model.pin_app_entry(dropped_lnk.clone(), None), None);
        assert_eq!(model.config.dock.pinned_apps.len(), 1);
        assert_eq!(
            model.config.dock.pinned_apps[0].aumid.as_deref(),
            Some("Valve.Steam.Client")
        );

        // Launchpad key list includes `.exe`, `.lnk` icon_path, and `shell:AppsFolder\<AUMID>`.
        let lp_keys = collect_dock_pinned_launchpad_keys(&model.config.dock.pinned_apps);
        assert!(lp_keys.iter().any(|k| k.ends_with("Steam.lnk")));
        assert!(lp_keys
            .iter()
            .any(|k| k.eq_ignore_ascii_case("shell:AppsFolder\\valve.steam.client")));

        // Conversely, unpinning via a bare `.exe` probe OR via the `.lnk` AUMID probe removes it.
        model.unpin_app_entry(r"C:\Program Files (x86)\Steam\steam.exe", "", None);
        assert!(model.config.dock.pinned_apps.is_empty());

        // Scoped game shortcut (`-applaunch 730`) still stays distinct from `Steam`!
        let steam_bare = PinnedApp {
            name: "Steam".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        };
        let cs2_pin = PinnedApp {
            name: "Counter-Strike 2".into(),
            path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            args: "-applaunch 730".into(),
            icon_path: None,
            aumid: None,
        };
        assert!(!pinned_entries_match(&steam_bare, &cs2_pin));
    }

    #[test]
    fn dock_wave_follows_the_cursor_without_lag_once_hover_is_open() {
        let mut cfg = AppConfig::default();
        cfg.animations.enabled = true;
        cfg.animations.reduced_motion = false;
        let mut model = DockModel::new(cfg);
        model.mouse_x = Some(400.0);
        for _ in 0..120 {
            model.update_and_layout(0.016, 800.0, 120.0);
        }
        model.mouse_x = Some(460.0);
        model.update_and_layout(0.016, 800.0, 120.0);
        let mut icons = 0;
        for item in model.items.iter().filter(|it| !it.is_separator()) {
            icons += 1;
            assert!((item.size_spring.value - item.size_spring.target).abs() < 0.05);
        }
        assert!(icons > 0);
    }

    #[test]
    fn a_full_dock_shrinks_until_every_icon_is_on_the_screen() {
        for (count, range) in [(45, 140.0), (60, 140.0), (60, 280.0), (90, 280.0)] {
            let mut cfg = AppConfig::default();
            cfg.dock.icon_size = 48.0;
            cfg.dock.max_icon_size = 76.0;
            cfg.dock.magnification_range = range;
            cfg.animations.enabled = true;
            cfg.animations.reduced_motion = false;
            let mut model = DockModel::new(cfg);
            let template = model
                .items
                .iter()
                .find(|it| !it.is_separator())
                .cloned()
                .expect("the default Dock has icons");
            model.items = vec![template; count];
            model.available_width = 2544.0;
            assert!(model.fit().icon_size < 48.0, "{count} icons need less room");
            let width = model.max_possible_pill_width().min(2544.0);
            for at in [0.02, 0.25, 0.5, 0.75, 0.98] {
                model.mouse_x = Some(width * at);
                for _ in 0..240 {
                    model.update_and_layout(0.008, width, 120.0);
                }
                let first = &model.items[0];
                let last = &model.items[count - 1];
                assert!(
                    first.layout_cx - first.layout_size * 0.5 >= -0.5,
                    "{count} icons, range {range}, pointer {at}: left {}",
                    first.layout_cx - first.layout_size * 0.5
                );
                assert!(last.layout_cx + last.layout_size * 0.5 <= width + 0.5);
            }
        }
    }

    #[test]
    fn a_dock_that_fits_keeps_its_size() {
        let mut model = DockModel::new(AppConfig::default());
        model.available_width = 2544.0;
        let fit = model.fit();
        assert_eq!(fit.icon_size, model.config.dock.icon_size);
        assert_eq!(fit.icon_spacing, model.config.dock.icon_spacing);
    }

    #[test]
    fn dock_hover_envelope_eases_smoothly_and_is_interruptible() {
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 48.0;
        cfg.dock.max_icon_size = 76.0;
        cfg.animations.enabled = true;
        cfg.animations.reduced_motion = false;
        let mut model = DockModel::new(cfg);
        model.mouse_x = Some(400.0);
        let (anim1, _) = model.update_and_layout(0.016, 800.0, 120.0);
        assert!(anim1);
        assert!(model.hover_envelope.value > 0.0);
        assert!(
            model.hover_envelope.value < 0.85,
            "first frame must ease smoothly instead of snapping to 1.0"
        );
        let mid = model.hover_envelope.value;
        // Interrupt mid-entry by leaving the Dock edge: target flips immediately to 0.0 and
        // momentum reverses smoothly back toward 0.0 without snapping.
        model.mouse_x = None;
        for _ in 0..8 {
            model.update_and_layout(0.016, 800.0, 120.0);
        }
        assert_eq!(model.hover_envelope.target, 0.0);
        assert!(
            model.hover_envelope.value < mid,
            "expected interrupted spring to reverse back below {mid}, got {}",
            model.hover_envelope.value
        );
    }

    #[test]
    fn dock_hitbox_has_no_dead_zone_between_adjacent_icons() {
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 48.0;
        cfg.dock.max_icon_size = 76.0;
        cfg.dock.icon_spacing = 8.0;
        let mut model = DockModel::new(cfg);
        model.update_and_layout(0.016, 900.0, 120.0);
        let pair = model
            .items
            .windows(2)
            .enumerate()
            .find(|(_, w)| !w[0].is_separator() && !w[1].is_separator());
        if let Some((idx, w)) = pair {
            let mid_x = (w[0].layout_cx + w[1].layout_cx) * 0.5;
            let mid_y = w[0].layout_bottom - w[0].layout_size * 0.5;
            let hit = model.hit_test_icon(mid_x, mid_y);
            assert!(
                hit == Some(idx) || hit == Some(idx + 1),
                "expected no dead zone between adjacent icons"
            );
        }
    }

    #[test]
    fn dock_hide_spring_respects_intensity_without_double_scaling() {
        let mut cfg = AppConfig::default();
        cfg.animations.enabled = true;
        cfg.animations.intensity = 0.5;
        let model = DockModel::new(cfg);
        let expected = SpringConfig::scaled_dock_hide(
            model.config.dock.slide_speed * model.config.animations.effective_intensity(),
            false,
        );
        assert!((model.visible_slide.config.stiffness - expected.stiffness).abs() < 0.01);
    }

    #[test]
    fn a_dock_that_slides_in_is_not_clipped_to_where_it_was_hidden() {
        let mut model = DockModel::new(AppConfig::default());
        let (w, h) = (1200.0, 162.0);
        let (_, rest) = model.update_and_layout(0.016, w, h);
        let at_rest = model.resting_region(w, h, rest.pill_width);
        model.visible_slide.snap(96.0);
        let (_, hidden) = model.update_and_layout(0.001, w, h);
        assert!(hidden.pill_top > h, "the test needs a Dock below the edge");
        let region = model.resting_region(w, h, hidden.pill_width);
        assert_eq!(region, at_rest);
        let (left, top, right, bottom) = region;
        assert!(left <= rest.pill_left && right >= rest.pill_left + rest.pill_width);
        assert!(top <= rest.pill_top && bottom >= rest.pill_top + rest.pill_height);
    }

    #[test]
    fn update_and_layout_detailed_distinguishes_pure_slide_from_content_anim() {
        let mut cfg = AppConfig::default();
        cfg.animations.enabled = true;
        cfg.animations.reduced_motion = false;
        let mut model = DockModel::new(cfg);
        // Settle initial resting layout.
        let _ = model.update_and_layout_detailed(0.016, 1200.0, 140.0);

        // Pure vertical auto-hide slide must report `(true, false, _)` so GPU TranslateY handles it.
        model.visible_slide.snap(0.0);
        model.visible_slide.set_target(80.0);
        let (still, content, _) = model.update_and_layout_detailed(0.008, 1200.0, 140.0);
        assert!(still, "visible_slide step must keep animating=true");
        assert!(
            !content,
            "pure visible_slide step must report content_animating=false"
        );

        // Hover magnification must report `(true, true, _)` so D2D redraws icon sizes.
        model.visible_slide.snap(80.0);
        model.set_mouse_position(Some(600.0));
        let (still2, content2, _) = model.update_and_layout_detailed(0.008, 1200.0, 140.0);
        assert!(still2);
        assert!(
            content2,
            "hover magnification step must report content_animating=true"
        );
    }

    fn test_window(hwnd: isize, title: &str, exe: &str, active: bool) -> WindowInfo {
        WindowInfo {
            hwnd,
            title: title.into(),
            exe_path: exe.into(),
            exe_name: "app".into(),
            is_minimized: false,
            is_active: active,
            on_other_desktop: false,
            aumid: String::new(),
            relaunch_command: String::new(),
            relaunch_display_name: String::new(),
        }
    }

    #[test]
    fn a_click_prefers_windows_of_the_current_virtual_desktop() {
        let window = |hwnd, active, minimized, elsewhere| WindowInfo {
            is_minimized: minimized,
            on_other_desktop: elsewhere,
            ..test_window(hwnd, "Alpha", r"C:\Apps\alpha.exe", active)
        };
        let item = |windows| DockItem {
            windows,
            ..DockModel::make_separator("run:alpha")
        };

        // Only on another desktop: go there instead of starting the app again.
        let away = item(vec![window(1, false, false, true)]);
        assert!(away.is_running());
        assert_eq!(away.primary_hwnd(), Some(1));
        assert_eq!(away.next_window_here(), None);

        // A minimized window here comes before an open one elsewhere.
        let both = item(vec![
            window(1, false, false, true),
            window(2, false, true, false),
        ]);
        assert_eq!(both.primary_hwnd(), Some(2));

        // Clicks on the active app go through the windows here and never leave the desktop.
        let one_here = item(vec![
            window(1, true, false, false),
            window(2, false, false, true),
        ]);
        assert_eq!(one_here.primary_hwnd(), Some(1));
        assert_eq!(one_here.next_window_here(), None);
        let two_here = item(vec![
            window(1, false, false, false),
            window(2, true, false, false),
            window(3, false, false, true),
        ]);
        assert_eq!(two_here.next_window_here(), Some(1));
    }

    #[test]
    fn window_event_burst_preserves_layout_and_springs_of_existing_items() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Alpha".into(),
            path: r"C:\Apps\alpha.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);
        let alpha = test_window(1, "Alpha", r"C:\Apps\alpha.exe", false);
        let beta = test_window(2, "Beta", r"C:\Apps\beta.exe", true);
        model.sync_windows(&[alpha.clone(), beta.clone()]);
        model.set_mouse_position(Some(260.0));
        for _ in 0..12 {
            model.update_and_layout(0.016, 800.0, 120.0);
        }
        let snapshot = |it: &DockItem| {
            (
                it.layout_cx,
                it.layout_bottom,
                it.layout_size,
                it.size_spring.value,
                it.size_spring.target,
                it.bounce_spring.value,
            )
        };
        let before: Vec<(String, (f32, f32, f32, f32, f32, f32))> = model
            .items
            .iter()
            .map(|it| (it.id.clone(), snapshot(it)))
            .collect();
        assert!(before.iter().any(|(_, s)| s.0 > 0.0));

        // Burst of title/focus/window-count events while hovered during startup.
        let mut beta_changed = test_window(2, "Loading...", r"C:\Apps\beta.exe", false);
        beta_changed.is_minimized = true;
        let extra_beta = test_window(3, "Second", r"C:\Apps\beta.exe", true);
        assert!(model.sync_windows(&[alpha, beta_changed, extra_beta]));

        for (id, prev) in before {
            let it = model
                .items
                .iter()
                .find(|it| it.id == id)
                .expect("existing item survives sync");
            let now = snapshot(it);
            for (a, b) in [
                (prev.0, now.0),
                (prev.1, now.1),
                (prev.2, now.2),
                (prev.3, now.3),
                (prev.4, now.4),
                (prev.5, now.5),
            ] {
                assert!(
                    (a - b).abs() < 1e-6,
                    "item {id} reset from {prev:?} to {now:?}"
                );
            }
        }
    }

    #[test]
    fn running_app_identity_survives_group_key_change_without_reorder_or_duplicate() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps.clear();
        let mut model = DockModel::new(cfg);
        let alpha = test_window(1, "Alpha", r"C:\Apps\alpha.exe", true);
        let beta = test_window(2, "Beta", r"C:\Apps\beta.exe", false);
        model.sync_windows(&[alpha.clone(), beta.clone()]);
        model.set_mouse_position(Some(240.0));
        for _ in 0..8 {
            model.update_and_layout(0.016, 800.0, 120.0);
        }
        let order_before: Vec<String> = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::RunningApp { .. }))
            .map(|it| it.id.clone())
            .collect();
        assert_eq!(order_before.len(), 2);
        let alpha_before = model
            .items
            .iter()
            .find(|it| it.id == order_before[0])
            .unwrap();
        let layout_before = (
            alpha_before.layout_cx,
            alpha_before.layout_bottom,
            alpha_before.layout_size,
        );
        let spring_before = (
            alpha_before.size_spring.value,
            alpha_before.size_spring.target,
            alpha_before.bounce_spring.value,
        );

        // Same hwnd starts reporting a shell AUMID -> group key changes exe: -> aumid:.
        let mut alpha_now = alpha;
        alpha_now.aumid = "Vendor.Alpha!App".into();
        alpha_now.title = "Alpha Ready".into();
        model.sync_windows(&[beta, alpha_now]);

        let running: Vec<&DockItem> = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::RunningApp { .. }))
            .collect();
        let order_after: Vec<&str> = running.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(
            order_after.len(),
            2,
            "key change must not duplicate the app"
        );
        assert_eq!(
            order_after,
            order_before.iter().map(String::as_str).collect::<Vec<_>>()
        );
        let alpha_after = running[0];
        assert_eq!(alpha_after.windows.len(), 1);
        assert_eq!(alpha_after.windows[0].hwnd, 1);
        assert_eq!(
            (
                alpha_after.layout_cx,
                alpha_after.layout_bottom,
                alpha_after.layout_size
            ),
            layout_before
        );
        assert_eq!(
            (
                alpha_after.size_spring.value,
                alpha_after.size_spring.target,
                alpha_after.bounce_spring.value
            ),
            spring_before
        );
    }

    #[test]
    fn mark_grows_with_the_window_state_and_shrinks_away_on_close() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![PinnedApp {
            name: "Alpha".into(),
            path: r"C:\Apps\alpha.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }];
        let mut model = DockModel::new(cfg);
        fn settle(model: &mut DockModel) -> Option<glass_gfx::StateMark> {
            for _ in 0..240 {
                model.update_and_layout(1.0 / 120.0, 1200.0, 200.0);
            }
            let item = model.items.iter().find(|i| i.label == "Alpha").unwrap();
            model.mark(item)
        }
        assert_eq!(settle(&mut model), None);

        let front = test_window(1, "Alpha", r"C:\Apps\alpha.exe", true);
        let mut open = front.clone();
        open.is_active = false;
        let mut minimized = open.clone();
        minimized.is_minimized = true;

        assert!(model.sync_windows(&[front]));
        let front = settle(&mut model).unwrap();
        assert!(model.sync_windows(std::slice::from_ref(&open)));
        let dot = settle(&mut model).unwrap();
        // A background window that gets minimized changes nothing but the mark.
        assert!(model.sync_windows(std::slice::from_ref(&minimized)));
        assert!(!model.sync_windows(&[minimized]));
        let small = settle(&mut model).unwrap();

        assert!(front.half_w > front.half_h && front.accent == 1.0);
        assert!(dot.half_w == dot.half_h && dot.accent == 0.0);
        assert!(small.half_w < dot.half_w && small.alpha < dot.alpha);

        assert!(model.sync_windows(&[]));
        assert_eq!(settle(&mut model), None);
    }
}
