//! Zero-idle Windows Notification Bridge.
//!
//! Portable mode (single standalone `glass_shell.exe`, zero registration, zero external DLLs):
//! - Watches `%LOCALAPPDATA%\Microsoft\Windows\Notifications\` using a blocking Win32 kernel
//!   change notification (`FindFirstChangeNotificationW` + `WaitForMultipleObjects`, 0% idle CPU).
//! - Reads `wpndatabase.db` together with `wpndatabase.db-wal` and `wpndatabase.db-shm` via our
//!   pure-Rust shared-read SQLite 3 + WAL reader (`wpn_sqlite.rs`), dropping raw DB buffers
//!   immediately after parsing.
//! - Resolves AUMID -> friendly name & icon across 160+ desktop/laptop/OEM/system apps, Registry
//!   `AppUserModelId`, `FOLDERID_AppsFolder`, and browser web-notification `attribution` domains.
//!
//! The Microsoft Store build never opens that database: `ToastSource` reads the supported
//! `UserNotificationListener` there (`notification_listener.rs`).

use crate::adaptive_profiles::{lookup_profile_by_aumid_or_name, AppProfileCategory};
use crate::com_guard::ComApartmentGuard;
use crate::notification_listener::ListenerSource;
use crate::state_watch::{Event, Key};
use crate::wpn_sqlite::{
    extract_site_domain_from_attribution, parse_toast_xml, read_wpn_notifications_from_dir,
    WpnRawNotification,
};
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::HSTRING;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, TreeScope_Descendants,
    UIA_ComboBoxControlTypeId, UIA_EditControlTypeId, UIA_TextControlTypeId,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    FOLDERID_Pictures, FOLDERID_Screenshots, IShellItem, SHCreateItemFromParsingName,
    SHGetKnownFolderPath, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    ShowWindowAsync, SW_HIDE,
};
use windows::UI::Notifications::ToastNotificationManager;
pub const MAX_CAPTURED_NOTIFICATIONS: usize = 32;
pub const MAX_APP_NAME_CHARS: usize = 64;
pub const MAX_TITLE_CHARS: usize = 120;
pub const MAX_BODY_CHARS: usize = 240;
const MAX_AUMID_META_CACHE: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NotificationCategory {
    Messenger,
    MediaPlayer,
    GamingLauncher,
    BrowserWebApp,
    SystemUtility,
    ReminderCalendar,
    #[default]
    General,
}

/// Returns the preferred banner dwell duration in milliseconds for a notification category.
pub fn category_dwell_ms(cat: NotificationCategory) -> u64 {
    match cat {
        NotificationCategory::ReminderCalendar => 7_000,
        NotificationCategory::Messenger => 5_500,
        NotificationCategory::SystemUtility => 3_800,
        NotificationCategory::MediaPlayer
        | NotificationCategory::GamingLauncher
        | NotificationCategory::BrowserWebApp
        | NotificationCategory::General => 4_800,
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn looks_like_raw_aumid_hash(s: &str) -> bool {
    let t = s.trim();
    t.is_empty()
        || t.contains('!')
        || t.contains('{')
        || t.contains('}')
        || t.starts_with('@')
        || (t.contains('_') && t.len() >= 18)
        || (t.len() >= 24 && !t.contains(' ') && t.contains('.'))
}

#[derive(Debug, Clone, Default)]
struct ResolvedAumidMeta {
    display_name: Option<String>,
    icon_uri: Option<String>,
}

static AUMID_META_CACHE: OnceLock<Mutex<HashMap<String, ResolvedAumidMeta>>> = OnceLock::new();

fn aumid_meta_cache() -> &'static Mutex<HashMap<String, ResolvedAumidMeta>> {
    AUMID_META_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Clears cached dynamic AUMID display-name / icon metadata (tiny strings only).
pub fn clear_notification_aumid_cache() {
    if let Ok(mut g) = aumid_meta_cache().lock() {
        g.clear();
        g.shrink_to_fit();
    }
}

struct RegKeyGuard(HKEY);
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Closes owned registry key handle opened by `RegOpenKeyExW`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn read_reg_sz_value(hkey: HKEY, name: &str) -> Option<String> {
    let wname: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut val_type = REG_VALUE_TYPE::default();
    let mut bytes_len = 0u32;
    // SAFETY: Queries size of a registry string value on a valid open `HKEY`.
    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut bytes_len),
        )
        .is_err()
            || !(2..=4096).contains(&bytes_len)
            || (val_type != REG_SZ && val_type != REG_EXPAND_SZ)
        {
            return None;
        }
        let words_len = (bytes_len as usize).div_ceil(2);
        let mut buf = vec![0u16; words_len];
        let mut out_len = (words_len * 2) as u32;
        if RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut out_len),
        )
        .is_err()
        {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn query_registry_aumid_meta(aumid: &str) -> ResolvedAumidMeta {
    let trimmed = aumid.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return ResolvedAumidMeta::default();
    }
    let subkey = format!("Software\\Classes\\AppUserModelId\\{trimmed}");
    let wsub: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut hkey = HKEY::default();
        // SAFETY: Opens read-only registry subkey closed by `RegKeyGuard`.
        let opened = unsafe { RegOpenKeyExW(root, PCWSTR(wsub.as_ptr()), 0, KEY_READ, &mut hkey) };
        if opened.is_ok() {
            let _guard = RegKeyGuard(hkey);
            let display_name = read_reg_sz_value(hkey, "DisplayName")
                .filter(|s| !s.starts_with('@') && !looks_like_raw_aumid_hash(s));
            let icon_uri = read_reg_sz_value(hkey, "IconUri");
            if display_name.is_some() || icon_uri.is_some() {
                return ResolvedAumidMeta {
                    display_name,
                    icon_uri,
                };
            }
        }
    }
    ResolvedAumidMeta::default()
}

fn query_apps_folder_display_name(aumid: &str) -> Option<String> {
    let trimmed = aumid.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let parsing = format!("shell:AppsFolder\\{trimmed}");
    let wide: Vec<u16> = parsing.encode_utf16().chain(Some(0)).collect();
    // SAFETY: Queries read-only `IShellItem` display name for `shell:AppsFolder\<aumid>`
    // and frees the CoTaskMem string returned by `GetDisplayName`.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let pw = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const _));
        name.map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !looks_like_raw_aumid_hash(s))
    }
}

fn resolve_dynamic_aumid_meta(aumid: &str) -> ResolvedAumidMeta {
    let key = aumid.trim();
    if key.is_empty() {
        return ResolvedAumidMeta::default();
    }
    if let Ok(g) = aumid_meta_cache().lock() {
        if let Some(hit) = g.get(key) {
            return hit.clone();
        }
    }
    let mut meta = query_registry_aumid_meta(key);
    if meta.display_name.is_none() {
        meta.display_name = query_apps_folder_display_name(key);
    }
    if let Ok(mut g) = aumid_meta_cache().lock() {
        if !g.contains_key(key) && g.len() >= MAX_AUMID_META_CACHE {
            if let Some(evict) = g.keys().next().cloned() {
                g.remove(&evict);
            }
        }
        g.insert(key.to_string(), meta.clone());
    }
    meta
}

/// Resolves Windows System Toast AUMIDs (Security/Defender, Update, Power/Battery, USB,
/// Bluetooth, Wi-Fi, Storage, Snipping Tool, Clock, Phone Link, Backup, Nearby Sharing).
fn resolve_windows_system_toast_name(combined_lower: &str) -> Option<&'static str> {
    let system_toasts: &[(&[&str], &str)] = &[
        (
            &[
                "windows.systemtoast.securityandmaintenance",
                "sechealthui",
                "windows defender",
                "windows security",
                "безопасность windows",
                "securityandmaintenance",
            ],
            "Windows Security",
        ),
        (
            &[
                "windows.systemtoast.windowsupdate",
                "windowsupdate",
                "windows update",
            ],
            "Windows Update",
        ),
        (
            &[
                "windows.systemtoast.lowbattery",
                "windows.systemtoast.batterysaver",
                "windows.systemtoast.power",
                "energy saver",
                "energysaver",
                "battery",
                "экономия заряда",
            ],
            "Power & Battery",
        ),
        (
            &[
                "windows.systemtoast.autoplay",
                "windows.systemtoast.devicesetup",
                "windows.systemtoast.usb",
                "usbdevice",
            ],
            "USB & Devices",
        ),
        (
            &[
                "windows.systemtoast.bthquickpair",
                "windows.systemtoast.bluetooth",
                "bluetooth",
                "airpods",
            ],
            "Bluetooth",
        ),
        (
            &[
                "windows.systemtoast.wifinetworkmanager",
                "windows.systemtoast.network",
                "windows.systemtoast.ncsi",
                "wi-fi",
                "wifi",
                "ethernet",
            ],
            "Wi-Fi & Network",
        ),
        (
            &[
                "windows.systemtoast.storagesense",
                "windows.systemtoast.diskspace",
                "storagesense",
            ],
            "Storage",
        ),
        (
            &["windows.systemtoast.nearbysharing", "nearbysharing"],
            "Nearby Sharing",
        ),
        (
            &["windows.systemtoast.backup", "windows.systemtoast.print"],
            "Windows System",
        ),
        (
            &["screensketch", "snippingtool", "snipping tool", "ножницы"],
            "Snipping Tool",
        ),
        (&["windowsalarms", "alarms", "часы"], "Clock"),
        (
            &["yourphone", "phoneexperiencehost", "phone link"],
            "Phone Link",
        ),
    ];
    for (needles, friendly) in system_toasts {
        if contains_any(combined_lower, needles) {
            return Some(*friendly);
        }
    }
    None
}

/// Normalizes a raw Windows display name or AUMID into a clean, user-friendly app label
/// using the 160+ app static catalog, Windows system toast table, and AUMID cleanup
/// (never exposing package-family hashes like `_8wekyb3d8bbwe!App` or GUID prefixes).
pub fn normalize_notification_app_name(raw_name: &str, aumid: &str) -> String {
    let combined = format!("{raw_name} {aumid}").to_ascii_lowercase();

    if let Some(sys) = resolve_windows_system_toast_name(&combined) {
        return sys.to_string();
    }
    if let Some(profile) = lookup_profile_by_aumid_or_name(raw_name, aumid) {
        return profile.display_name.to_string();
    }

    let candidate = if !looks_like_raw_aumid_hash(raw_name) {
        raw_name.trim().to_string()
    } else {
        // Strip GUID prefix, package-family hash suffix, and `!App` entry point.
        let src = if !aumid.trim().is_empty() {
            aumid.trim()
        } else {
            raw_name.trim()
        };
        let without_bang = src.split('!').next().unwrap_or(src);
        let without_guid = without_bang
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(without_bang);
        let without_pf = if let Some(idx) = without_guid.rfind('_') {
            let tail = &without_guid[idx + 1..];
            if tail.len() >= 10 && tail.chars().all(|c| c.is_ascii_alphanumeric()) {
                &without_guid[..idx]
            } else {
                without_guid
            }
        } else {
            without_guid
        };
        let cleaned = without_pf
            .strip_suffix(".exe")
            .or_else(|| without_pf.strip_suffix(".EXE"))
            .unwrap_or(without_pf);
        let seg = cleaned
            .rsplit('.')
            .find(|p| !p.trim().is_empty() && !p.eq_ignore_ascii_case("app"))
            .unwrap_or(cleaned)
            .replace(['_', '-'], " ");
        seg.trim().to_string()
    };

    if candidate.is_empty() {
        "Windows".to_string()
    } else {
        truncate_chars(&candidate, MAX_APP_NAME_CHARS)
    }
}

/// Resolves a rich display label for a notification from `(raw_name, aumid, attribution)`,
/// applying static 160+ app mapping, dynamic Registry / `FOLDERID_AppsFolder` fallback,
/// and browser web-notification site domain attribution.
pub fn resolve_notification_app_label(
    raw_name: &str,
    aumid: &str,
    attribution: Option<&str>,
    allow_os_lookup: bool,
) -> (String, Option<String>) {
    let combined = format!("{raw_name} {aumid}").to_ascii_lowercase();
    let static_sys = resolve_windows_system_toast_name(&combined);
    let static_profile = lookup_profile_by_aumid_or_name(raw_name, aumid);

    let mut icon_uri: Option<String> = None;
    let base_name = if let Some(sys) = static_sys {
        sys.to_string()
    } else if let Some(p) = static_profile {
        p.display_name.to_string()
    } else if !looks_like_raw_aumid_hash(raw_name) {
        truncate_chars(raw_name, MAX_APP_NAME_CHARS)
    } else if allow_os_lookup && !aumid.trim().is_empty() {
        let meta = resolve_dynamic_aumid_meta(aumid);
        icon_uri = meta.icon_uri;
        meta.display_name
            .map(|n| truncate_chars(&n, MAX_APP_NAME_CHARS))
            .unwrap_or_else(|| normalize_notification_app_name(raw_name, aumid))
    } else {
        normalize_notification_app_name(raw_name, aumid)
    };

    let is_browser = static_profile
        .map(|p| p.category == AppProfileCategory::Browser)
        .unwrap_or_else(|| {
            let l = base_name.to_ascii_lowercase();
            contains_any(
                &l,
                &[
                    "chrome",
                    "edge",
                    "firefox",
                    "brave",
                    "opera",
                    "vivaldi",
                    "arc",
                    "zen",
                    "waterfox",
                    "floorp",
                    "librewolf",
                    "yandex",
                    "tor browser",
                ],
            )
        });

    let final_name = if is_browser {
        if let Some(domain) = attribution.and_then(extract_site_domain_from_attribution) {
            truncate_chars(&format!("{base_name} · {domain}"), MAX_APP_NAME_CHARS)
        } else {
            base_name
        }
    } else {
        base_name
    };

    (final_name, icon_uri)
}

/// Pure classifier assigning a notification to its semantic GlassShell category.
pub fn classify_notification_category(
    app_name: &str,
    aumid: &str,
    title: &str,
    body: &str,
) -> NotificationCategory {
    let app_l = format!("{app_name} {aumid}").to_ascii_lowercase();
    let msg_l = format!("{title} {body}").to_ascii_lowercase();

    if let Some(profile) = lookup_profile_by_aumid_or_name(app_name, aumid) {
        match profile.category {
            AppProfileCategory::Messenger => return NotificationCategory::Messenger,
            AppProfileCategory::Media => return NotificationCategory::MediaPlayer,
            AppProfileCategory::Gaming => return NotificationCategory::GamingLauncher,
            AppProfileCategory::Browser => return NotificationCategory::BrowserWebApp,
            AppProfileCategory::Email => return NotificationCategory::ReminderCalendar,
            AppProfileCategory::WindowsSystem | AppProfileCategory::LaptopOem => {
                if contains_any(&app_l, &["clock", "windowsalarms", "alarm"]) {
                    return NotificationCategory::ReminderCalendar;
                }
                return NotificationCategory::SystemUtility;
            }
            AppProfileCategory::OfficeNotes => {
                if contains_any(&app_l, &["todoist", "notion", "calendar", "reminder"]) {
                    return NotificationCategory::ReminderCalendar;
                }
            }
            AppProfileCategory::DevIde
            | AppProfileCategory::Creative
            | AppProfileCategory::CloudUtility
            | AppProfileCategory::Generic => {}
        }
    }

    if contains_any(
        &app_l,
        &[
            "telegram",
            "discord",
            "whatsapp",
            "slack",
            "teams",
            "signal",
            "viber",
            "messenger",
        ],
    ) {
        return NotificationCategory::Messenger;
    }
    if contains_any(
        &app_l,
        &[
            "spotify",
            "apple music",
            "applemusic",
            "youtube music",
            "ytmusic",
            "yandex music",
            "yandexmusic",
            "soundcloud",
            "musicbee",
            "foobar2000",
            "aimp",
            "vlc",
            "mpv",
            "tidal",
            "deezer",
        ],
    ) {
        return NotificationCategory::MediaPlayer;
    }
    if contains_any(
        &app_l,
        &[
            "steam",
            "faceit",
            "epic games",
            "epicgames",
            "battle.net",
            "battlenet",
            "blizzard",
            "riot",
            "valorant",
            "xbox",
            "gamingapp",
            "ubisoft",
            "gog galaxy",
            "ea app",
        ],
    ) {
        return NotificationCategory::GamingLauncher;
    }
    if contains_any(
        &app_l,
        &[
            "clock",
            "windowsalarms",
            "alarm",
            "calendar",
            "outlook",
            "todoist",
            "notion",
            "reminder",
        ],
    ) || contains_any(
        &msg_l,
        &[
            "reminder",
            "meeting in ",
            "alarm",
            "calendar",
            "напоминан",
            "будильник",
        ],
    ) {
        return NotificationCategory::ReminderCalendar;
    }
    if resolve_windows_system_toast_name(&app_l).is_some()
        || contains_any(
            &app_l,
            &[
                "glassshell",
                "settings",
                "explorer",
                "windows",
                "nvidia",
                "amd",
                "intel",
                "predator",
                "armoury",
                "vantage",
                "omen",
            ],
        )
        || contains_any(
            &msg_l,
            &[
                "energy saver",
                "battery",
                "screenshot",
                "snip",
                "download complete",
                "transfer complete",
                "update available",
                "экономия заряда",
                "снимок экрана",
            ],
        )
    {
        return NotificationCategory::SystemUtility;
    }
    if contains_any(
        &app_l,
        &[
            "edge", "msedge", "chrome", "brave", "firefox", "opera", "vivaldi", "gmail", "github",
        ],
    ) {
        return NotificationCategory::BrowserWebApp;
    }
    NotificationCategory::General
}

/// Attempts to focus an already-running top-level window matching `app_name` or `aumid`.
/// Returns `true` if a matching window was found and activated.
pub fn focus_notification_app(app_name: &str, aumid: &str) -> bool {
    // Strip optional browser domain suffix (`"Microsoft Edge · github.com"` -> `"Microsoft Edge"`).
    let base_app = app_name.split(" · ").next().unwrap_or(app_name);
    let app_l = base_app.trim().to_ascii_lowercase();
    let aumid_l = aumid.trim().to_ascii_lowercase();
    if app_l.is_empty() && aumid_l.is_empty() {
        return false;
    }
    let aumid_family = aumid_l.split('!').next().unwrap_or("");
    let windows = crate::windows_tracker::find_windows_on_all_desktops();
    let matched = windows
        .iter()
        .find(|w| {
            let w_aumid = w.aumid.to_ascii_lowercase();
            !aumid_l.is_empty()
                && !w_aumid.is_empty()
                && (w_aumid == aumid_l
                    || (!aumid_family.is_empty()
                        && (w_aumid.starts_with(aumid_family)
                            || aumid_family.starts_with(&w_aumid))))
        })
        .or_else(|| {
            if app_l.is_empty() {
                return None;
            }
            let compact: String = app_l
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            windows.iter().find(|w| {
                let stem = w
                    .exe_name
                    .strip_suffix(".exe")
                    .or_else(|| w.exe_name.strip_suffix(".EXE"))
                    .unwrap_or(&w.exe_name)
                    .to_ascii_lowercase();
                let title_l = w.title.to_ascii_lowercase();
                let stem_compact: String =
                    stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                (!stem.is_empty() && (app_l.contains(&stem) || stem.contains(&app_l)))
                    || (!compact.is_empty()
                        && compact.len() >= 3
                        && !stem_compact.is_empty()
                        && (stem_compact.contains(&compact) || compact.contains(&stem_compact)))
                    || (app_l.len() >= 4 && title_l.contains(&app_l))
            })
        });
    if let Some(win) = matched {
        crate::windows_tracker::restore_and_focus_window(win.hwnd);
        true
    } else {
        false
    }
}

/// Allowlisted URI schemes permitted from untrusted Toast XML `launch` attributes.
pub const SAFE_TOAST_LAUNCH_SCHEMES: &[&str] = &[
    "ms-settings:",
    "http://",
    "https://",
    "mailto:",
    "tg://",
    "discord://",
    "steam://",
    "spotify://",
    "slack://",
    "whatsapp://",
];

const BLOCKED_LAUNCH_EXTENSIONS: &[&str] = &[
    ".exe", ".bat", ".cmd", ".ps1", ".vbs", ".js", ".jse", ".msi", ".msp", ".scr", ".com", ".pif",
    ".hta", ".wsf", ".wsh", ".lnk", ".reg", ".dll", ".cpl", ".jar",
];

const SAFE_SCREENSHOT_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
const FILE_ATTRIBUTE_REPARSE_POINT_BIT: u32 = 0x0400;
const MAX_NOTIFICATION_THUMB_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[inline]
fn is_bidi_or_invisible_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{061C}'
                | '\u{FEFF}'
        )
}

#[inline]
fn has_path_traversal_or_unc(lower: &str) -> bool {
    lower.contains("..")
        || lower.contains("%2e%2e")
        || lower.contains("%2e.")
        || lower.contains(".%2e")
        || lower.contains("\\\\")
        || lower.contains("%5c%5c")
}

#[inline]
fn path_has_blocked_extension(path_lower: &str) -> bool {
    for seg in path_lower.split(['/', '\\']) {
        let s = seg.trim_end_matches(['.', ' ']);
        if s.is_empty() {
            continue;
        }
        if BLOCKED_LAUNCH_EXTENSIONS.iter().any(|ext| s.ends_with(ext)) {
            return true;
        }
    }
    false
}

fn is_reparse_or_symlink(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            meta.file_type().is_symlink()
                || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT_BIT) != 0
        }
        Err(_) => true,
    }
}

/// Validates a Toast XML `launch` attribute against a strict allowlist of safe URI schemes.
///
/// Allows ONLY `ms-settings:`, `http://`, `https://`, `mailto:`, `tg://`, `discord://`,
/// `steam://`, `spotify://`, `slack://`, and `whatsapp://`. Strictly blocks `.exe`, `.bat`,
/// `.cmd`, `.ps1`, `.vbs`, `.js` (and related script/executable) payloads, path traversal (`..`
/// and `%2e%2e`), UNC paths (`\\...`), Unicode control/bidi characters, leading `-` flag injection,
/// quotes/whitespace, and all non-allowlisted schemes.
pub fn validate_safe_toast_launch_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.starts_with('-') {
        return None;
    }
    if trimmed.chars().any(|c| {
        is_bidi_or_invisible_control(c)
            || c.is_whitespace()
            || matches!(c, '"' | '\'' | '`' | '\0' | '<' | '>' | '|')
    }) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if has_path_traversal_or_unc(&lower) {
        return None;
    }
    let matched_scheme = SAFE_TOAST_LAUNCH_SCHEMES
        .iter()
        .copied()
        .find(|s| lower.starts_with(s))?;
    let rest = &trimmed[matched_scheme.len()..];
    if rest.is_empty() || rest.starts_with('-') {
        return None;
    }
    let rest_lower = &lower[matched_scheme.len()..];
    if matched_scheme == "ms-settings:" {
        if !rest.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'_' | b':' | b'/' | b'?' | b'&' | b'=' | b'.' | b'%'
                )
        }) {
            return None;
        }
        let target = rest_lower
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .trim_end_matches(['/', '\\']);
        if target.starts_with('-') || path_has_blocked_extension(target) {
            return None;
        }
    } else if matched_scheme == "mailto:" {
        let addr_part = rest_lower.split(['?', '#']).next().unwrap_or("");
        if addr_part.is_empty()
            || addr_part.starts_with('-')
            || !addr_part.contains('@')
            || addr_part.contains(['/', '\\'])
            || addr_part.starts_with('@')
            || addr_part.ends_with('@')
        {
            return None;
        }
    } else if matched_scheme.ends_with("://") {
        let before_qf = rest_lower.split(['?', '#']).next().unwrap_or("");
        let (authority, path_after_auth) = match before_qf.find('/') {
            Some(idx) => (&before_qf[..idx], &before_qf[idx..]),
            None => (before_qf, ""),
        };
        if authority.is_empty()
            || authority.starts_with('.')
            || authority.starts_with('-')
            || authority.contains('\\')
        {
            return None;
        }
        if path_after_auth.starts_with("//") {
            return None;
        }
        let path_clean = path_after_auth.trim_end_matches(['/', '\\']);
        if !path_clean.is_empty() && path_has_blocked_extension(path_clean) {
            return None;
        }
    }
    Some(trimmed.to_string())
}

/// Returns `true` when a notification represents a Snipping Tool / Screen Sketch screenshot alert.
pub fn is_snipping_tool_notification(app_name: &str, aumid: &str, title: &str, body: &str) -> bool {
    let app_l = format!("{app_name} {aumid}").to_ascii_lowercase();
    if contains_any(
        &app_l,
        &["screensketch", "snippingtool", "snipping tool", "ножницы"],
    ) {
        return true;
    }
    let msg_l = format!("{title} {body}").to_ascii_lowercase();
    contains_any(&app_l, &["windows", "microsoft"])
        && contains_any(
            &msg_l,
            &[
                "screenshot saved",
                "screenshot copied",
                "snip saved",
                "снимок экрана",
                "скриншот",
            ],
        )
}

/// Validates whether an `AUMID` is safe to launch via `shell:AppsFolder\<AUMID>`.
pub fn is_safe_launchable_aumid(aumid: &str) -> bool {
    let t = aumid.trim();
    if t.is_empty() || t.len() > 240 || t.starts_with('-') || t.starts_with('.') {
        return false;
    }
    // Allow strictly safe AppUserModelId characters (ASCII alphanumerics, `.`, `_`, `-`, `!`).
    if !t
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'!'))
    {
        return false;
    }
    if t.contains("..") {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    // Synthetic GlassShell / Windows system-toast pseudo-AUMIDs are not launchable AppsFolder entries.
    if lower.starts_with("windows.systemtoast.") || lower.starts_with("glassshell.") {
        return false;
    }
    if BLOCKED_LAUNCH_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return false;
    }
    true
}

fn known_folder_path(id: &windows::core::GUID) -> Option<PathBuf> {
    // SAFETY: `SHGetKnownFolderPath` allocates a CoTaskMem UTF-16 string freed via `CoTaskMemFree`.
    unsafe {
        let pw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const _));
        s.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

/// Resolves the user's Windows Screenshots folder (honoring relocated Known Folder paths).
pub fn resolve_screenshots_folder() -> Option<PathBuf> {
    if let Some(dir) = known_folder_path(&FOLDERID_Screenshots) {
        return Some(dir);
    }
    if let Some(pics) = known_folder_path(&FOLDERID_Pictures) {
        let sub = pics.join("Screenshots");
        if sub.is_dir() {
            return Some(sub);
        }
    }
    let profile = std::env::var_os("USERPROFILE")?;
    let sub = PathBuf::from(profile).join("Pictures").join("Screenshots");
    sub.is_dir().then_some(sub)
}

/// Returns the most recently modified safe image file strictly inside `dir`.
///
/// Rejects symlinks and NTFS reparse points on both `dir` and candidate files, verifies canonical
/// prefix containment inside `dir`, and allows only `.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`.
pub fn find_newest_screenshot_in_dir(dir: &Path) -> Option<PathBuf> {
    if is_reparse_or_symlink(dir) {
        return None;
    }
    let canon_dir = fs::canonicalize(dir).ok()?;
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() || ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if is_reparse_or_symlink(&path) {
            continue;
        }
        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                let low = e.to_ascii_lowercase();
                SAFE_SCREENSHOT_EXTENSIONS.contains(&low.as_str())
            })
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let Ok(canon_file) = fs::canonicalize(&path) else {
            continue;
        };
        if !canon_file.starts_with(&canon_dir) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let replace = match &best {
            None => true,
            Some((prev_t, _)) => modified > *prev_t,
        };
        if replace {
            best = Some((modified, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Result describing which safe target was activated when clicking a Glass Banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationOpenOutcome {
    OpenedScreenshot(PathBuf),
    OpenedScreenshotsFolder(PathBuf),
    OpenedSafeUri(String),
    FocusedAppWindow,
    LaunchedAppsFolder(String),
    OpenedNotificationCenter,
}

/// Safely opens or focuses the source target for a clicked notification banner:
/// 1. Snipping Tool alerts -> newest saved image in Screenshots (or the Screenshots folder).
/// 2. Allowlisted Toast XML `launch` URI -> opens safe URI scheme only.
/// 3. Running source app matching AUMID/process -> restores & focuses existing window.
/// 4. Closed source app with validated AUMID -> launches via `shell:AppsFolder\<AUMID>`.
/// 5. Safe fallback -> calls `open_panel`.
pub fn open_notification_target(
    app_name: &str,
    aumid: &str,
    title: &str,
    body: &str,
    launch_arg: Option<&str>,
    open_panel: fn(),
) -> NotificationOpenOutcome {
    if is_snipping_tool_notification(app_name, aumid, title, body) {
        if let Some(dir) = resolve_screenshots_folder() {
            if let Some(newest) = find_newest_screenshot_in_dir(&dir) {
                let s = newest.to_string_lossy().to_string();
                crate::windows_tracker::launch_app(&s, "");
                return NotificationOpenOutcome::OpenedScreenshot(newest);
            }
            crate::system_ops::open_folder_in_explorer(&dir);
            return NotificationOpenOutcome::OpenedScreenshotsFolder(dir);
        }
    }

    if let Some(safe_uri) = launch_arg.and_then(validate_safe_toast_launch_uri) {
        crate::windows_tracker::launch_app(&safe_uri, "");
        return NotificationOpenOutcome::OpenedSafeUri(safe_uri);
    }

    if focus_notification_app(app_name, aumid) {
        return NotificationOpenOutcome::FocusedAppWindow;
    }

    let trimmed_aumid = aumid.trim();
    if is_safe_launchable_aumid(trimmed_aumid) {
        let shell_target = format!("shell:AppsFolder\\{trimmed_aumid}");
        crate::windows_tracker::launch_app(&shell_target, "");
        return NotificationOpenOutcome::LaunchedAppsFolder(trimmed_aumid.to_string());
    }

    open_panel();
    NotificationOpenOutcome::OpenedNotificationCenter
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedNotification {
    pub id: u32,
    pub app_name: String,
    pub aumid: String,
    pub category: NotificationCategory,
    pub title: String,
    pub body: String,
    pub timestamp_unix_secs: i64,
    /// Optional compact RGBA thumbnail `(width, height, bytes)` capped at 96x96x4 bytes.
    pub thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    /// Optional raw Toast XML `launch` attribute (always validated against the safe URI allowlist).
    pub launch_arg: Option<String>,
    /// The toast has actions a banner cannot offer, so the native popup is left to show them.
    pub needs_native: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationBridgeStatus {
    Disabled,
    /// Zero-identity portable bridge watching `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`
    /// (+ `-wal` / `-shm`) via a blocking kernel watcher (0% idle CPU, zero registration).
    ActivePortable {
        count: usize,
        received: usize,
        last_app: Option<String>,
    },
    /// Store build only: the user has not allowed notification access in Windows.
    NeedsAccess,
    Error(String),
}

enum BridgeCmd {
    InspectToastHwnd {
        hwnd_raw: isize,
        suppress_native: bool,
    },
    InjectTest {
        title: String,
        body: String,
    },
    Dismiss(u32),
    ClearAll,
    Stop,
}

struct WakeState {
    cmds: VecDeque<BridgeCmd>,
    stopped: bool,
}

struct SharedState {
    snapshot: Mutex<VecDeque<CapturedNotification>>,
    newly_arrived: Mutex<VecDeque<CapturedNotification>>,
    status: Mutex<NotificationBridgeStatus>,
    suppress_native: AtomicBool,
    alive: AtomicBool,
    /// Optional kernel event signaled on every `push_cmd` so the portable worker wakes from
    /// `WaitForMultipleObjects` in <1 ms with 0% idle CPU.
    cmd_event_raw: AtomicIsize,
}

static GLOBAL_SNAPSHOT: OnceLock<Mutex<Vec<CapturedNotification>>> = OnceLock::new();
static GLOBAL_STATUS: OnceLock<Mutex<NotificationBridgeStatus>> = OnceLock::new();
static GLOBAL_WAKE: OnceLock<Mutex<Option<std::sync::Weak<(Mutex<WakeState>, Condvar)>>>> =
    OnceLock::new();
/// The bridge shows notifications right now. Read in the keyboard hook, which must not wait for a lock.
static BRIDGE_WORKS: AtomicBool = AtomicBool::new(false);
static GLOBAL_CMD_EVENT: AtomicIsize = AtomicIsize::new(0);
static TEST_NOTIF_SEQ: AtomicU32 = AtomicU32::new(0x7F00_0001);

fn global_wake_cell() -> &'static Mutex<Option<std::sync::Weak<(Mutex<WakeState>, Condvar)>>> {
    GLOBAL_WAKE.get_or_init(|| Mutex::new(None))
}

fn global_snapshot_cell() -> &'static Mutex<Vec<CapturedNotification>> {
    GLOBAL_SNAPSHOT.get_or_init(|| Mutex::new(Vec::new()))
}

fn global_status_cell() -> &'static Mutex<NotificationBridgeStatus> {
    GLOBAL_STATUS.get_or_init(|| Mutex::new(NotificationBridgeStatus::Disabled))
}

fn set_global_status(status: NotificationBridgeStatus) {
    BRIDGE_WORKS.store(
        matches!(status, NotificationBridgeStatus::ActivePortable { .. }),
        Ordering::Release,
    );
    if let Ok(mut g) = global_status_cell().lock() {
        *g = status;
    }
}

/// `false` while the bridge is off, starts, lacks access or has failed.
pub fn notification_bridge_works() -> bool {
    BRIDGE_WORKS.load(Ordering::Acquire)
}

fn signal_event_raw(raw: isize) {
    if raw != 0 {
        // SAFETY: `raw` is a live Win32 event handle cleared before `CloseHandle`.
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut _));
        }
    }
}

/// Optimistically removes `id` from the global snapshot and forwards `Dismiss(id)` to the
/// active Notification Bridge worker (no-op when disabled).
pub fn request_dismiss_bridged_notification(id: u32) {
    if let Ok(mut g) = global_snapshot_cell().lock() {
        g.retain(|n| n.id != id);
    }
    let wake_opt = global_wake_cell()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|w| w.upgrade()));
    if let Some(wake) = wake_opt {
        push_cmd(
            &wake,
            GLOBAL_CMD_EVENT.load(Ordering::Acquire),
            BridgeCmd::Dismiss(id),
        );
    }
}

/// Removes `aumid`'s notifications from the Windows Notification Center.
fn clear_app_history(aumid: &str) -> windows::core::Result<()> {
    ToastNotificationManager::History()?.ClearWithId(&HSTRING::from(aumid))
}

/// Empties the Windows Notification Center, app by app, on a short-lived worker.
pub fn clear_windows_notification_center() {
    let spawned = std::thread::Builder::new()
        .name("clear-notifications".into())
        .spawn(|| {
            if crate::package::is_packaged() {
                if let Err(e) = crate::notification_listener::clear_all() {
                    log_msg(LogLevel::Warn, "notifications", &format!("clear: {e}"));
                }
                return;
            }
            let rows = match resolve_windows_notifications_dir()
                .and_then(|dir| read_wpn_notifications_from_dir(&dir))
            {
                Ok(rows) => rows,
                Err(e) => {
                    log_msg(LogLevel::Warn, "notifications", &format!("clear: {e}"));
                    return;
                }
            };
            let apps: std::collections::BTreeSet<&str> = rows
                .iter()
                .map(|row| row.aumid.as_str())
                .filter(|aumid| !aumid.is_empty())
                .collect();
            let failed = apps
                .iter()
                .filter(|aumid| clear_app_history(aumid).is_err())
                .count();
            if failed > 0 {
                log_msg(
                    LogLevel::Warn,
                    "notifications",
                    &format!("clear: {failed} of {} apps refused", apps.len()),
                );
            }
        });
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "notifications", &format!("clear: {e}"));
    }
}

/// Optimistically clears the global snapshot and forwards `ClearAll` to the active
/// Notification Bridge worker (no-op when disabled).
pub fn request_clear_all_bridged_notifications() {
    clear_windows_notification_center();
    if let Ok(mut g) = global_snapshot_cell().lock() {
        g.clear();
    }
    let wake_opt = global_wake_cell()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|w| w.upgrade()));
    if let Some(wake) = wake_opt {
        push_cmd(
            &wake,
            GLOBAL_CMD_EVENT.load(Ordering::Acquire),
            BridgeCmd::ClearAll,
        );
    }
}

/// Builds and pushes a portable single-exe test notification through the Toast XML + AUMID
/// pipeline, updating the active bridge status and returning the parsed [`CapturedNotification`]
/// immediately (zero package registration, zero console flash).
pub fn trigger_portable_test_notification(title: &str, body: &str) -> CapturedNotification {
    let safe_title = xml_escape(title.trim());
    let safe_body = xml_escape(body.trim());
    let xml = format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{safe_title}</text><text>{safe_body}</text></binding></visual></toast>"#
    );
    let parsed = parse_toast_xml(&xml);
    let (app_name, _) =
        resolve_notification_app_label("GlassShell", "GlassShell.Portable", None, false);
    let final_title = parsed
        .as_ref()
        .map(|p| truncate_chars(&p.title, MAX_TITLE_CHARS))
        .unwrap_or_else(|| truncate_chars(title, MAX_TITLE_CHARS));
    let final_body = parsed
        .as_ref()
        .map(|p| truncate_chars(&p.body, MAX_BODY_CHARS))
        .unwrap_or_else(|| truncate_chars(body, MAX_BODY_CHARS));
    let id = TEST_NOTIF_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let item = CapturedNotification {
        id,
        app_name: app_name.clone(),
        aumid: "GlassShell.Portable".to_string(),
        category: NotificationCategory::SystemUtility,
        title: final_title.clone(),
        body: final_body.clone(),
        timestamp_unix_secs: ts,
        thumbnail_rgba: None,
        launch_arg: None,
        needs_native: false,
    };

    // Update global snapshot & status immediately so Settings UI reflects the increment synchronously.
    let mut updated_len = 0usize;
    if let Ok(mut g) = global_snapshot_cell().lock() {
        g.retain(|n| n.id != item.id);
        g.insert(0, item.clone());
        if g.len() > MAX_CAPTURED_NOTIFICATIONS {
            g.truncate(MAX_CAPTURED_NOTIFICATIONS);
        }
        updated_len = g.len();
    }
    if let Ok(mut st) = global_status_cell().lock() {
        if let NotificationBridgeStatus::ActivePortable {
            count,
            received,
            last_app,
        } = &mut *st
        {
            *count = updated_len;
            *received = received.saturating_add(1);
            *last_app = Some(app_name.clone());
        }
    }

    // Also notify the running worker thread so its internal state stays in sync.
    let wake_opt = global_wake_cell()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|w| w.upgrade()));
    if let Some(wake) = wake_opt {
        push_cmd(
            &wake,
            GLOBAL_CMD_EVENT.load(Ordering::Acquire),
            BridgeCmd::InjectTest {
                title: final_title,
                body: final_body,
            },
        );
    }

    item
}

/// Returns a bounded snapshot of currently captured Windows notifications (empty when bridge is off).
pub fn latest_notifications_snapshot() -> Vec<CapturedNotification> {
    global_snapshot_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Reads the same snapshot in place, for views that draw it without keeping a copy. `f` must not
/// call back into this module's snapshot functions: the lock is held while it runs.
pub fn with_notifications_snapshot<R>(f: impl FnOnce(&[CapturedNotification]) -> R) -> R {
    let guard = global_snapshot_cell().lock().ok();
    f(guard.as_deref().map_or(&[], Vec::as_slice))
}

/// Returns the current bridge status for Settings UI diagnostics.
pub fn current_notification_bridge_status() -> NotificationBridgeStatus {
    global_status_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or(NotificationBridgeStatus::Disabled)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn winrt_datetime_to_unix_secs(universal_time_100ns: i64) -> i64 {
    // Windows FILETIME epoch (1601-01-01) -> Unix epoch (1970-01-01) in 100ns ticks
    const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;
    if universal_time_100ns > EPOCH_DIFF_100NS {
        (universal_time_100ns - EPOCH_DIFF_100NS) / 10_000_000
    } else {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

fn current_windows_filetime_100ns() -> i64 {
    const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| EPOCH_DIFF_100NS.saturating_add((d.as_secs() as i64).saturating_mul(10_000_000)))
        .unwrap_or(EPOCH_DIFF_100NS)
}

/// Converts premultiplied BGRA8 pixels to straight RGBA8 for `CapturedNotification::thumbnail_rgba`.
fn premul_bgra_to_rgba(w: u32, h: u32, bgra: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if w == 0 || h == 0 || w > 96 || h > 96 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }
    let mut rgba = Vec::with_capacity(expected);
    for px in bgra[..expected].as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        } else {
            let af = a as f32 / 255.0;
            let r = ((px[2] as f32 / af).round()).clamp(0.0, 255.0) as u8;
            let g = ((px[1] as f32 / af).round()).clamp(0.0, 255.0) as u8;
            let b = ((px[0] as f32 / af).round()).clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    Some((w, h, rgba))
}

fn file_uri_to_local_path(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path_str = if let Some(rest) = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("FILE:///"))
    {
        rest.replace('/', "\\").replace("%20", " ")
    } else if !trimmed.contains("://") {
        trimmed.to_string()
    } else {
        return None;
    };
    let p = Path::new(&path_str);
    if !crate::ocr::is_safe_local_preview_path(p) || is_reparse_or_symlink(p) {
        return None;
    }
    let meta = fs::metadata(p).ok()?;
    if meta.is_file() && meta.len() > 0 && meta.len() <= MAX_NOTIFICATION_THUMB_FILE_BYTES {
        Some(path_str)
    } else {
        None
    }
}

/// Best-effort compact 48x48 RGBA icon/thumbnail resolver for newly arrived notifications.
/// Allocates no persistent bitmap cache; returns None cleanly if unavailable.
fn resolve_compact_notification_icon(
    aumid: &str,
    icon_uri: Option<&str>,
    toast_img_src: Option<&str>,
) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(local) = toast_img_src.and_then(file_uri_to_local_path) {
        if let Some((w, h, bgra)) =
            crate::ocr::decode_image_file_bgra_bounded(Path::new(&local), 48)
        {
            if let Some(rgba) = premul_bgra_to_rgba(w, h, &bgra) {
                return Some(rgba);
            }
        }
    }
    if let Some(local) = icon_uri.and_then(file_uri_to_local_path) {
        if let Some((w, h, bgra)) =
            crate::ocr::decode_image_file_bgra_bounded(Path::new(&local), 48)
        {
            if let Some(rgba) = premul_bgra_to_rgba(w, h, &bgra) {
                return Some(rgba);
            }
        }
    }
    let aumid_trim = aumid.trim();
    if !aumid_trim.is_empty() && !aumid_trim.contains('\0') {
        let shell_path = format!("shell:AppsFolder\\{aumid_trim}");
        if let Some((w, h, bgra)) = crate::icons::extract_icon_from_path(&shell_path, 48) {
            return premul_bgra_to_rgba(w, h, &bgra);
        }
    }
    None
}

/// Pure stateful tracker handling startup watermark, deduplication, expiry filtering,
/// local dismiss persistence, and live diagnostics for `wpndatabase.db` updates.
#[derive(Debug, Default)]
pub struct WpnNotificationTracker {
    initialized: bool,
    seen_keys: HashSet<(u32, i64)>,
    dismissed_keys: HashSet<(u32, i64)>,
    recent_fingerprints: VecDeque<(String, String, String, i64)>,
    pub received_total: usize,
    pub last_app: Option<String>,
}

impl WpnNotificationTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn dismiss(&mut self, id: u32) {
        for &(seen_id, arr) in &self.seen_keys {
            if seen_id == id {
                self.dismissed_keys.insert((seen_id, arr));
            }
        }
    }

    pub fn clear_all(&mut self) {
        for &key in &self.seen_keys {
            self.dismissed_keys.insert(key);
        }
    }

    pub fn note_manual_test(&mut self, app_name: &str) {
        self.received_total = self.received_total.saturating_add(1);
        self.last_app = Some(app_name.to_string());
    }

    /// Processes a fresh batch of raw `wpndatabase.db` toast rows and returns
    /// `(snapshot_top_32, newly_arrived_for_banners)`.
    ///
    /// On the first call (`!initialized`), populates `snapshot_top_32` and `received_total` /
    /// `last_app` without emitting historical banners. On subsequent calls, emits only truly
    /// new or updated `(id, arrival_filetime)` notifications.
    pub fn ingest_raw_rows(
        &mut self,
        rows: &[WpnRawNotification],
        now_filetime: i64,
        allow_os_lookup: bool,
        load_icons_for_new: bool,
    ) -> (Vec<CapturedNotification>, Vec<CapturedNotification>) {
        let mut parsed_entries: Vec<(
            i64,
            u32,
            CapturedNotification,
            Option<String>,
            Option<String>,
        )> = Vec::with_capacity(rows.len().min(64));

        // 10-second grace window so a brand-new short-lived toast is never dropped during live capture.
        let expiry_cutoff = now_filetime.saturating_sub(100_000_000);

        for row in rows {
            let key = (row.id, row.arrival_filetime);
            if self.dismissed_keys.contains(&key) {
                continue;
            }
            let is_recent_live = self.initialized
                && !self.seen_keys.contains(&key)
                && row.arrival_filetime >= expiry_cutoff;
            if row.expiry_filetime > 0 && row.expiry_filetime < now_filetime && !is_recent_live {
                continue;
            }

            let Some(xml) = parse_toast_xml(&row.payload_xml) else {
                continue;
            };
            let raw_hint = xml.header_title.as_deref().unwrap_or("");
            let (app_name, icon_uri) = resolve_notification_app_label(
                raw_hint,
                &row.aumid,
                xml.attribution.as_deref(),
                allow_os_lookup,
            );
            let title = truncate_chars(&xml.title, MAX_TITLE_CHARS);
            let body = truncate_chars(&xml.body, MAX_BODY_CHARS);
            if title.is_empty() && body.is_empty() {
                continue;
            }
            let category = classify_notification_category(&app_name, &row.aumid, &title, &body);
            let ts_unix = winrt_datetime_to_unix_secs(row.arrival_filetime);
            let item = CapturedNotification {
                id: row.id,
                app_name,
                aumid: truncate_chars(&row.aumid, 160),
                category,
                title,
                body,
                timestamp_unix_secs: ts_unix,
                thumbnail_rgba: None,
                needs_native: xml.interactive,
                launch_arg: xml
                    .launch
                    .and_then(|raw| validate_safe_toast_launch_uri(&raw)),
            };
            parsed_entries.push((row.arrival_filetime, row.id, item, icon_uri, xml.image_src));
        }

        // Newest first by arrival timestamp, then by notification ID.
        parsed_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

        let mut newly_arrived = Vec::new();
        let mut next_seen: HashSet<(u32, i64)> =
            HashSet::with_capacity(parsed_entries.len().max(16));

        if !self.initialized {
            self.initialized = true;
            for (arr, id, _, _, _) in &parsed_entries {
                next_seen.insert((*id, *arr));
            }
            self.seen_keys = next_seen;
            let mut snap: Vec<CapturedNotification> = parsed_entries
                .into_iter()
                .take(MAX_CAPTURED_NOTIFICATIONS)
                .map(|(_, _, item, _, _)| item)
                .collect();
            self.received_total = snap.len();
            self.last_app = snap.first().map(|n| n.app_name.clone());
            // Keep snapshot bounded and deterministic.
            snap.truncate(MAX_CAPTURED_NOTIFICATIONS);
            return (snap, newly_arrived);
        }

        for (arr, id, item, icon_uri, img_src) in &mut parsed_entries {
            let key = (*id, *arr);
            next_seen.insert(key);
            if !self.seen_keys.contains(&key) {
                let ts = item.timestamp_unix_secs;
                while self
                    .recent_fingerprints
                    .front()
                    .map(|(_, _, _, t)| ts.saturating_sub(*t) > 6)
                    .unwrap_or(false)
                {
                    self.recent_fingerprints.pop_front();
                }
                let is_dup = self.recent_fingerprints.iter().any(|(a, ti, b, _)| {
                    a == &item.app_name && ti == &item.title && b == &item.body
                });
                if !is_dup {
                    if self.recent_fingerprints.len() >= MAX_CAPTURED_NOTIFICATIONS {
                        self.recent_fingerprints.pop_front();
                    }
                    self.recent_fingerprints.push_back((
                        item.app_name.clone(),
                        item.title.clone(),
                        item.body.clone(),
                        ts,
                    ));
                    if load_icons_for_new {
                        item.thumbnail_rgba = resolve_compact_notification_icon(
                            &item.aumid,
                            icon_uri.as_deref(),
                            img_src.as_deref(),
                        );
                    }
                    self.received_total = self.received_total.saturating_add(1);
                    self.last_app = Some(item.app_name.clone());
                    newly_arrived.push(item.clone());
                }
            }
        }

        // Preserve seen keys for rows still present + keep dismissed keys bounded.
        self.seen_keys.extend(next_seen);
        if self.seen_keys.len() > 2048 {
            self.seen_keys.clear();
            for (arr, id, _, _, _) in &parsed_entries {
                self.seen_keys.insert((*id, *arr));
            }
        }
        if self.dismissed_keys.len() > 512 {
            self.dismissed_keys.clear();
        }

        let snap: Vec<CapturedNotification> = parsed_entries
            .into_iter()
            .take(MAX_CAPTURED_NOTIFICATIONS)
            .map(|(_, _, item, _, _)| item)
            .collect();

        (snap, newly_arrived)
    }
}

fn update_global_state(list: &[CapturedNotification], status: NotificationBridgeStatus) {
    if let Ok(mut g) = global_snapshot_cell().lock() {
        *g = list.to_vec();
    }
    set_global_status(status);
}

fn clear_global_state(status: NotificationBridgeStatus) {
    if let Ok(mut g) = global_snapshot_cell().lock() {
        g.clear();
        g.shrink_to_fit();
    }
    set_global_status(status);
}

fn post_notify(alive: &AtomicBool, hwnd_raw: isize, msg: u32) {
    if hwnd_raw == 0 || !alive.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: `IsWindow` verifies target HWND validity before posting asynchronously.
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn push_cmd(wake: &(Mutex<WakeState>, Condvar), cmd_event_raw: isize, cmd: BridgeCmd) {
    if let Ok(mut g) = wake.0.lock() {
        if matches!(cmd, BridgeCmd::Stop) {
            g.stopped = true;
            g.cmds.clear();
        }
        g.cmds.push_back(cmd);
        wake.1.notify_one();
    }
    signal_event_raw(cmd_event_raw);
}

/// Manages the background Windows Notification Bridge worker (0% idle CPU).
/// When not started, holds zero threads and zero buffers.
pub struct NotificationBridgeService {
    shared: Arc<SharedState>,
    wake: Arc<(Mutex<WakeState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl NotificationBridgeService {
    /// Starts the notification bridge: the `wpndatabase.db` watcher, or the Windows listener in
    /// the Store build. Call it on the UI thread: Windows may ask the user for access.
    pub fn start_if_available(notify_hwnd: isize, notify_msg: u32) -> Option<Self> {
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(VecDeque::new()),
            newly_arrived: Mutex::new(VecDeque::new()),
            status: Mutex::new(NotificationBridgeStatus::Disabled),
            suppress_native: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            cmd_event_raw: AtomicIsize::new(0),
        });
        let wake = Arc::new((
            Mutex::new(WakeState {
                cmds: VecDeque::new(),
                stopped: false,
            }),
            Condvar::new(),
        ));
        let shared_w = Arc::clone(&shared);
        let wake_w = Arc::clone(&wake);
        if let Ok(mut gw) = global_wake_cell().lock() {
            *gw = Some(Arc::downgrade(&wake));
        }
        let listener = if crate::package::is_packaged() {
            Some(ListenerSource::request()?)
        } else {
            None
        };
        let worker = thread::Builder::new()
            .name("glass-notif-bridge".to_string())
            .spawn(move || run_bridge_worker(listener, shared_w, wake_w, notify_hwnd, notify_msg))
            .ok()?;

        Some(Self {
            shared,
            wake,
            worker: Some(worker),
        })
    }

    /// Queues a candidate `Windows.UI.Core.CoreWindow` HWND for asynchronous inspection
    /// and immediate DB sync on the bridge worker (non-blocking).
    pub fn inspect_candidate_toast_hwnd(&self, hwnd_raw: isize, suppress_native: bool) {
        if hwnd_raw == 0 || !self.shared.alive.load(Ordering::Acquire) {
            return;
        }
        self.shared
            .suppress_native
            .store(suppress_native, Ordering::Release);
        if let Ok(mut g) = self.wake.0.lock() {
            if g.stopped || g.cmds.len() >= 16 {
                return;
            }
            g.cmds.push_back(BridgeCmd::InspectToastHwnd {
                hwnd_raw,
                suppress_native,
            });
            self.wake.1.notify_one();
        }
        signal_event_raw(self.shared.cmd_event_raw.load(Ordering::Acquire));
    }

    pub fn drain_new_notifications(&self) -> Vec<CapturedNotification> {
        self.shared
            .newly_arrived
            .lock()
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default()
    }

    /// Updates whether the bridge suppresses native Windows toast popups promptly upon capture.
    pub fn set_suppress_native(&self, suppress: bool) {
        self.shared
            .suppress_native
            .store(suppress, Ordering::Release);
    }

    pub fn dismiss(&self, id: u32) {
        push_cmd(
            &self.wake,
            self.shared.cmd_event_raw.load(Ordering::Acquire),
            BridgeCmd::Dismiss(id),
        );
    }

    pub fn clear_all(&self) {
        push_cmd(
            &self.wake,
            self.shared.cmd_event_raw.load(Ordering::Acquire),
            BridgeCmd::ClearAll,
        );
    }

    pub fn status(&self) -> NotificationBridgeStatus {
        self.shared
            .status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(NotificationBridgeStatus::Disabled)
    }

    pub fn stop(&mut self) {
        self.shared.alive.store(false, Ordering::SeqCst);
        if let Ok(mut gw) = global_wake_cell().lock() {
            *gw = None;
        }
        push_cmd(
            &self.wake,
            self.shared.cmd_event_raw.load(Ordering::Acquire),
            BridgeCmd::Stop,
        );
        clear_global_state(NotificationBridgeStatus::Disabled);
        if let Some(handle) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_millis(180);
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for NotificationBridgeService {
    fn drop(&mut self) {
        self.stop();
    }
}

fn set_status(shared: &SharedState, status: NotificationBridgeStatus) {
    if let Ok(mut g) = shared.status.lock() {
        *g = status.clone();
    }
    set_global_status(status);
}

/// Decision trace for "why was this toast (not) replaced". Never logs titles or bodies.
fn log_toast(message: &str) {
    glass_core::logging::log_msg(glass_core::LogLevel::Info, "toast", message);
}

/// A popup waiting to be verified against its window content and the database.
struct PendingPopup {
    hwnd_raw: isize,
    suppress_native: bool,
    until: Instant,
}

const MAX_PENDING_POPUPS: usize = 4;
/// How old a database row may be and still belong to the popup on screen.
const REPLACEMENT_MAX_AGE_SECS: i64 = 30;

/// Whether our own banner carries what this popup shows: a fresh row without controls whose
/// title or body is among the popup's texts. Which element holds which differs between builds.
fn has_replacement(rows: &[CapturedNotification], texts: &[String], now: i64) -> bool {
    fn same(a: &str, b: &str) -> bool {
        !a.trim().is_empty() && a.split_whitespace().eq(b.split_whitespace())
    }
    rows.iter().any(|r| {
        !r.needs_native
            && now.saturating_sub(r.timestamp_unix_secs) <= REPLACEMENT_MAX_AGE_SECS
            && texts.iter().any(|t| same(&r.title, t) || same(&r.body, t))
    })
}

const FOLLOW_UP_WINDOW: Duration = Duration::from_secs(12);
const FOLLOW_UP_TICK_MS: u32 = 400;
const POPUP_RETRY_WINDOW: Duration = Duration::from_secs(3);
const POPUP_RETRY_TICK_MS: u32 = 150;

/// The SQLite WAL index header: it changes with every commit.
fn read_shm_header(path: &std::path::Path) -> Option<[u8; 48]> {
    let mut header = [0u8; 48];
    std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut header).ok()?;
    Some(header)
}

/// Verifies a shell-host popup as a native toast and, if asked to, hides it. `Err` says why it
/// could not be verified (yet).
/// Whether the database may hold something new. An unreadable header cannot prove otherwise.
fn wal_moved(seen: Option<[u8; 48]>, now: Option<[u8; 48]>) -> bool {
    now.is_none() || now != seen
}

fn check_toast_popup(
    hwnd_raw: isize,
    suppress_native: bool,
    rows: &[CapturedNotification],
    uia: &Option<IUIAutomation>,
    true_cond: &Option<IUIAutomationCondition>,
) -> Result<(), String> {
    let hwnd = HWND(hwnd_raw as *mut _);
    // SAFETY: Read-only verification on a ShellExperienceHost popup HWND.
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return Err("window not visible".into());
        }
        if !is_shell_experience_host_hwnd(hwnd) {
            return Err("not the shell experience host".into());
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return Err("no window rect".into());
        }
        let (w, h, dpi) = (
            rc.right - rc.left,
            rc.bottom - rc.top,
            GetDpiForWindow(hwnd),
        );
        if !is_toast_sized(w, h, dpi) {
            return Err(format!("size {w}x{h} at {dpi} dpi"));
        }
    }
    // Only the value decided for this popup: the stored preference does not know about
    // fullscreen or Focus.
    if !suppress_native {
        return Ok(());
    }
    let (Some(uia_ref), Some(cond)) = (uia, true_cond) else {
        return Ok(());
    };
    // Only hide if confirmed NOT Control Center / Action Center.
    let mut interactive = false;
    let mut texts = Vec::new();
    // SAFETY: Bounded read-only UIA check before hiding the popup.
    let confirmed = unsafe {
        uia_ref.ElementFromHandle(hwnd).ok().and_then(|root| {
            let r_name = root
                .CurrentName()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let r_id = root
                .CurrentAutomationId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let r_cls = root
                .CurrentClassName()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut pairs = Vec::new();
            if let Ok(arr) = root.FindAll(TreeScope_Descendants, cond) {
                let n = arr.Length().unwrap_or(0).clamp(0, 64);
                for i in 0..n {
                    if let Ok(el) = arr.GetElement(i) {
                        let aid = el
                            .CurrentAutomationId()
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let ct = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                        let txt = if ct == UIA_TextControlTypeId.0 {
                            el.CurrentName().map(|s| s.to_string()).unwrap_or_default()
                        } else {
                            String::new()
                        };
                        interactive |= is_toast_action_element(&aid, ct);
                        if !aid.is_empty() || !txt.is_empty() {
                            pairs.push((aid, txt));
                        }
                    }
                }
            }
            texts.extend(
                pairs
                    .iter()
                    .filter(|(_, t)| !t.is_empty())
                    .map(|(_, t)| t.clone()),
            );
            parse_uia_toast_texts(&pairs, &r_name, &r_id, &r_cls)
        })
    };
    if confirmed.is_none() {
        return Err("content not recognised as a toast".into());
    };
    // Never take a notification away without a replacement: an unreadable or changed database
    // leaves the Windows popup on screen.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if !interactive && !has_replacement(rows, &texts, now) {
        return Err("no matching database row".into());
    }
    log_toast(&format!(
        "popup 0x{hwnd_raw:x}: confirmed, interactive={interactive}"
    ));
    if !interactive {
        // SAFETY: Confirmed transient toast window; hidden asynchronously.
        unsafe {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        }
    }
    Ok(())
}

/// Size check for a native toast popup, in DIP so that it holds at any scale.
fn is_toast_sized(width_px: i32, height_px: i32, dpi: u32) -> bool {
    let dpi = if dpi == 0 { 96 } else { dpi };
    let dip = |px: i32| px as f32 * 96.0 / dpi as f32;
    (180.0..=800.0).contains(&dip(width_px)) && (36.0..=700.0).contains(&dip(height_px))
}

/// A UIA element of a toast that the user can act on beyond dismissing it.
fn is_toast_action_element(automation_id: &str, control_type: i32) -> bool {
    automation_id.to_ascii_lowercase().starts_with("verbbutton")
        || control_type == UIA_EditControlTypeId.0
        || control_type == UIA_ComboBoxControlTypeId.0
}

/// Pure parser turning `(automation_id, text)` UIA pairs from a candidate `ShellExperienceHost`
/// popup window into `(app_name, title, body)`. Strictly rejects Action Center / Control Center
/// panes and empty windows.
pub fn parse_uia_toast_texts(
    entries: &[(String, String)],
    root_name: &str,
    root_id: &str,
    root_class: &str,
) -> Option<(String, String, String)> {
    let is_excluded_shell_pane = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.contains("controlcenter")
            || l.contains("quickactions")
            || l.contains("notificationcenter")
            || l.contains("actioncenter")
            || l.contains("control center")
            || l.contains("notification center")
            || l.contains("action center")
            || l.contains("центр управления")
            || l.contains("центр уведомлений")
    };
    if is_excluded_shell_pane(root_name)
        || is_excluded_shell_pane(root_id)
        || is_excluded_shell_pane(root_class)
    {
        return None;
    }

    let mut has_toast_marker = {
        let r = format!("{root_name} {root_id} {root_class}").to_ascii_lowercase();
        r.contains("toast") || r.contains("notification")
    };
    let mut app_name = String::new();
    let mut title = String::new();
    let mut body_parts: Vec<String> = Vec::new();
    let mut fallback_texts: Vec<String> = Vec::new();

    for (aid, raw_txt) in entries {
        if is_excluded_shell_pane(aid) {
            return None;
        }
        let aid_l = aid.to_ascii_lowercase();
        let txt = raw_txt.trim();
        if matches!(
            aid_l.as_str(),
            "appnametext"
                | "headertitletext"
                | "titletext"
                | "messagetext"
                | "verbbutton"
                | "dismissbutton"
        ) || aid_l.contains("toast")
        {
            has_toast_marker = true;
        }
        if txt.is_empty() {
            continue;
        }
        let low = txt.to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "dismiss" | "settings" | "close" | "закрыть" | "настройки" | "отклонить"
        ) {
            continue;
        }
        match aid_l.as_str() {
            "appnametext" | "headertitletext" if app_name.is_empty() => {
                app_name = truncate_chars(txt, MAX_APP_NAME_CHARS);
            }
            "titletext" if title.is_empty() => {
                title = truncate_chars(txt, MAX_TITLE_CHARS);
            }
            "messagetext" | "attributiontext" => {
                body_parts.push(txt.to_string());
            }
            _ => fallback_texts.push(txt.to_string()),
        }
    }

    if !has_toast_marker {
        return None;
    }
    if title.is_empty() && !fallback_texts.is_empty() {
        if app_name.is_empty() && fallback_texts.len() >= 3 {
            app_name = truncate_chars(&fallback_texts[0], MAX_APP_NAME_CHARS);
            title = truncate_chars(&fallback_texts[1], MAX_TITLE_CHARS);
            body_parts.extend(fallback_texts.into_iter().skip(2));
        } else {
            title = truncate_chars(&fallback_texts[0], MAX_TITLE_CHARS);
            body_parts.extend(fallback_texts.into_iter().skip(1));
        }
    }
    let body = truncate_chars(&body_parts.join(" · "), MAX_BODY_CHARS);
    if title.is_empty() && body.is_empty() {
        return None;
    }
    if app_name.is_empty() {
        app_name = "Windows".to_string();
    }
    Some((app_name, title, body))
}

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Closes owned kernel handle once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct ChangeNotifyGuard(HANDLE);
impl Drop for ChangeNotifyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Closes owned handle returned by `FindFirstChangeNotificationW`.
            unsafe {
                let _ = FindCloseChangeNotification(self.0);
            }
        }
    }
}

fn is_shell_experience_host_hwnd(hwnd: HWND) -> bool {
    // SAFETY: Queries owning process executable name via limited-info handle closed via RAII.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(hproc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let _guard = OwnedHandle(hproc);
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(hproc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_err()
        {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/'])
            .next()
            .map(|n| {
                n.eq_ignore_ascii_case("shellexperiencehost.exe")
                    || n.eq_ignore_ascii_case("shellhost.exe")
            })
            .unwrap_or(false)
    }
}

fn resolve_windows_notifications_dir() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "LOCALAPPDATA environment variable is unavailable".to_string())?;
    let dir = PathBuf::from(local)
        .join("Microsoft")
        .join("Windows")
        .join("Notifications");
    if !dir.is_dir() {
        return Err("Windows Notifications directory not found".to_string());
    }
    Ok(dir)
}

/// Where the worker gets its rows from. Both kinds wake it through one kernel handle.
enum ToastSource {
    /// `wpndatabase.db` + WAL behind a directory watcher (portable build).
    Database {
        dir: PathBuf,
        change: ChangeNotifyGuard,
        shm_path: PathBuf,
        seen_shm: Option<[u8; 48]>,
    },
    /// The supported Windows API (Store build).
    Listener(ListenerSource),
}

impl ToastSource {
    fn open_database() -> Result<Self, String> {
        let dir = resolve_windows_notifications_dir()?;
        let dir_wide: Vec<u16> = dir
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        // SAFETY: Valid NUL-terminated directory path; handle is closed via `ChangeNotifyGuard`.
        let change = unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(dir_wide.as_ptr()),
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_FILE_NAME,
            )
        }
        .map_err(|e| format!("Notifications directory watch failed: {e}"))?;
        if change.is_invalid() {
            return Err("FindFirstChangeNotificationW returned invalid handle".to_string());
        }
        Ok(Self::Database {
            shm_path: dir.join("wpndatabase.db-shm"),
            dir,
            change: ChangeNotifyGuard(change),
            seen_shm: None,
        })
    }

    fn wait_handle(&self) -> HANDLE {
        match self {
            Self::Database { change, .. } => change.0,
            Self::Listener(listener) => listener.event().handle(),
        }
    }

    /// Watches again after a wake-up. The event of the listener resets by itself.
    fn rearm(&self) {
        if let Self::Database { change, .. } = self {
            // SAFETY: Valid change-notification handle.
            let _ = unsafe { FindNextChangeNotification(change.0) };
        }
    }

    /// Whether a timed check finds something the wake-up handle did not announce.
    fn moved(&self) -> bool {
        match self {
            Self::Database {
                shm_path, seen_shm, ..
            } => wal_moved(*seen_shm, read_shm_header(shm_path)),
            Self::Listener(listener) => listener.needs_follow_up(),
        }
    }

    /// Remembers the state before a read, so a write that races it is picked up later.
    fn mark(&mut self) {
        if let Self::Database {
            shm_path, seen_shm, ..
        } = self
        {
            *seen_shm = read_shm_header(shm_path);
        }
    }

    fn read(&mut self) -> Result<Vec<WpnRawNotification>, NotificationBridgeStatus> {
        match self {
            Self::Database { dir, .. } => {
                read_wpn_notifications_from_dir(dir).map_err(NotificationBridgeStatus::Error)
            }
            Self::Listener(listener) => listener.read(),
        }
    }
}

/// Windows Notification Bridge worker.
///
/// Sleeps in `WaitForMultipleObjects` (strictly 0% idle CPU) until its `ToastSource` or a command
/// wakes it.
fn run_bridge_worker(
    listener: Option<ListenerSource>,
    shared: Arc<SharedState>,
    wake: Arc<(Mutex<WakeState>, Condvar)>,
    notify_hwnd: isize,
    notify_msg: u32,
) {
    // STA COM enables `IShellItem` (`FOLDERID_AppsFolder`) and `IShellItemImageFactory` icons.
    let _com = ComApartmentGuard::ensure_sta();

    let mut source = match listener
        .map(|l| Ok(ToastSource::Listener(l)))
        .unwrap_or_else(ToastSource::open_database)
    {
        Ok(source) => source,
        Err(e) => {
            set_status(&shared, NotificationBridgeStatus::Error(e));
            post_notify(&shared.alive, notify_hwnd, notify_msg);
            return;
        }
    };

    // SAFETY: Creates an auto-reset event for waking the kernel wait loop on commands/shutdown.
    let Ok(cmd_event) = (unsafe { CreateEventW(None, false, false, None) }) else {
        set_status(
            &shared,
            NotificationBridgeStatus::Error("CreateEventW failed".to_string()),
        );
        post_notify(&shared.alive, notify_hwnd, notify_msg);
        return;
    };
    let _cmd_event_guard = OwnedHandle(cmd_event);

    struct ClearEventRaw<'a>(&'a SharedState);
    impl Drop for ClearEventRaw<'_> {
        fn drop(&mut self) {
            self.0.cmd_event_raw.store(0, Ordering::Release);
            GLOBAL_CMD_EVENT.store(0, Ordering::Release);
        }
    }
    let raw_ev = cmd_event.0 as isize;
    shared.cmd_event_raw.store(raw_ev, Ordering::Release);
    GLOBAL_CMD_EVENT.store(raw_ev, Ordering::Release);
    let _clear_ev = ClearEventRaw(&shared);

    // Optional UIA handle kept only to verify/hide native toast popups if `suppress_native` is on.
    // SAFETY: Standard in-proc UIA client created on this dedicated worker thread.
    let uia: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
    let true_cond = uia
        .as_ref()
        .and_then(|u| unsafe { u.CreateTrueCondition().ok() });

    let mut tracker = WpnNotificationTracker::new();
    let mut manual_tests: VecDeque<CapturedNotification> = VecDeque::new();

    let sync = |source: &mut ToastSource,
                tracker: &mut WpnNotificationTracker,
                manual: &VecDeque<CapturedNotification>| {
        if !shared.alive.load(Ordering::Acquire) {
            return;
        }
        match source.read() {
            Ok(raw_rows) => {
                let now_ft = current_windows_filetime_100ns();
                let (mut snap, newly) = tracker.ingest_raw_rows(&raw_rows, now_ft, true, true);

                let power_sup = crate::system_ops::is_self_triggered_power_toast_active();
                let mut forward = Vec::with_capacity(newly.len());
                for n in newly {
                    let drop_power = power_sup
                        && crate::system_ops::is_self_triggered_power_toast(
                            &n.app_name,
                            &n.title,
                            &n.body,
                        );
                    if !drop_power {
                        forward.push(n);
                    }
                }
                for n in &forward {
                    log_toast(&format!(
                        "new: id={} app={} needs_native={}",
                        n.id, n.app_name, n.needs_native
                    ));
                }
                if !forward.is_empty() {
                    if let Ok(mut q) = shared.newly_arrived.lock() {
                        for n in forward.into_iter().rev() {
                            if q.len() >= MAX_CAPTURED_NOTIFICATIONS {
                                q.pop_front();
                            }
                            q.push_back(n);
                        }
                    }
                }

                // Merge any manual test notifications into the visible snapshot (newest first).
                for mt in manual.iter() {
                    if !snap.iter().any(|s| s.id == mt.id) {
                        snap.push(mt.clone());
                    }
                }
                snap.sort_by(|a, b| {
                    b.timestamp_unix_secs
                        .cmp(&a.timestamp_unix_secs)
                        .then_with(|| b.id.cmp(&a.id))
                });
                snap.truncate(MAX_CAPTURED_NOTIFICATIONS);

                if !shared.alive.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(mut sg) = shared.snapshot.lock() {
                    sg.clear();
                    sg.extend(snap.iter().cloned());
                }
                let st = NotificationBridgeStatus::ActivePortable {
                    count: snap.len(),
                    received: tracker.received_total,
                    last_app: tracker.last_app.clone(),
                };
                if let Ok(mut status_g) = shared.status.lock() {
                    *status_g = st.clone();
                }
                update_global_state(&snap, st);
                post_notify(&shared.alive, notify_hwnd, notify_msg);
            }
            Err(status) => {
                log_toast(&format!("notifications not read: {status:?}"));
                if shared.alive.load(Ordering::Acquire) {
                    set_status(&shared, status);
                    post_notify(&shared.alive, notify_hwnd, notify_msg);
                }
            }
        }
    };

    // Initial startup sync (populates existing notifications and sets startup watermark).
    source.mark();
    sync(&mut source, &mut tracker, &manual_tests);

    // Windows stamps `LastNotificationAddedTime` under this key for every notification, popup or
    // not, while a write into an already open WAL raises no directory notification. The listener
    // has an event of its own.
    let is_database = matches!(source, ToastSource::Database { .. });
    let added = Event::new().filter(|_| is_database).zip(Key::open(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings"),
    ));
    let mut wait_handles = vec![cmd_event, source.wait_handle()];
    match &added {
        Some((event, key)) => {
            key.arm(event);
            wait_handles.push(event.handle());
        }
        None if !is_database => {}
        None => log_toast("no registry signal: a toast without a popup waits for the database"),
    }
    // Windows queues popups behind one another and may commit after it announced a toast, so for
    // a while after either hint the WAL header is checked on a timer.
    let mut follow_up_until: Option<Instant> = None;
    let mut pending_popups: Vec<PendingPopup> = Vec::new();

    'outer: loop {
        if !shared.alive.load(Ordering::Acquire) {
            break;
        }
        // Check if any command arrived before blocking in kernel sleep.
        let mut cmds: Vec<BridgeCmd> = {
            let Ok(mut guard) = wake.0.lock() else {
                break;
            };
            if guard.stopped {
                break;
            }
            guard.cmds.drain(..).collect()
        };

        let mut dir_changed = false;
        if cmds.is_empty() {
            // Pure kernel sleep (strictly 0% idle CPU) until a command or DB file write arrives.
            // SAFETY: Both handles are valid and owned by this stack frame.
            let timeout_ms = if !pending_popups.is_empty() {
                POPUP_RETRY_TICK_MS
            } else if follow_up_until.is_some() {
                FOLLOW_UP_TICK_MS
            } else {
                INFINITE
            };
            let res = unsafe { WaitForMultipleObjects(&wait_handles, false, timeout_ms) };
            if !shared.alive.load(Ordering::Acquire) {
                break;
            }
            if res.0 == WAIT_OBJECT_0.0 + 1 {
                dir_changed = true;
                // Re-arm directory watcher immediately BEFORE reading so zero writes are missed.
                source.rearm();
                // Brief 80 ms one-shot coalesce so multi-write WAL commits parse once.
                // Wakes instantly if a Stop/Dismiss command arrives.
                // SAFETY: Valid auto-reset event handle.
                let _ = unsafe { WaitForSingleObject(cmd_event, 80) };
            } else if let Some((event, key)) =
                added.as_ref().filter(|_| res.0 == WAIT_OBJECT_0.0 + 2)
            {
                key.arm(event);
                // SAFETY: Valid auto-reset event handle.
                let _ = unsafe { WaitForSingleObject(cmd_event, 80) };
                follow_up_until = Some(Instant::now() + FOLLOW_UP_WINDOW);
                dir_changed = source.moved();
            } else if res == WAIT_TIMEOUT {
                if follow_up_until.is_some_and(|until| Instant::now() >= until) {
                    follow_up_until = None;
                }
                dir_changed = source.moved();
            } else if res.0 != WAIT_OBJECT_0.0 {
                break;
            }

            if let Ok(mut guard) = wake.0.lock() {
                if guard.stopped {
                    break;
                }
                cmds = guard.cmds.drain(..).collect();
            }
        }

        let mut need_db_sync = dir_changed;
        for cmd in cmds {
            match cmd {
                BridgeCmd::Stop => break 'outer,
                BridgeCmd::InjectTest { title, body } => {
                    let ts = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let id = TEST_NOTIF_SEQ.load(Ordering::Relaxed).saturating_sub(1);
                    let item = CapturedNotification {
                        id,
                        app_name: "GlassShell".to_string(),
                        aumid: "GlassShell.Portable".to_string(),
                        category: NotificationCategory::SystemUtility,
                        title,
                        body,
                        timestamp_unix_secs: ts,
                        thumbnail_rgba: None,
                        launch_arg: None,
                        needs_native: false,
                    };
                    if manual_tests.len() >= 8 {
                        manual_tests.pop_back();
                    }
                    manual_tests.push_front(item);
                    tracker.note_manual_test("GlassShell");
                }
                BridgeCmd::Dismiss(id) => {
                    tracker.dismiss(id);
                    manual_tests.retain(|m| m.id != id);
                    if let Ok(mut snap) = shared.snapshot.lock() {
                        snap.retain(|n| n.id != id);
                        let list: Vec<CapturedNotification> = snap.iter().cloned().collect();
                        let st = NotificationBridgeStatus::ActivePortable {
                            count: list.len(),
                            received: tracker.received_total,
                            last_app: tracker.last_app.clone(),
                        };
                        if let Ok(mut sg) = shared.status.lock() {
                            *sg = st.clone();
                        }
                        update_global_state(&list, st);
                    }
                }
                BridgeCmd::ClearAll => {
                    tracker.clear_all();
                    manual_tests.clear();
                    if let Ok(mut snap) = shared.snapshot.lock() {
                        snap.clear();
                    }
                    let st = NotificationBridgeStatus::ActivePortable {
                        count: 0,
                        received: tracker.received_total,
                        last_app: tracker.last_app.clone(),
                    };
                    if let Ok(mut sg) = shared.status.lock() {
                        *sg = st.clone();
                    }
                    update_global_state(&[], st);
                }
                BridgeCmd::InspectToastHwnd {
                    hwnd_raw,
                    suppress_native,
                } => {
                    // Any popup of the shell host is a hint that a notification was written, so
                    // the database is watched even if the window cannot be verified yet.
                    follow_up_until = Some(Instant::now() + FOLLOW_UP_WINDOW);
                    need_db_sync |= source.moved();
                    pending_popups.retain(|p| p.hwnd_raw != hwnd_raw);
                    if pending_popups.len() >= MAX_PENDING_POPUPS {
                        pending_popups.remove(0);
                    }
                    pending_popups.push(PendingPopup {
                        hwnd_raw,
                        suppress_native,
                        until: Instant::now() + POPUP_RETRY_WINDOW,
                    });
                }
            }
        }

        if need_db_sync && shared.alive.load(Ordering::Acquire) {
            log_toast("sync");
            source.mark();
            sync(&mut source, &mut tracker, &manual_tests);
        }

        // After the read: a popup is hidden only once its notification is known. The window can
        // also become visible or get its content after the last event about it.
        if !pending_popups.is_empty() {
            let rows = shared
                .snapshot
                .lock()
                .map(|g| g.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            pending_popups.retain(|p| {
                match check_toast_popup(p.hwnd_raw, p.suppress_native, &rows, &uia, &true_cond) {
                    Ok(()) => false,
                    Err(reason) if Instant::now() >= p.until => {
                        log_toast(&format!("popup 0x{:x}: gave up, {reason}", p.hwnd_raw));
                        false
                    }
                    Err(_) => true,
                }
            });
        }
    }
}

pub(crate) fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_chars_respects_utf8_boundaries() {
        assert_eq!(truncate_chars("Привет мир!", 6), "Приве…");
        assert_eq!(truncate_chars("hello", 10), "hello");
        assert_eq!(truncate_chars("  padded  ", 10), "padded");
    }

    #[test]
    fn unix_timestamp_conversion_handles_epoch_and_modern_dates() {
        let ft = 116_444_736_000_000_000_i64 + 1_704_067_200_i64 * 10_000_000;
        assert_eq!(winrt_datetime_to_unix_secs(ft), 1_704_067_200);
    }

    #[test]
    fn wal_header_gate_reads_only_when_something_may_be_new() {
        let dir = std::env::temp_dir().join(format!("gs-shm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shm = dir.join("wpndatabase.db-shm");
        assert_eq!(read_shm_header(&shm), None);
        std::fs::write(&shm, [1u8; 47]).unwrap();
        assert_eq!(read_shm_header(&shm), None, "a short header is unreadable");
        std::fs::write(&shm, [1u8; 64]).unwrap();
        let seen = read_shm_header(&shm);
        assert!(!wal_moved(seen, read_shm_header(&shm)));
        std::fs::write(&shm, [2u8; 64]).unwrap();
        assert!(wal_moved(seen, read_shm_header(&shm)));
        assert!(wal_moved(seen, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn toast_size_and_actions_are_recognised() {
        // The same 364x180 DIP toast at 100% and 200%, and a tall picture toast at 150%.
        assert!(is_toast_sized(364, 180, 96));
        assert!(is_toast_sized(728, 360, 192));
        assert!(is_toast_sized(546, 930, 144));
        assert!(!is_toast_sized(1920, 1080, 96));
        assert!(!is_toast_sized(150, 30, 96));
        assert!(is_toast_action_element("VerbButton", 0));
        assert!(is_toast_action_element("", UIA_EditControlTypeId.0));
        assert!(!is_toast_action_element("DismissButton", 0));
    }

    #[test]
    fn a_popup_without_a_fresh_matching_row_has_no_replacement() {
        let row = CapturedNotification {
            id: 1,
            app_name: "App".into(),
            aumid: "App".into(),
            category: NotificationCategory::SystemUtility,
            title: "System Mode".into(),
            body: "Turbo".into(),
            timestamp_unix_secs: 1_000,
            thumbnail_rgba: None,
            launch_arg: None,
            needs_native: false,
        };
        let rows = [row.clone()];
        let texts = |a: &str, b: &str| vec![a.to_string(), b.to_string()];
        assert!(has_replacement(&rows, &texts("App", "System  Mode"), 1_005));
        assert!(has_replacement(&rows, &texts("Turbo", ""), 1_005));
        assert!(!has_replacement(&rows, &texts("App", "Other"), 1_005));
        assert!(!has_replacement(&rows, &texts("", ""), 1_005));
        assert!(!has_replacement(
            &rows,
            &texts("System Mode", "Turbo"),
            2_000
        ));
        assert!(!has_replacement(&[], &texts("System Mode", "Turbo"), 1_005));
        let with_buttons = [CapturedNotification {
            needs_native: true,
            ..row
        }];
        assert!(!has_replacement(
            &with_buttons,
            &texts("System Mode", "Turbo"),
            1_005
        ));
    }

    #[test]
    fn parse_uia_toast_texts_extracts_named_fields_and_rejects_action_center() {
        let pairs = vec![
            ("AppNameText".into(), "Telegram".into()),
            ("TitleText".into(), "Alice".into()),
            ("MessageText".into(), "Hey there!".into()),
            ("DismissButton".into(), "Dismiss".into()),
        ];
        assert_eq!(
            parse_uia_toast_texts(&pairs, "New notification", "NormalToastView", "CoreWindow"),
            Some(("Telegram".into(), "Alice".into(), "Hey there!".into()))
        );

        let fallback = vec![
            ("".into(), "Discord".into()),
            ("".into(), "General".into()),
            ("".into(), "Ping!".into()),
        ];
        assert_eq!(
            parse_uia_toast_texts(&fallback, "Toast notification", "", "CoreWindow"),
            Some(("Discord".into(), "General".into(), "Ping!".into()))
        );

        assert!(parse_uia_toast_texts(&pairs, "Notification Center", "", "CoreWindow").is_none());
        assert!(parse_uia_toast_texts(
            &[("QuickActions".into(), "Wi-Fi".into())],
            "Control Center",
            "ControlCenter",
            "CoreWindow"
        )
        .is_none());
    }

    #[test]
    fn aumid_dictionary_resolves_popular_system_oem_and_browser_attribution() {
        assert_eq!(
            normalize_notification_app_name(
                "Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
                "Microsoft.ScreenSketch_8wekyb3d8bbwe!App"
            ),
            "Snipping Tool"
        );
        assert_eq!(
            normalize_notification_app_name(
                "TelegramDesktop.TelegramDesktop_t4vj0pshhgkwm!App",
                ""
            ),
            "Telegram"
        );
        assert_eq!(
            normalize_notification_app_name("MSEdge", "MSEdge"),
            "Microsoft Edge"
        );
        assert_eq!(
            normalize_notification_app_name("", "Windows.SystemToast.SecurityAndMaintenance"),
            "Windows Security"
        );
        assert_eq!(
            normalize_notification_app_name("", "Windows.SystemToast.WindowsUpdate.Notification"),
            "Windows Update"
        );
        assert_eq!(
            normalize_notification_app_name("", "Windows.SystemToast.AutoPlay"),
            "USB & Devices"
        );
        assert_eq!(
            normalize_notification_app_name("", "AcerIncorporated.PredatorSense_48v6wq660c5m!App"),
            "Acer PredatorSense"
        );
        assert_eq!(
            normalize_notification_app_name("", "B9ECED6F.ArmouryCrate_qmba6cd70vzyy!App"),
            "ASUS Armoury Crate"
        );
        assert_eq!(
            normalize_notification_app_name("", "Microsoft.VisualStudioCode"),
            "Visual Studio Code"
        );
        assert_eq!(
            normalize_notification_app_name(
                "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\MyCoolApp\\CoolHelper.exe",
                ""
            ),
            "CoolHelper"
        );
        assert_eq!(
            normalize_notification_app_name("com.example.MyTool_abcdef123456!App", ""),
            "MyTool"
        );

        let (edge_web, _) =
            resolve_notification_app_label("", "MSEdge", Some("via github.com"), false);
        assert_eq!(edge_web, "Microsoft Edge · github.com");
    }

    #[test]
    fn tracker_handles_startup_watermark_live_capture_dedup_and_dismiss() {
        let mut tr = WpnNotificationTracker::new();
        let now_ft = 133_600_000_000_000_000_i64;
        let row1 = WpnRawNotification {
            id: 1,
            order: 1,
            handler_id: 10,
            aumid: "TelegramDesktop.TelegramDesktop_t4vj0pshhgkwm!App".into(),
            handler_type: "app:desktop".into(),
            notif_type: "toast".into(),
            payload_xml: "<toast><visual><binding template=\"ToastGeneric\"><text>Bob</text><text>Hello</text></binding></visual></toast>".into(),
            tag: String::new(),
            group: String::new(),
            arrival_filetime: now_ft - 50_000_000,
            expiry_filetime: 0,
        };

        // Initial load populates snapshot & received count, emits zero startup banners.
        let (snap0, new0) = tr.ingest_raw_rows(std::slice::from_ref(&row1), now_ft, false, false);
        assert_eq!(snap0.len(), 1);
        assert!(new0.is_empty());
        assert_eq!(tr.received_total, 1);
        assert_eq!(tr.last_app.as_deref(), Some("Telegram"));

        // Second ingest with same row emits nothing.
        let (snap1, new1) = tr.ingest_raw_rows(
            std::slice::from_ref(&row1),
            now_ft + 10_000_000,
            false,
            false,
        );
        assert_eq!(snap1.len(), 1);
        assert!(new1.is_empty());
        assert_eq!(tr.received_total, 1);

        // Live notification arrives (new ID) -> emits banner, increments received, updates last_app.
        let row2 = WpnRawNotification {
            id: 2,
            order: 2,
            handler_id: 11,
            aumid: "MSEdge".into(),
            handler_type: "app:desktop".into(),
            notif_type: "toast".into(),
            payload_xml: "<toast><visual><binding template=\"ToastGeneric\"><text>Issue #42</text><text>New comment</text><text placement=\"attribution\">https://github.com/org/repo</text></binding></visual></toast>".into(),
            tag: String::new(),
            group: String::new(),
            arrival_filetime: now_ft + 20_000_000,
            expiry_filetime: 0,
        };
        let (snap2, new2) = tr.ingest_raw_rows(
            &[row1.clone(), row2.clone()],
            now_ft + 20_000_000,
            false,
            false,
        );
        assert_eq!(snap2.len(), 2);
        assert_eq!(new2.len(), 1);
        assert_eq!(new2[0].app_name, "Microsoft Edge · github.com");
        assert_eq!(tr.received_total, 2);
        assert_eq!(tr.last_app.as_deref(), Some("Microsoft Edge · github.com"));

        // Duplicate content burst with a different ID within 6s is deduplicated.
        let mut row2_dup = row2.clone();
        row2_dup.id = 3;
        row2_dup.arrival_filetime = now_ft + 30_000_000;
        let (_snap3, new3) = tr.ingest_raw_rows(
            &[row1.clone(), row2.clone(), row2_dup],
            now_ft + 30_000_000,
            false,
            false,
        );
        assert!(new3.is_empty());

        // Dismissing ID 2 keeps it out of snapshot even if DB still lists it.
        tr.dismiss(2);
        let (snap4, _) = tr.ingest_raw_rows(&[row1, row2], now_ft + 40_000_000, false, false);
        assert_eq!(snap4.len(), 1);
        assert_eq!(snap4[0].id, 1);
    }

    #[test]
    fn classify_categories_and_dwell_times() {
        assert_eq!(
            classify_notification_category("Telegram", "", "Alice", "Hi"),
            NotificationCategory::Messenger
        );
        assert_eq!(
            classify_notification_category("Spotify", "", "Track", "Artist"),
            NotificationCategory::MediaPlayer
        );
        assert_eq!(
            classify_notification_category("Steam", "", "Invite", "Play?"),
            NotificationCategory::GamingLauncher
        );
        assert_eq!(
            classify_notification_category("Google Chrome", "", "GitHub", "PR merged"),
            NotificationCategory::BrowserWebApp
        );
        assert_eq!(
            classify_notification_category("Snipping Tool", "", "Screenshot copied", ""),
            NotificationCategory::SystemUtility
        );
        assert_eq!(
            classify_notification_category("Clock", "", "Timer done", ""),
            NotificationCategory::ReminderCalendar
        );
        assert_eq!(
            classify_notification_category("CustomApp", "", "Hello", "World"),
            NotificationCategory::General
        );
        assert_eq!(
            category_dwell_ms(NotificationCategory::ReminderCalendar),
            7_000
        );
        assert!(
            category_dwell_ms(NotificationCategory::ReminderCalendar)
                > category_dwell_ms(NotificationCategory::Messenger)
        );
    }

    #[test]
    fn safe_toast_launch_uri_allowlists_only_safe_schemes_and_blocks_executables() {
        // Every allowlisted scheme must pass when well-formed.
        for allowed in [
            "ms-settings:bluetooth",
            "ms-settings:windowsupdate",
            "http://example.com/status",
            "https://example.com",
            "https://example.com/",
            "https://github.com/org/repo/pull/42",
            "mailto:dev@example.com",
            "tg://resolve?domain=glassshell",
            "discord://discord.com/channels/1/2",
            "steam://open/friends",
            "spotify://track/12345",
            "slack://channel?team=T1&id=C1",
            "whatsapp://send?phone=123456",
            "HTTPS://EXAMPLE.COM/CaseInsensitive",
        ] {
            assert!(
                validate_safe_toast_launch_uri(allowed).is_some(),
                "expected allowlisted URI to pass: {allowed}"
            );
        }

        // Executables, scripts, non-allowlisted schemes, local paths, and injection strings must be blocked.
        for blocked in [
            "",
            "   ",
            "calc.exe",
            "C:\\Windows\\System32\\cmd.exe",
            "C:\\Temp\\payload.bat",
            "script.cmd",
            "C:\\Users\\test\\run.ps1",
            "dropper.vbs",
            "evil.js",
            "file:///C:/Windows/System32/cmd.exe",
            "file:///C:/Temp/test.ps1",
            "cmd:/c whoami",
            "powershell://-enc ABC",
            "javascript:alert(1)",
            "vbscript:msgbox(1)",
            "ms-msdt:/id PCWDiagnostic",
            "shell:AppsFolder\\evil",
            "https://example.com/download/installer.exe",
            "https://example.com/script.ps1",
            "https://example.com/run.bat?x=1",
            "https://example.com/payload.cmd#frag",
            "https://example.com/macro.vbs",
            "https://example.com/loader.js",
            "https://example.com/bad space",
            "https://",
            "ms-settings:bluetooth & calc.exe",
            "ms-settings:foo|bar",
            "tg://open\ncalc.exe",
            "https://example.com/../secret",
            "https://example.com/%2e%2e/secret",
            "https://example.com/nested/dropper.exe/view",
            "https://\\\\server\\share\\payload",
            "\\\\server\\share\\file.png",
            "https://-evil-flag.example.com/path",
            "ms-settings:-flag",
            "mailto:-flag@example.com",
            "https://example.com/\u{202E}gnp.exe",
        ] {
            assert!(
                validate_safe_toast_launch_uri(blocked).is_none(),
                "expected dangerous/unlisted launch payload to be blocked: {blocked}"
            );
        }

        // Strict AUMID validation rejects flags, traversal, spaces, and script extensions.
        assert!(is_safe_launchable_aumid(
            "Microsoft.ScreenSketch_8wekyb3d8bbwe!App"
        ));
        assert!(!is_safe_launchable_aumid("-flag"));
        assert!(!is_safe_launchable_aumid("..\\evil.exe"));
        assert!(!is_safe_launchable_aumid("evil.ps1"));
        assert!(!is_safe_launchable_aumid("App With Spaces!Id"));
    }

    #[test]
    fn snipping_tool_detection_and_newest_screenshot_resolution_work_safely() {
        assert!(is_snipping_tool_notification(
            "Snipping Tool",
            "Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
            "Screenshot copied",
            ""
        ));
        assert!(is_snipping_tool_notification(
            "Windows",
            "",
            "Screenshot saved",
            "Saved to Screenshots"
        ));
        assert!(!is_snipping_tool_notification(
            "Telegram",
            "TelegramDesktop.TelegramDesktop_t4vj0pshhgkwm!App",
            "Alice",
            "Check out this photo"
        ));

        let tmp = std::env::temp_dir().join(format!("glassshell_shot_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let older_png = tmp.join("shot_old.png");
        fs::write(&older_png, b"old").unwrap();
        std::thread::sleep(Duration::from_millis(25));
        let newer_png = tmp.join("shot_new.png");
        fs::write(&newer_png, b"new").unwrap();
        std::thread::sleep(Duration::from_millis(25));
        // Even if an executable has a newer timestamp, it must NEVER be selected.
        let decoy_exe = tmp.join("malware.exe");
        fs::write(&decoy_exe, b"mz").unwrap();
        let decoy_ps1 = tmp.join("script.ps1");
        fs::write(&decoy_ps1, b"ps").unwrap();

        let picked = find_newest_screenshot_in_dir(&tmp).expect("must find newest png");
        assert_eq!(picked, newer_png);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn safe_launchable_aumid_blocks_system_toasts_and_raw_executables() {
        assert!(is_safe_launchable_aumid(
            "TelegramDesktop.TelegramDesktop_t4vj0pshhgkwm!App"
        ));
        assert!(is_safe_launchable_aumid("MSEdge"));
        assert!(is_safe_launchable_aumid(
            "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"
        ));
        assert!(!is_safe_launchable_aumid(""));
        assert!(!is_safe_launchable_aumid(
            "Windows.SystemToast.WindowsUpdate"
        ));
        assert!(!is_safe_launchable_aumid("C:\\Windows\\cmd.exe"));
        assert!(!is_safe_launchable_aumid("payload.ps1"));
        assert!(!is_safe_launchable_aumid("foo & calc"));
    }
}

#[cfg(test)]
mod clear_history_probe {
    /// Manual: `GS_CLEAR_AUMID=<id> cargo test -p glass_win_shell clears_one_app -- --ignored`
    #[test]
    #[ignore = "removes real notifications of the named app"]
    fn clears_one_app() {
        let aumid = std::env::var("GS_CLEAR_AUMID").unwrap_or_default();
        if !aumid.is_empty() {
            if let Err(e) = super::clear_app_history(&aumid) {
                panic!("{e}");
            }
        }
    }
}
