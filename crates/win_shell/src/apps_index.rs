use crate::com_guard::ComApartmentGuard;
use crate::shortcut::{
    extract_process_start_exe, has_scoping_launch_args, is_generic_launcher_exe_name,
    resolve_lnk_shortcut_full,
};
use crate::system_ops::{sys32_exe, win_root_exe};
use glass_core::paths;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu,
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_PublicDesktop, FOLDERID_StartMenu,
    IEnumShellItems, IShellItem, SHGetKnownFolderItem, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub launch_path: String,
    pub icon_path: Option<String>,
}

/// Canonical Start Menu / Desktop shortcut identity used by Dock & TopBar for zero-hack
/// Windows-native matching (AUMID, launch target, args, icon, and display name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutIdentity {
    pub name: String,
    pub lnk_path: String,
    pub target_path: String,
    pub args: String,
    pub icon_path: Option<String>,
    pub aumid: Option<String>,
}

#[derive(Default)]
struct ShortcutIdentityIndex {
    by_aumid: HashMap<String, ShortcutIdentity>,
    by_exe_path: HashMap<String, ShortcutIdentity>,
    by_squirrel_exe: HashMap<String, ShortcutIdentity>,
}

impl ShortcutIdentityIndex {
    fn record(&mut self, entry: ShortcutIdentity, is_start_menu: bool) {
        if let Some(ref aumid) = entry.aumid {
            let key = aumid.trim().to_ascii_lowercase();
            if !key.is_empty() && (is_start_menu || !self.by_aumid.contains_key(&key)) {
                self.by_aumid.insert(key, entry.clone());
            }
        }
        if let Some(sq_exe) = extract_process_start_exe(&entry.args) {
            if is_start_menu || !self.by_squirrel_exe.contains_key(&sq_exe) {
                self.by_squirrel_exe.insert(sq_exe, entry.clone());
            }
        }
        if !entry.target_path.is_empty() && !has_scoping_launch_args(&entry.args) {
            let norm = entry
                .target_path
                .trim()
                .replace('/', "\\")
                .to_ascii_lowercase();
            if norm.ends_with(".exe") {
                let fname = norm.rsplit('\\').next().unwrap_or(&norm);
                if !is_generic_launcher_exe_name(fname)
                    && (is_start_menu || !self.by_exe_path.contains_key(&norm))
                {
                    self.by_exe_path.insert(norm, entry);
                }
            }
        }
    }
}

static SHORTCUT_INDEX: Mutex<Option<ShortcutIdentityIndex>> = Mutex::new(None);

/// Non-blocking in-memory lookup returning the Start Menu / Desktop shortcut metadata for `aumid`.
pub fn lookup_shortcut_by_aumid(aumid: &str) -> Option<ShortcutIdentity> {
    let key = aumid.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    SHORTCUT_INDEX
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|idx| idx.by_aumid.get(&key).cloned()))
}

/// Non-blocking in-memory lookup returning the unscoped Start Menu / Desktop shortcut metadata
/// for an executable full path.
pub fn lookup_shortcut_by_exe(exe_path: &str) -> Option<ShortcutIdentity> {
    let norm = exe_path.trim().replace('/', "\\").to_ascii_lowercase();
    if norm.is_empty() {
        return None;
    }
    SHORTCUT_INDEX.lock().ok().and_then(|g| {
        g.as_ref()
            .and_then(|idx| idx.by_exe_path.get(&norm).cloned())
    })
}

/// Non-blocking in-memory lookup returning the shortcut metadata for a Squirrel `--processStart`
/// executable filename (e.g. `"discord.exe"`).
pub fn lookup_shortcut_by_squirrel_exe(exe_name: &str) -> Option<ShortcutIdentity> {
    let key = exe_name.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    SHORTCUT_INDEX.lock().ok().and_then(|g| {
        g.as_ref()
            .and_then(|idx| idx.by_squirrel_exe.get(&key).cloned())
    })
}

/// Resolves an installed app's Start Menu / Desktop `AppUserModelId` from its full `.exe` path
/// without hitting disk on the UI thread.
pub fn resolve_app_aumid_for_exe(exe_path: &str) -> Option<String> {
    lookup_shortcut_by_exe(exe_path).and_then(|s| s.aumid)
}

#[cfg(not(test))]
const MAX_EXE_DISPLAY_NAME_CACHE: usize = 256;
static EXE_DISPLAY_NAME_CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
#[cfg(not(test))]
static EXE_DISPLAY_NAME_WORKER: std::sync::OnceLock<std::sync::mpsc::SyncSender<String>> =
    std::sync::OnceLock::new();

#[cfg(not(test))]
fn exe_display_name_sender() -> &'static std::sync::mpsc::SyncSender<String> {
    EXE_DISPLAY_NAME_WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<String>(64);
        let _ = std::thread::Builder::new()
            .name("glass-exe-meta".into())
            .spawn(move || {
                while let Ok(raw_path) = rx.recv() {
                    let norm = raw_path.trim().replace('/', "\\").to_ascii_lowercase();
                    let p = Path::new(&raw_path);
                    let resolved = if p.is_file() {
                        read_exe_display_name(p)
                    } else {
                        None
                    };
                    let mut changed = false;
                    if let Ok(mut guard) = EXE_DISPLAY_NAME_CACHE.lock() {
                        let map = guard.get_or_insert_with(|| HashMap::with_capacity(64));
                        if map.len() >= MAX_EXE_DISPLAY_NAME_CACHE && !map.contains_key(&norm) {
                            map.clear();
                        }
                        if resolved.is_some() {
                            changed = true;
                        }
                        map.insert(norm, resolved);
                    }
                    if changed {
                        notify_waiters();
                    }
                }
            });
        tx
    })
}

/// Non-blocking UI-safe lookup of an executable's Win32 `FileDescription` / `ProductName`.
/// Returns immediately from memory; on a cold miss (outside unit tests), queues a single
/// background lookup on `glass-exe-meta` and notifies registered waiters once resolved.
pub fn lookup_cached_exe_display_name(exe_path: &str) -> Option<String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() || crate::icons::is_blocked_icon_path_lexical(trimmed) {
        return None;
    }
    let norm = trimmed.replace('/', "\\").to_ascii_lowercase();
    if !norm.ends_with(".exe") {
        return None;
    }
    if let Ok(mut guard) = EXE_DISPLAY_NAME_CACHE.lock() {
        let map = guard.get_or_insert_with(|| HashMap::with_capacity(64));
        if let Some(cached) = map.get(&norm) {
            return cached.clone();
        }
        #[cfg(not(test))]
        {
            if map.len() >= MAX_EXE_DISPLAY_NAME_CACHE {
                map.clear();
            }
            // Insert provisional `None` so rapid window refreshes never enqueue duplicate reads.
            map.insert(norm, None);
            let _ = exe_display_name_sender().try_send(trimmed.to_string());
        }
    }
    None
}

pub(crate) fn clear_exe_display_name_cache() {
    if let Ok(mut guard) = EXE_DISPLAY_NAME_CACHE.lock() {
        *guard = None;
    }
}

struct AppsCacheState {
    apps: Vec<InstalledApp>,
    rev: u64,
    scanned_at: Option<Instant>,
    from_disk_cache: bool,
}

struct ScanWaiter {
    hwnd_raw: isize,
    msg_id: u32,
    alive: Arc<AtomicBool>,
}

static APPS_CACHE: Mutex<Option<AppsCacheState>> = Mutex::new(None);
static SCAN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static SCAN_WAITERS: Mutex<Vec<ScanWaiter>> = Mutex::new(Vec::new());
static NEXT_REV: AtomicU64 = AtomicU64::new(1);

const CACHE_TTL: Duration = Duration::from_secs(600);
const DISK_CACHE_FILE: &str = "apps_index.v1.tsv";
const DISK_CACHE_HEADER: &str = "#GLASSSHELL_APPS_V1";

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn disk_cache_path() -> PathBuf {
    paths::cache_dir().join(DISK_CACHE_FILE)
}

fn escape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn serialize_disk_cache(apps: &[InstalledApp]) -> String {
    let mut out = String::with_capacity(apps.len() * 64 + 32);
    out.push_str(DISK_CACHE_HEADER);
    out.push('\n');
    for app in apps {
        out.push_str(&escape_tsv(&app.name));
        out.push('\t');
        out.push_str(&escape_tsv(&app.launch_path));
        out.push('\t');
        if let Some(ref ic) = app.icon_path {
            out.push_str(&escape_tsv(ic));
        }
        out.push('\n');
    }
    out
}

fn parse_disk_cache(raw: &str) -> Option<Vec<InstalledApp>> {
    let mut lines = raw.lines();
    let header = lines.next()?.trim();
    if header != DISK_CACHE_HEADER {
        return None;
    }
    let mut apps = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let name = unescape_tsv(parts.next()?);
        let launch_path = unescape_tsv(parts.next()?);
        let icon_raw = parts.next().map(unescape_tsv).unwrap_or_default();
        if name.trim().is_empty() || launch_path.trim().is_empty() {
            continue;
        }
        apps.push(InstalledApp {
            name,
            launch_path,
            icon_path: if icon_raw.is_empty() {
                None
            } else {
                Some(icon_raw)
            },
        });
    }
    if apps.is_empty() {
        None
    } else {
        Some(apps)
    }
}

fn load_disk_cache() -> Option<Vec<InstalledApp>> {
    let raw = fs::read_to_string(disk_cache_path()).ok()?;
    parse_disk_cache(&raw)
}

fn save_disk_cache(apps: &[InstalledApp]) {
    if apps.is_empty() {
        return;
    }
    let path = disk_cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tsv.tmp");
    let data = serialize_disk_cache(apps);
    if fs::write(&tmp, data).is_ok() && fs::rename(&tmp, &path).is_err() {
        let _ = fs::copy(&tmp, &path);
        let _ = fs::remove_file(&tmp);
    }
}

fn ensure_disk_cache_hydrated() {
    let needs_hydrate = APPS_CACHE.lock().map(|g| g.is_none()).unwrap_or(false);
    if !needs_hydrate {
        return;
    }
    if let Some(mut apps) = load_disk_cache() {
        apps.shrink_to_fit();
        if let Ok(mut guard) = APPS_CACHE.lock() {
            if guard.is_none() {
                let rev = NEXT_REV.fetch_add(1, Ordering::Relaxed);
                *guard = Some(AppsCacheState {
                    apps,
                    rev,
                    scanned_at: None,
                    from_disk_cache: true,
                });
            }
        }
    }
}

/// Prunes closed UI waiters and shrinks the waiter buffer.
pub fn clear_apps_index_waiters() {
    if let Ok(mut guard) = SCAN_WAITERS.lock() {
        guard.retain(|w| w.alive.load(Ordering::Relaxed) && w.hwnd_raw != 0);
        guard.shrink_to_fit();
    }
}

fn notify_waiters() {
    let waiters: Vec<ScanWaiter> = if let Ok(mut guard) = SCAN_WAITERS.lock() {
        guard.retain(|w| w.alive.load(Ordering::Relaxed) && w.hwnd_raw != 0);
        guard
            .iter()
            .map(|w| ScanWaiter {
                hwnd_raw: w.hwnd_raw,
                msg_id: w.msg_id,
                alive: Arc::clone(&w.alive),
            })
            .collect()
    } else {
        return;
    };
    for w in waiters {
        if w.alive.load(Ordering::Relaxed) && w.hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(w.hwnd_raw as *mut _), w.msg_id, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn fuzzy_app_score(name: &str, ql: &str) -> Option<i32> {
    let nl = name.to_lowercase();
    if nl == ql {
        return Some(1000);
    }
    if nl.starts_with(ql) {
        return Some(800 - (nl.len().min(60) as i32));
    }
    if nl
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(ql))
    {
        return Some(650 - (nl.len().min(60) as i32));
    }
    if let Some(pos) = nl.find(ql) {
        return Some(450 - (pos.min(80) as i32) * 2 - (nl.len().min(60) as i32));
    }
    // "vsc" is Visual Studio Code.
    let initials: String = nl
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .collect();
    if ql.chars().count() >= 2 && initials.starts_with(ql) {
        return Some(600 - (nl.len().min(60) as i32));
    }
    if has_typo_match(&nl, ql) {
        return Some(300 - (nl.len().min(60) as i32));
    }
    // Ordered character subsequence fallback
    let mut q_chars = ql.chars();
    let mut cur = q_chars.next()?;
    let mut gaps = 0i32;
    let mut started = false;
    for ch in nl.chars() {
        if ch == cur {
            started = true;
            if let Some(next) = q_chars.next() {
                cur = next;
            } else {
                return Some((220 - gaps * 4).max(10));
            }
        } else if started {
            gaps += 1;
        }
    }
    None
}

/// Whether a word of `name` starts with `query` apart from one wrong, missing, extra or swapped
/// letter. Short queries are left out: every name is one letter away from them.
fn has_typo_match(name: &str, query: &str) -> bool {
    let q: Vec<char> = query.chars().collect();
    if q.len() < 4 {
        return false;
    }
    name.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let w: Vec<char> = word.chars().collect();
        let i = q.iter().zip(&w).take_while(|(a, b)| a == b).count();
        if i == q.len() {
            return true;
        }
        let starts = |from_w: usize, from_q: usize| {
            w.get(from_w..)
                .is_some_and(|rest| rest.starts_with(&q[from_q..]))
        };
        let swapped = i + 1 < q.len()
            && w.get(i) == Some(&q[i + 1])
            && w.get(i + 1) == Some(&q[i])
            && starts(i + 2, i + 2);
        starts(i + 1, i + 1) || starts(i, i + 1) || starts(i + 1, i) || swapped
    })
}

/// Whether a Start Menu or Desktop shortcut only removes a program. The target tells more than the
/// name: "Uninstall Tool" starts `UninstallTool.exe`, its own program, and stays.
fn is_remover_shortcut(name_lower: &str, target_lower: &str, args_lower: &str) -> bool {
    let stem = Path::new(target_lower)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if args_lower.contains("uninstall") || (stem == "msiexec" && args_lower.contains("/x")) {
        return true;
    }
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    // Removers are "uninstall.exe", "unins000.exe" or "Uninstall Name.exe", never one plain word
    // that repeats the name of the shortcut.
    let own_program = !matches!(stem, "uninstall" | "uninst" | "uninstaller")
        && !stem.contains([' ', '-', '_'])
        && letters(stem) == letters(name_lower);
    !own_program && (is_clutter_name(name_lower) || stem.starts_with("unins"))
}

fn is_clutter_name(lower: &str) -> bool {
    // "Revo Uninstaller" is a program; "Uninstall Revo Uninstaller" removes it.
    lower.replace("uninstaller", "").contains("uninstall")
        || lower.contains("удалить")
        || lower.contains("деинсталл")
        || lower.contains("видалити")
        || lower.contains("readme")
        || lower.contains("documentation")
        || lower.contains("release notes")
        || lower.contains("license")
        || lower.contains("eula")
        || lower.contains("visit website")
        || lower.contains("website")
        || lower.contains("regulatory information")
        || lower.contains("support center")
        || lower.contains("user manual")
        || lower.contains("reference manual")
        || lower.contains("online help")
        || lower.contains("help file")
        || lower == "help"
}

fn is_helper_exe_stem(stem_lower: &str) -> bool {
    const EXACT: &[&str] = &[
        "launcher",
        "update",
        "updater",
        "uninstall",
        "uninst",
        "setup",
        "install",
        "installer",
        "elevate",
        "iediag",
        "iediagcmd",
        "extexport",
        "ielowutil",
        "ieinstal",
        "msoadfsb",
        "msoasb",
        "msoxmled",
        "sdxhelper",
        "wabmig",
        "tabtip",
        "squirrel",
        "createdump",
        "writeminidump",
    ];
    if EXACT.contains(&stem_lower) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "unins",
        "setup",
        "crashpad",
        "crashreporter",
        "gameoverlayui",
        "steamsysinfo",
        "steamerrorreporter",
        "streaming_client",
        "desktopoverlayhost",
        "encoderserver",
        "rtsshooksloader",
        "licensemanager",
        "vc_redist",
        "vcredist",
    ];
    if PREFIXES.iter().any(|p| stem_lower.starts_with(p)) {
        return true;
    }
    const SUBSTRINGS: &[&str] = &[
        "uninstall",
        "helper",
        "updater",
        "crashpad",
        "crashhandler",
        "subprocess",
        "minidump",
        "cefsharp",
        "webview2",
        "redist",
        "service",
        "daemon",
        "agent",
        "broker",
    ];
    SUBSTRINGS.iter().any(|s| stem_lower.contains(s))
}

fn is_non_app_uninstall_entry(name_lower: &str, path_lower: &str) -> bool {
    if is_clutter_name(name_lower) {
        return true;
    }
    if path_lower.contains("\\package cache\\") {
        return true;
    }
    const SKIP_PHRASES: &[&str] = &[
        "redistributable",
        "visual c++",
        ".net runtime",
        ".net desktop runtime",
        ".net sdk",
        "windows sdk",
        "windows app runtime",
        "security update",
        "hotfix",
        "update for ",
        "driver",
        "physx",
        "vulkan runtime",
        "directx",
        "application compatibility fix database",
        "user experience improvement program",
        "microsoft edge webview2",
        "installer",
    ];
    if SKIP_PHRASES.iter().any(|p| name_lower.contains(p)) {
        return true;
    }
    if name_lower.contains("kb")
        && name_lower.split(|c: char| !c.is_alphanumeric()).any(|tok| {
            tok.starts_with("kb") && tok.len() >= 6 && tok[2..].chars().all(|d| d.is_ascii_digit())
        })
    {
        return true;
    }
    false
}

fn expand_env_vars(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let vars: HashMap<String, String> = std::env::vars()
        .map(|(k, v)| (k.to_ascii_uppercase(), v))
        .collect();
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let key = after[..end].to_ascii_uppercase();
            if let Some(val) = vars.get(&key) {
                out.push_str(val);
            } else {
                out.push('%');
                out.push_str(&after[..end]);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn clean_command_path(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_env_vars(trimmed);
    let s = expanded.trim();

    if let Some(stripped) = s.strip_prefix('"') {
        if let Some(end_q) = stripped.find('"') {
            let p = stripped[..end_q].trim();
            if !p.is_empty() {
                let after = stripped[end_q + 1..].trim();
                if let Some(idx_str) = after.strip_prefix(',') {
                    let idx_trim = idx_str.trim();
                    if !idx_trim.is_empty()
                        && idx_trim
                            .trim_start_matches('-')
                            .chars()
                            .all(|c| c.is_ascii_digit())
                    {
                        return Some((p.to_string(), Some(format!("{p},{idx_trim}"))));
                    }
                }
                return Some((p.to_string(), None));
            }
        }
    }

    // Handle "C:\Path\App.exe,0" or "C:\Path\App.exe,-1"
    if let Some((before_comma, idx_str)) = s.rsplit_once(',') {
        let idx_trim = idx_str.trim();
        if !idx_trim.is_empty()
            && idx_trim
                .trim_start_matches('-')
                .chars()
                .all(|c| c.is_ascii_digit())
        {
            let clean_p = before_comma.trim().trim_matches('"');
            if !clean_p.is_empty() {
                return Some((clean_p.to_string(), Some(s.to_string())));
            }
        }
    }

    let clean_p = s.trim_matches('"');
    if clean_p.is_empty() {
        None
    } else {
        Some((clean_p.to_string(), None))
    }
}

/// Checks the PE header `Subsystem` in pure Rust (`IMAGE_SUBSYSTEM_WINDOWS_GUI == 2`).
fn is_windows_gui_exe(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 512];
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    if n < 64 || &header[0..2] != b"MZ" {
        return false;
    }
    let e_lfanew =
        u32::from_le_bytes([header[0x3C], header[0x3D], header[0x3E], header[0x3F]]) as usize;
    if !(64..=64 * 1024).contains(&e_lfanew) {
        return false;
    }

    // Standard PE OptionalHeader Subsystem sits at e_lfanew + 24 (COFF) + 68 (both PE32 & PE32+).
    let subsys_off = e_lfanew + 24 + 68;
    let pe_bytes = if subsys_off + 2 <= n {
        &header[e_lfanew..subsys_off + 2]
    } else {
        let mut pe_buf = [0u8; 96];
        if file.seek(SeekFrom::Start(e_lfanew as u64)).is_err() {
            return false;
        }
        let Ok(pn) = file.read(&mut pe_buf) else {
            return false;
        };
        if pn < 94 {
            return false;
        }
        return &pe_buf[0..4] == b"PE\0\0"
            && u16::from_le_bytes([pe_buf[24 + 68], pe_buf[24 + 69]]) == 2;
    };
    pe_bytes.len() >= 94
        && &pe_bytes[0..4] == b"PE\0\0"
        && u16::from_le_bytes([pe_bytes[24 + 68], pe_bytes[24 + 69]]) == 2
}

/// Parses up to 4 `(lang, code_page)` pairs from a potentially unaligned byte slice.
fn parse_lang_code_pages(bytes: &[u8]) -> Vec<String> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .take(4)
        .map(|chunk| {
            let lang = u16::from_ne_bytes([chunk[0], chunk[1]]);
            let code_page = u16::from_ne_bytes([chunk[2], chunk[3]]);
            format!("{lang:04x}{code_page:04x}")
        })
        .collect()
}

/// Decodes a NUL-terminated UTF-16 string from a potentially unaligned byte slice.
fn read_unaligned_utf16_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let ch = u16::from_ne_bytes([pair[0], pair[1]]);
        if ch == 0 {
            break;
        }
        units.push(ch);
    }
    String::from_utf16_lossy(&units)
}

/// Reads `FileDescription` or `ProductName` from an executable's Win32 VersionInfo resource.
fn read_exe_display_name(exe_path: &Path) -> Option<String> {
    let path_str = exe_path.to_str()?;
    let wide = to_wide(path_str);
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), Some(&mut handle));
        if size == 0 || size > 1024 * 1024 {
            return None;
        }
        // Use 8-byte aligned storage for GetFileVersionInfoW.
        let mut buf = vec![0u64; (size as usize).div_ceil(std::mem::size_of::<u64>())];
        if GetFileVersionInfoW(
            PCWSTR(wide.as_ptr()),
            handle,
            size,
            buf.as_mut_ptr() as *mut _,
        )
        .is_err()
        {
            return None;
        }

        let buf_start = buf.as_ptr() as usize;
        let buf_end = buf_start.saturating_add(size as usize);

        let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;
        let trans_query = to_wide(r"\VarFileInfo\Translation");
        let mut candidates = Vec::new();
        if VerQueryValueW(
            buf.as_ptr() as *const _,
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let p_addr = trans_ptr as usize;
            if p_addr >= buf_start && p_addr < buf_end {
                let avail = (buf_end - p_addr).min(trans_len as usize);
                // SAFETY: `p_addr..p_addr+avail` lies strictly within `buf`.
                let raw = std::slice::from_raw_parts(trans_ptr as *const u8, avail);
                candidates.extend(parse_lang_code_pages(raw));
            }
        }
        candidates.push("040904b0".to_string());
        candidates.push("040904e4".to_string());

        for lang_cp in &candidates {
            for field in ["FileDescription", "ProductName"] {
                let sub = to_wide(&format!(r"\StringFileInfo\{lang_cp}\{field}"));
                let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                let mut val_len = 0u32;
                if VerQueryValueW(
                    buf.as_ptr() as *const _,
                    PCWSTR(sub.as_ptr()),
                    &mut val_ptr,
                    &mut val_len,
                )
                .as_bool()
                    && !val_ptr.is_null()
                    && val_len > 1
                {
                    let p_addr = val_ptr as usize;
                    if p_addr >= buf_start && p_addr < buf_end {
                        let byte_len = (val_len as usize).saturating_mul(2);
                        let avail = (buf_end - p_addr).min(byte_len);
                        // SAFETY: `p_addr..p_addr+avail` lies strictly within `buf`.
                        let raw = std::slice::from_raw_parts(val_ptr as *const u8, avail);
                        let s = read_unaligned_utf16_bytes(raw).trim().to_string();
                        let clean = s
                            .strip_suffix(".exe")
                            .or_else(|| s.strip_suffix(".EXE"))
                            .map(str::trim)
                            .unwrap_or(s.as_str());
                        if !clean.is_empty()
                            && !clean.eq_ignore_ascii_case("TODO: <File description>")
                            && !clean.eq_ignore_ascii_case("Application")
                            && !clean.eq_ignore_ascii_case("Launcher")
                            && !clean.eq_ignore_ascii_case("BootstrapPackagedGame")
                        {
                            // If FileDescription was just the raw exe filename, keep looking so
                            // ProductName (e.g. "Counter-Strike 2") wins when present.
                            if field == "FileDescription"
                                && (s.ends_with(".exe") || s.ends_with(".EXE"))
                            {
                                continue;
                            }
                            return Some(clean.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

struct AppCollector {
    seen_names: HashSet<String>,
    seen_targets: HashSet<String>,
    apps: Vec<InstalledApp>,
}

/// `true` for a file inside an installed Store package. Windows denies reading its icon, and
/// `AppsFolder` lists the same app under its own id, so such a path must not take its name.
/// The aliases in the user's own `Microsoft\WindowsApps` folder are ordinary entries.
fn is_store_package_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains(r"\windowsapps\") && !lower.contains(r"\microsoft\windowsapps\")
}

impl AppCollector {
    fn new() -> Self {
        Self {
            seen_names: HashSet::new(),
            seen_targets: HashSet::new(),
            apps: Vec::new(),
        }
    }

    fn normalize_key(s: &str) -> String {
        s.trim().trim_matches('"').to_lowercase()
    }

    fn has_target(&self, target: &str) -> bool {
        let key = Self::normalize_key(target);
        !key.is_empty() && self.seen_targets.contains(&key)
    }

    fn add_app(
        &mut self,
        name: String,
        launch_path: String,
        resolved_target: Option<&str>,
        icon_path: Option<String>,
    ) {
        let trimmed = name.trim();
        let launch_trimmed = launch_path.trim();
        if trimmed.is_empty() || launch_trimmed.is_empty() {
            return;
        }
        let lower_name = trimmed.to_lowercase();
        if is_clutter_name(&lower_name) {
            return;
        }
        if is_store_package_file(launch_trimmed) {
            return;
        }
        let launch_key = Self::normalize_key(launch_trimmed);
        let target_key = resolved_target
            .map(Self::normalize_key)
            .filter(|k| !k.is_empty());

        if let Some(ref tk) = target_key {
            if self.seen_targets.contains(tk) {
                return;
            }
        }
        if self.seen_targets.contains(&launch_key) {
            return;
        }
        if !self.seen_names.insert(lower_name) {
            return;
        }
        self.seen_targets.insert(launch_key);
        if let Some(tk) = target_key {
            self.seen_targets.insert(tk);
        }
        self.apps.push(InstalledApp {
            name: trimmed.to_string(),
            launch_path: launch_trimmed.to_string(),
            icon_path,
        });
    }

    fn snapshot_sorted(&self) -> Vec<InstalledApp> {
        let mut out = self.apps.clone();
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }
}

fn known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None)
            .ok()
            .and_then(|pw| {
                let s = pw.to_string().ok();
                CoTaskMemFree(Some(pw.0 as *const _));
                s.map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
            })
    }
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, seen_dirs: &mut HashSet<String>, dir: PathBuf) {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return;
    }
    let key = dir.to_string_lossy().to_lowercase();
    if seen_dirs.insert(key) {
        dirs.push(dir);
    }
}

fn scan_shortcut_dir_recursive(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    include_exes: bool,
    is_start_menu: bool,
    collector: &mut AppCollector,
    shortcut_idx: &mut ShortcutIdentityIndex,
) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(512) {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Never follow NTFS junctions or symlinks when scanning shortcuts.
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            if depth < max_depth {
                let is_hidden_dot = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with('.'));
                if !is_hidden_dot {
                    scan_shortcut_dir_recursive(
                        &path,
                        depth + 1,
                        max_depth,
                        include_exes && depth < 2,
                        is_start_menu,
                        collector,
                        shortcut_idx,
                    );
                }
            }
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let trimmed = stem.trim();
        let lower = trimmed.to_lowercase();
        // A shortcut is judged by its target below.
        if trimmed.is_empty() || (!ext.eq_ignore_ascii_case("lnk") && is_clutter_name(&lower)) {
            continue;
        }

        if ext.eq_ignore_ascii_case("lnk") {
            let path_str = path.to_string_lossy().to_string();
            let resolved = resolve_lnk_shortcut_full(&path_str);
            let target_opt = resolved
                .as_ref()
                .map(|m| m.target.as_str())
                .filter(|t| !t.is_empty() && Path::new(t).exists());
            if let Some(t) = target_opt {
                let t_lower = t.to_lowercase();
                if t_lower.ends_with(".chm")
                    || t_lower.ends_with(".hlp")
                    || t_lower.ends_with(".txt")
                {
                    continue;
                }
            }
            let args = resolved
                .as_ref()
                .map(|m| m.args.to_lowercase())
                .unwrap_or_default();
            let target_lower = target_opt.unwrap_or_default().to_lowercase();
            if is_remover_shortcut(&lower, &target_lower, &args) {
                continue;
            }
            let icon_opt = resolved.as_ref().and_then(|m| m.icon_path.clone());
            if let Some(ref meta) = resolved {
                let target_owned = target_opt.unwrap_or("").to_string();
                if !target_owned.is_empty() || meta.aumid.is_some() {
                    shortcut_idx.record(
                        ShortcutIdentity {
                            name: trimmed.to_string(),
                            lnk_path: path_str.clone(),
                            target_path: target_owned,
                            args: meta.args.clone(),
                            icon_path: icon_opt.clone(),
                            aumid: meta.aumid.clone(),
                        },
                        is_start_menu,
                    );
                }
            }
            collector.add_app(trimmed.to_string(), path_str, target_opt, icon_opt);
        } else if ext.eq_ignore_ascii_case("url") || ext.eq_ignore_ascii_case("appref-ms") {
            let path_str = path.to_string_lossy().to_string();
            collector.add_app(trimmed.to_string(), path_str, None, None);
        } else if include_exes && ext.eq_ignore_ascii_case("exe") {
            if is_helper_exe_stem(&lower) || !is_windows_gui_exe(&path) {
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            let display = read_exe_display_name(&path).unwrap_or_else(|| trimmed.to_string());
            collector.add_app(display, path_str.clone(), Some(&path_str), None);
        }
    }
}

fn read_reg_string(key: HKEY, name: PCWSTR) -> Option<String> {
    unsafe {
        let mut ty = REG_VALUE_TYPE(0);
        let mut bytes = 0u32;
        if RegQueryValueExW(key, name, None, Some(&mut ty), None, Some(&mut bytes)).is_err()
            || !(2..=16384).contains(&bytes)
        {
            return None;
        }
        if ty != REG_SZ && ty != REG_EXPAND_SZ {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        if RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes),
        )
        .is_err()
        {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if raw.is_empty() {
            None
        } else if ty == REG_EXPAND_SZ || raw.contains('%') {
            Some(expand_env_vars(&raw))
        } else {
            Some(raw)
        }
    }
}

fn read_reg_dword(key: HKEY, name: PCWSTR) -> Option<u32> {
    unsafe {
        let mut ty = REG_VALUE_TYPE(0);
        let mut val = 0u32;
        let mut bytes = std::mem::size_of::<u32>() as u32;
        if RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut ty),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut bytes),
        )
        .is_ok()
            && ty == REG_DWORD
        {
            Some(val)
        } else {
            None
        }
    }
}

fn scan_registry_app_paths(hive: HKEY, collector: &mut AppCollector) {
    unsafe {
        let mut root = HKEY::default();
        let subkey = to_wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths");
        if RegOpenKeyExW(hive, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut root).is_err() {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                root,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            if idx > 1024 {
                break;
            }
            let mut sub = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(name_buf.as_ptr()), 0, KEY_READ, &mut sub).is_err() {
                continue;
            }
            let raw_path = read_reg_string(sub, PCWSTR::null());
            let _ = RegCloseKey(sub);

            let Some(raw) = raw_path else {
                continue;
            };
            let Some((exe_str, _)) = clean_command_path(&raw) else {
                continue;
            };
            let exe_path = Path::new(&exe_str);
            if !exe_path.is_file()
                || !exe_str.to_ascii_lowercase().ends_with(".exe")
                || collector.has_target(&exe_str)
            {
                continue;
            }
            let stem_lower = exe_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            if stem_lower.is_empty()
                || is_helper_exe_stem(&stem_lower)
                || !is_windows_gui_exe(exe_path)
            {
                continue;
            }
            let display_name = read_exe_display_name(exe_path).unwrap_or_else(|| {
                exe_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&stem_lower)
                    .to_string()
            });
            collector.add_app(display_name, exe_str.clone(), Some(&exe_str), None);
        }
        let _ = RegCloseKey(root);
    }
}

fn find_primary_gui_exe_in_dir(dir: &Path, display_name: &str) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let name_clean: String = display_name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    let folder_clean: String = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    let initials: String = display_name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .flat_map(|c| c.to_lowercase())
        .collect();

    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_exe = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false);
        if !is_exe {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem_lower = stem.to_lowercase();
        if is_helper_exe_stem(&stem_lower) || !is_windows_gui_exe(&p) {
            continue;
        }
        let stem_clean: String = stem
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        let mut score = 0i32;
        if stem_clean == name_clean && !name_clean.is_empty() {
            score += 100;
        } else if stem_clean == folder_clean && !folder_clean.is_empty() {
            score += 90;
        } else if !initials.is_empty() && initials.len() >= 2 && stem_clean == initials {
            score += 80;
        } else if !name_clean.is_empty()
            && (name_clean.contains(&stem_clean) || stem_clean.contains(&name_clean))
        {
            score += 60;
        } else {
            score += 10;
        }
        candidates.push((score, p.to_string_lossy().to_string()));
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    if candidates.len() == 1 || candidates.first().map(|c| c.0).unwrap_or(0) >= 60 {
        candidates.into_iter().next().map(|(_, p)| p)
    } else {
        None
    }
}

fn scan_registry_uninstall(hive: HKEY, sam_extra: u32, collector: &mut AppCollector) {
    unsafe {
        let mut root = HKEY::default();
        let subkey = to_wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
        if RegOpenKeyExW(
            hive,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ | windows::Win32::System::Registry::REG_SAM_FLAGS(sam_extra),
            &mut root,
        )
        .is_err()
        {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut key_name_buf = [0u16; 260];
            let mut key_name_len = key_name_buf.len() as u32;
            if RegEnumKeyExW(
                root,
                idx,
                PWSTR(key_name_buf.as_mut_ptr()),
                &mut key_name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            if idx > 2048 {
                break;
            }

            let key_name = String::from_utf16_lossy(&key_name_buf[..key_name_len as usize]);
            let mut sub = HKEY::default();
            if RegOpenKeyExW(
                root,
                PCWSTR(key_name_buf.as_ptr()),
                0,
                KEY_READ | windows::Win32::System::Registry::REG_SAM_FLAGS(sam_extra),
                &mut sub,
            )
            .is_err()
            {
                continue;
            }

            let sys_comp =
                read_reg_dword(sub, PCWSTR(to_wide("SystemComponent").as_ptr())).unwrap_or(0);
            let parent_key = read_reg_string(sub, PCWSTR(to_wide("ParentKeyName").as_ptr()));
            let release_type = read_reg_string(sub, PCWSTR(to_wide("ReleaseType").as_ptr()));
            let display_name = read_reg_string(sub, PCWSTR(to_wide("DisplayName").as_ptr()));
            let display_icon = read_reg_string(sub, PCWSTR(to_wide("DisplayIcon").as_ptr()));
            let install_loc = read_reg_string(sub, PCWSTR(to_wide("InstallLocation").as_ptr()));
            let _ = RegCloseKey(sub);

            if sys_comp != 0 || parent_key.is_some() {
                continue;
            }
            if let Some(ref rt) = release_type {
                let rtl = rt.to_lowercase();
                if rtl.contains("update") || rtl.contains("hotfix") {
                    continue;
                }
            }
            let Some(name) = display_name else {
                continue;
            };
            let name_lower = name.to_lowercase();
            let icon_lower = display_icon.as_deref().unwrap_or("").to_lowercase();
            if is_non_app_uninstall_entry(&name_lower, &icon_lower) {
                continue;
            }

            // Steam games register as "Steam App <appid>" with DisplayIcon pointing to an .ico
            if let Some(app_id) = key_name.strip_prefix("Steam App ") {
                let id_trim = app_id.trim();
                if !id_trim.is_empty() && id_trim.chars().all(|c| c.is_ascii_digit()) {
                    let uri = format!("steam://rungameid/{id_trim}");
                    let ic = display_icon
                        .as_deref()
                        .and_then(clean_command_path)
                        .map(|(p, full)| full.unwrap_or(p))
                        .filter(|p| {
                            let bare = p.rsplit_once(',').map(|(b, _)| b).unwrap_or(p);
                            Path::new(bare.trim_matches('"')).exists()
                        });
                    collector.add_app(name, uri, None, ic);
                    continue;
                }
            }

            let mut resolved_exe: Option<String> = None;
            if let Some(ref di) = display_icon {
                if let Some((exe_p, _)) = clean_command_path(di) {
                    let p = Path::new(&exe_p);
                    if p.is_file() && exe_p.to_ascii_lowercase().ends_with(".exe") {
                        let stem = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_lowercase())
                            .unwrap_or_default();
                        if !is_helper_exe_stem(&stem) && is_windows_gui_exe(p) {
                            resolved_exe = Some(exe_p);
                        }
                    }
                }
            }

            if resolved_exe.is_none() {
                if let Some(ref loc) = install_loc {
                    let loc_clean = expand_env_vars(loc.trim().trim_matches('"'));
                    let loc_path = Path::new(&loc_clean);
                    resolved_exe = find_primary_gui_exe_in_dir(loc_path, &name);
                }
            }

            if let Some(exe) = resolved_exe {
                collector.add_app(name, exe.clone(), Some(&exe), None);
            }
        }
        let _ = RegCloseKey(root);
    }
}

/// Enumerates Windows `shell:AppsFolder` (all UWP / Microsoft Store / MSIX / PWA / Inbox / Win32 apps).
fn scan_shell_apps_folder(collector: &mut AppCollector) {
    unsafe {
        let Ok(folder): Result<IShellItem, _> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return;
        };
        let Ok(enum_items): Result<IEnumShellItems, _> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return;
        };

        let mut batch: [Option<IShellItem>; 16] = Default::default();
        loop {
            let mut fetched = 0u32;
            let hr = enum_items.Next(&mut batch, Some(&mut fetched));
            if fetched == 0 {
                break;
            }
            for item in batch.iter_mut().take(fetched as usize) {
                if let Some(si) = item.take() {
                    let display = si
                        .GetDisplayName(SIGDN_NORMALDISPLAY)
                        .ok()
                        .and_then(|pw| {
                            let s = pw.to_string().ok();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        })
                        .unwrap_or_default();
                    let parsing = si
                        .GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                        .ok()
                        .and_then(|pw| {
                            let s = pw.to_string().ok();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let trimmed = display.trim();
                    let parsing_trim = parsing.trim();
                    let lower = trimmed.to_lowercase();
                    if trimmed.is_empty() || parsing_trim.is_empty() || is_clutter_name(&lower) {
                        continue;
                    }

                    // AppsFolder returns raw filesystem paths (e.g. C:\...\App.exe) or URLs for some
                    // Win32 entries; avoid wrapping local paths inside "shell:AppsFolder\C:\...".
                    let lower_p = parsing_trim.to_ascii_lowercase();
                    if lower_p.starts_with("http://") || lower_p.starts_with("https://") {
                        continue;
                    }
                    let is_fs_path = (parsing_trim.len() >= 3
                        && parsing_trim.as_bytes()[1] == b':'
                        && (parsing_trim.as_bytes()[2] == b'\\'
                            || parsing_trim.as_bytes()[2] == b'/'))
                        || parsing_trim.starts_with(r"\\");

                    if is_fs_path {
                        let p = Path::new(parsing_trim);
                        if p.exists() {
                            collector.add_app(
                                trimmed.to_string(),
                                parsing_trim.to_string(),
                                Some(parsing_trim),
                                None,
                            );
                        }
                    } else {
                        let launch = format!("shell:AppsFolder\\{parsing_trim}");
                        collector.add_app(trimmed.to_string(), launch, None, None);
                    }
                }
            }
            // Stop on COM error; otherwise loop until `Next` yields `fetched == 0`.
            if hr.is_err() {
                break;
            }
        }
    }
}

fn scan_program_dirs(collector: &mut AppCollector) {
    let mut roots: Vec<(PathBuf, bool)> = Vec::new();
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(la).join("Programs");
        if p.is_dir() {
            roots.push((p, true));
        }
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(val) = std::env::var(env_key) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                roots.push((p, false));
            }
        }
    }

    const SKIP_DIRS: &[&str] = &[
        "common files",
        "windows",
        "windowsapps",
        "modifiablewindowsapps",
        "reference assemblies",
        "uninstall information",
        "packagemanagement",
        "msbuild",
        "dotnet",
        "internet explorer",
        "windows defender",
        "windows mail",
        "windows media player",
        "windows nt",
        "windows photo viewer",
        "windows portable devices",
        "windows security",
        "windows sidebar",
        "windows powershell",
        "nvidia corporation",
    ];

    for (root, is_user_programs) in roots {
        let Ok(dirs) = fs::read_dir(&root) else {
            continue;
        };
        for entry in dirs.flatten().take(512) {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            let dir = entry.path();
            let folder_name = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let folder_lower = folder_name.to_lowercase();
            if folder_lower.is_empty()
                || SKIP_DIRS
                    .iter()
                    .any(|s| folder_lower == *s || folder_lower.starts_with("windows "))
            {
                continue;
            }
            if is_user_programs {
                // In %LOCALAPPDATA%\Programs\<App>, pick primary GUI exe(s) at depth 1-2.
                if let Some(exe) = find_primary_gui_exe_in_dir(&dir, &folder_name) {
                    if !collector.has_target(&exe) {
                        let disp = read_exe_display_name(Path::new(&exe))
                            .unwrap_or_else(|| folder_name.clone());
                        collector.add_app(disp, exe.clone(), Some(&exe), None);
                    }
                }
            } else {
                // In Program Files, only promote folders whose primary GUI exe matches the folder
                // and isn't already covered by Start Menu / AppsFolder / Uninstall.
                let mut has_direct_exe = false;
                let folder_has_known_exe = fs::read_dir(&dir)
                    .ok()
                    .map(|rd| {
                        rd.flatten().any(|e| {
                            let p = e.path();
                            if p.is_file()
                                && p.extension()
                                    .and_then(|ex| ex.to_str())
                                    .map(|ex| ex.eq_ignore_ascii_case("exe"))
                                    .unwrap_or(false)
                            {
                                has_direct_exe = true;
                                collector.has_target(&p.to_string_lossy())
                            } else {
                                false
                            }
                        })
                    })
                    .unwrap_or(false);
                if folder_has_known_exe {
                    continue;
                }
                if let Some(exe) = find_primary_gui_exe_in_dir(&dir, &folder_name) {
                    let disp = read_exe_display_name(Path::new(&exe))
                        .unwrap_or_else(|| folder_name.clone());
                    collector.add_app(disp, exe.clone(), Some(&exe), None);
                } else if !has_direct_exe {
                    // Check one level deeper for Vendor\App\App.exe layouts.
                    if let Ok(sub_rd) = fs::read_dir(&dir) {
                        for sub_e in sub_rd.flatten() {
                            let sub_dir = sub_e.path();
                            if !sub_dir.is_dir() {
                                continue;
                            }
                            let sub_name = sub_dir
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            let sub_lower = sub_name.to_lowercase();
                            if sub_name.is_empty()
                                || matches!(
                                    sub_lower.as_str(),
                                    "bin" | "lib" | "locales" | "resources" | "doc" | "docs"
                                )
                            {
                                continue;
                            }
                            if let Some(exe) = find_primary_gui_exe_in_dir(&sub_dir, &sub_name) {
                                if !collector.has_target(&exe) {
                                    let disp = read_exe_display_name(Path::new(&exe))
                                        .unwrap_or_else(|| sub_name.clone());
                                    collector.add_app(disp, exe.clone(), Some(&exe), None);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn add_windows_builtin_fallbacks(collector: &mut AppCollector) {
    let builtins: [(&str, String); 10] = [
        ("Control Panel", sys32_exe("control.exe")),
        ("Registry Editor", win_root_exe("regedit.exe")),
        ("Task Manager", sys32_exe("taskmgr.exe")),
        ("Command Prompt", sys32_exe("cmd.exe")),
        (
            "Windows PowerShell",
            sys32_exe(r"WindowsPowerShell\v1.0\powershell.exe"),
        ),
        ("Notepad", sys32_exe("notepad.exe")),
        ("Paint", sys32_exe("mspaint.exe")),
        ("Resource Monitor", sys32_exe("resmon.exe")),
        ("Remote Desktop Connection", sys32_exe("mstsc.exe")),
        ("File Explorer", win_root_exe("explorer.exe")),
    ];
    for (name, path) in builtins {
        if Path::new(&path).is_file() {
            collector.add_app(name.to_string(), path.clone(), Some(&path), None);
        }
    }
}

fn collect_shortcut_directories() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut start_dirs = Vec::new();
    let mut seen_start = HashSet::new();
    for fid in [
        &FOLDERID_CommonStartMenu,
        &FOLDERID_StartMenu,
        &FOLDERID_CommonPrograms,
        &FOLDERID_Programs,
    ] {
        if let Some(p) = known_folder_path(fid) {
            push_unique_dir(&mut start_dirs, &mut seen_start, p);
        }
    }
    if let Ok(pd) = std::env::var("PROGRAMDATA") {
        push_unique_dir(
            &mut start_dirs,
            &mut seen_start,
            PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu"),
        );
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        push_unique_dir(
            &mut start_dirs,
            &mut seen_start,
            PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu"),
        );
    }

    let mut desktop_dirs = Vec::new();
    let mut seen_desk = HashSet::new();
    for fid in [&FOLDERID_Desktop, &FOLDERID_PublicDesktop] {
        if let Some(p) = known_folder_path(fid) {
            push_unique_dir(&mut desktop_dirs, &mut seen_desk, p);
        }
    }
    if let Ok(up) = std::env::var("USERPROFILE") {
        push_unique_dir(
            &mut desktop_dirs,
            &mut seen_desk,
            PathBuf::from(up).join("Desktop"),
        );
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        push_unique_dir(
            &mut desktop_dirs,
            &mut seen_desk,
            PathBuf::from(pub_dir).join("Desktop"),
        );
    }

    (start_dirs, desktop_dirs)
}

fn run_phased_scan(publish_phase1: bool) -> Vec<InstalledApp> {
    let mut collector = AppCollector::new();
    let mut shortcut_idx = ShortcutIdentityIndex::default();

    // Phase 1: Start Menu, Desktop (including OneDrive-redirected), Registry App Paths & Uninstall.
    let (start_dirs, desktop_dirs) = collect_shortcut_directories();
    for dir in start_dirs {
        scan_shortcut_dir_recursive(&dir, 0, 4, false, true, &mut collector, &mut shortcut_idx);
    }
    for dir in desktop_dirs {
        scan_shortcut_dir_recursive(&dir, 0, 0, true, false, &mut collector, &mut shortcut_idx);
    }
    if let Ok(mut guard) = SHORTCUT_INDEX.lock() {
        *guard = Some(shortcut_idx);
    }
    scan_registry_app_paths(HKEY_CURRENT_USER, &mut collector);
    scan_registry_app_paths(HKEY_LOCAL_MACHINE, &mut collector);
    scan_registry_uninstall(HKEY_CURRENT_USER, 0, &mut collector);
    scan_registry_uninstall(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY.0, &mut collector);
    scan_registry_uninstall(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY.0, &mut collector);

    if publish_phase1 && !collector.apps.is_empty() {
        let should_publish_partial = APPS_CACHE
            .lock()
            .map(|g| g.as_ref().map(|s| s.apps.is_empty()).unwrap_or(true))
            .unwrap_or(false);
        if should_publish_partial {
            let partial = collector.snapshot_sorted();
            if let Ok(mut guard) = APPS_CACHE.lock() {
                let rev = NEXT_REV.fetch_add(1, Ordering::Relaxed);
                *guard = Some(AppsCacheState {
                    apps: partial,
                    rev,
                    scanned_at: None,
                    from_disk_cache: false,
                });
            }
            notify_waiters();
        }
    }

    // Phase 2: Windows shell:AppsFolder (UWP/Store/PWA/Inbox) + Program Files + Windows built-ins.
    scan_shell_apps_folder(&mut collector);
    scan_program_dirs(&mut collector);
    add_windows_builtin_fallbacks(&mut collector);

    let mut apps = collector.snapshot_sorted();
    apps.shrink_to_fit();
    if let Ok(mut guard) = APPS_CACHE.lock() {
        let rev = NEXT_REV.fetch_add(1, Ordering::Relaxed);
        *guard = Some(AppsCacheState {
            apps: apps.clone(),
            rev,
            scanned_at: Some(Instant::now()),
            from_disk_cache: false,
        });
    }
    save_disk_cache(&apps);
    apps
}

/// Returns the already-cached application inventory in <0.1ms without blocking the UI thread.
/// Hydrates from the persistent disk cache on first access if available.
pub fn get_cached_installed_apps() -> Vec<InstalledApp> {
    ensure_disk_cache_hydrated();
    APPS_CACHE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|st| st.apps.clone()))
        .unwrap_or_default()
}

/// Returns `(revision, cached_apps)` so UI consumers can detect updates even when list length is unchanged.
pub fn get_cached_installed_apps_with_rev() -> (u64, Vec<InstalledApp>) {
    ensure_disk_cache_hydrated();
    APPS_CACHE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|st| (st.rev, st.apps.clone())))
        .unwrap_or((0, Vec::new()))
}

/// Returns `true` when the in-memory app cache was freshly scanned within `CACHE_TTL` (not just disk-hydrated).
pub fn is_installed_apps_cache_fresh() -> bool {
    APPS_CACHE
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|st| {
                !st.from_disk_cache
                    && !st.apps.is_empty()
                    && st
                        .scanned_at
                        .map(|ts| ts.elapsed() < CACHE_TTL)
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Returns `true` while a background application index scan is actively running.
pub fn is_apps_scan_in_progress() -> bool {
    SCAN_IN_PROGRESS.load(Ordering::SeqCst)
}

fn spawn_single_flight_scan() {
    if SCAN_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("glass-apps-scan".into())
        .spawn(|| {
            struct ScanGuard;
            impl Drop for ScanGuard {
                fn drop(&mut self) {
                    SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
                    notify_waiters();
                }
            }
            let _guard = ScanGuard;
            // SAFETY: Lowers priority of this dedicated background indexing worker so UI frames
            // and interactive shell work stay responsive.
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            let _com = ComApartmentGuard::ensure_sta();
            let _ = run_phased_scan(true);
        });
    if spawned.is_err() {
        SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

/// Registers a UI window (`hwnd_raw`, `msg_id`) to be notified when the single-flight scan finishes
/// (or publishes Phase 1 results), launching a scan if none is currently running and cache is stale.
pub fn request_apps_scan_notify(hwnd_raw: isize, msg_id: u32, alive: Arc<AtomicBool>) {
    ensure_disk_cache_hydrated();
    if hwnd_raw != 0 {
        if let Ok(mut guard) = SCAN_WAITERS.lock() {
            guard.retain(|w| w.alive.load(Ordering::Relaxed));
            guard.push(ScanWaiter {
                hwnd_raw,
                msg_id,
                alive,
            });
        }
    }
    if !is_installed_apps_cache_fresh() {
        spawn_single_flight_scan();
    } else if !SCAN_IN_PROGRESS.load(Ordering::SeqCst) {
        notify_waiters();
    }
}

/// Scans installed apps safely on a background worker thread (initializing STA COM for Shell APIs).
pub fn scan_installed_apps_bg() -> Vec<InstalledApp> {
    let _com = ComApartmentGuard::ensure_sta();
    scan_installed_apps()
}

/// Silently pre-warms the application index (hydrating disk cache + background scan) at startup
/// so Spotlight and Launchpad open instantaneously with all installed programs.
pub fn prewarm_installed_apps_async() {
    std::thread::Builder::new()
        .name("glass-apps-prewarm".into())
        .spawn(|| {
            ensure_disk_cache_hydrated();
            if !is_installed_apps_cache_fresh() {
                spawn_single_flight_scan();
            }
        })
        .ok();
}

/// Scans Start Menu, Desktop, `shell:AppsFolder`, Registry `App Paths` / `Uninstall`,
/// and primary GUI app folders (cached in memory & persisted to disk).
pub fn scan_installed_apps() -> Vec<InstalledApp> {
    if is_installed_apps_cache_fresh() {
        if let Ok(guard) = APPS_CACHE.lock() {
            if let Some(st) = guard.as_ref() {
                return st.apps.clone();
            }
        }
    }
    let _com = ComApartmentGuard::ensure_sta();
    run_phased_scan(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_app_is_listed_by_its_id_and_not_by_its_package_file() {
        let mut c = AppCollector::new();
        let file = r"C:\Program Files\WindowsApps\Contoso.App_1.0_x64__123\app\App.exe";
        c.add_app("App".into(), file.into(), Some(file), None);
        c.add_app(
            "App".into(),
            r"shell:AppsFolder\Contoso.App_123!App".into(),
            None,
            None,
        );
        let alias = r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\wt.exe";
        c.add_app("Terminal".into(), alias.into(), Some(alias), None);
        let apps = c.snapshot_sorted();
        let paths: Vec<&str> = apps.iter().map(|a| a.launch_path.as_str()).collect();
        assert_eq!(paths, [r"shell:AppsFolder\Contoso.App_123!App", alias]);
    }

    #[test]
    fn disk_cache_roundtrip_escapes_special_chars() {
        let apps = vec![
            InstalledApp {
                name: "Test\tApp".to_string(),
                launch_path: r"C:\Apps\Test\app.exe".to_string(),
                icon_path: Some(r"C:\Apps\Test\icon.ico,0".to_string()),
            },
            InstalledApp {
                name: "Store App".to_string(),
                launch_path: r"shell:AppsFolder\Contoso.App_123!App".to_string(),
                icon_path: None,
            },
        ];
        let encoded = serialize_disk_cache(&apps);
        let decoded = parse_disk_cache(&encoded).expect("valid disk cache should parse");
        assert_eq!(decoded, apps);
        assert!(parse_disk_cache("invalid header\nfoo\tbar").is_none());
    }

    #[test]
    fn clean_command_path_parses_quotes_and_icon_indices() {
        assert_eq!(
            clean_command_path(r#""C:\Program Files\qBittorrent\qbittorrent.exe",0"#),
            Some((
                r"C:\Program Files\qBittorrent\qbittorrent.exe".to_string(),
                Some(r"C:\Program Files\qBittorrent\qbittorrent.exe,0".to_string())
            ))
        );
        assert_eq!(
            clean_command_path(r"C:\Games\game.ico,-101"),
            Some((
                r"C:\Games\game.ico".to_string(),
                Some(r"C:\Games\game.ico,-101".to_string())
            ))
        );
        assert_eq!(
            clean_command_path(r#""C:\App\foo.exe" --arg"#),
            Some((r"C:\App\foo.exe".to_string(), None))
        );
    }

    #[test]
    fn app_collector_deduplicates_by_target_and_name() {
        let mut c = AppCollector::new();
        c.add_app(
            "Word".to_string(),
            r"C:\StartMenu\Word.lnk".to_string(),
            Some(r"C:\Program Files\Office\WINWORD.EXE"),
            None,
        );
        // Same resolved target from App Paths must not duplicate
        c.add_app(
            "Microsoft Word".to_string(),
            r"C:\Program Files\Office\WINWORD.EXE".to_string(),
            Some(r"C:\Program Files\Office\WINWORD.EXE"),
            None,
        );
        // Same display name must not duplicate
        c.add_app(
            "word".to_string(),
            r"C:\Other\Word.exe".to_string(),
            Some(r"C:\Other\Word.exe"),
            None,
        );
        assert_eq!(c.apps.len(), 1);
    }

    #[test]
    fn search_forgives_one_typo_and_knows_initials() {
        for query in ["chrmoe", "chrom", "chrime", "chrme", "chroome"] {
            assert!(fuzzy_app_score("Google Chrome", query).is_some(), "{query}");
        }
        assert!(fuzzy_app_score("Visual Studio Code", "vsc") > Some(500));
        assert!(fuzzy_app_score("Google Chrome", "zzzz").is_none());
        assert!(fuzzy_app_score("Steam", "xy").is_none());
    }

    #[test]
    fn clutter_and_helper_filters_distinguish_apps_from_uninstallers() {
        assert!(is_clutter_name("uninstall myapp"));
        assert!(is_clutter_name("видалити програму"));
        assert!(!is_clutter_name("get help"));
        assert!(!is_clutter_name("revo uninstaller pro"));
        assert!(is_clutter_name("uninstall revo uninstaller pro"));
        let remover = is_remover_shortcut;
        assert!(!remover("uninstall tool", r"c:\ut\uninstalltool.exe", ""));
        assert!(remover("uninstall tool", r"c:\ut\unins000.exe", ""));
        assert!(remover("uninstall app", r"c:\a\uninstall app.exe", ""));
        assert!(remover("remove app", r"c:\w\msiexec.exe", "/x{guid}"));
        assert!(remover("uninstall app", r"c:\a\app.exe", "--uninstall"));
        assert!(!remover(
            "revo uninstaller pro",
            r"c:\r\revouninpro.exe",
            ""
        ));
        assert!(!is_clutter_name("epic games launcher"));

        assert!(is_helper_exe_stem("unins000"));
        assert!(is_helper_exe_stem("crashpad_handler"));
        assert!(is_helper_exe_stem("launcher"));
        assert!(!is_helper_exe_stem("epicgameslauncher"));
        assert!(!is_helper_exe_stem("qbittorrent"));
    }

    #[test]
    fn pe_subsystem_detects_gui_and_non_pe() {
        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        if notepad.exists() {
            assert!(is_windows_gui_exe(notepad));
        }
        let cmd = Path::new(r"C:\Windows\System32\cmd.exe");
        if cmd.exists() {
            assert!(!is_windows_gui_exe(cmd));
        }
        assert!(!is_windows_gui_exe(Path::new(r"C:\NonExistent\nope.exe")));
    }

    #[test]
    fn parses_unaligned_lang_code_pages_and_utf16_strings_safely() {
        // Put 2 LangCodePage entries at an odd offset (unaligned).
        let mut trans_raw = vec![0xFFu8];
        trans_raw.extend_from_slice(&0x0409u16.to_ne_bytes());
        trans_raw.extend_from_slice(&0x04B0u16.to_ne_bytes());
        trans_raw.extend_from_slice(&0x0419u16.to_ne_bytes());
        trans_raw.extend_from_slice(&0x04E3u16.to_ne_bytes());
        trans_raw.push(0x99); // trailing partial byte
        assert_eq!(
            parse_lang_code_pages(&trans_raw[1..]),
            vec!["040904b0".to_string(), "041904e3".to_string()]
        );

        // Put UTF-16 string at an odd offset (unaligned) with NUL and trailing garbage.
        let mut utf16_raw = vec![0xEEu8];
        for ch in "GlassShell".encode_utf16().chain(std::iter::once(0u16)) {
            utf16_raw.extend_from_slice(&ch.to_ne_bytes());
        }
        utf16_raw.extend_from_slice(&[0x41, 0x00, 0xFF]);
        assert_eq!(read_unaligned_utf16_bytes(&utf16_raw[1..]), "GlassShell");

        // Non-NUL-terminated odd-length buffer must stop cleanly at slice bounds.
        let mut no_nul = vec![0xCCu8];
        for ch in "OK".encode_utf16() {
            no_nul.extend_from_slice(&ch.to_ne_bytes());
        }
        no_nul.push(0x77);
        assert_eq!(read_unaligned_utf16_bytes(&no_nul[1..]), "OK");
    }

    #[test]
    fn desktop_shortcut_scan_does_not_recurse_into_subdirectories() {
        let base = std::env::temp_dir().join(format!(
            "glassshell_apps_scan_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let nested = base.join("project").join("target");
        fs::create_dir_all(&nested).expect("create nested dirs");
        let top_url = base.join("TopApp.url");
        let nested_url = nested.join("NestedApp.url");
        fs::write(
            &top_url,
            "[InternetShortcut]\r\nURL=https://example.com\r\n",
        )
        .expect("write top url");
        fs::write(
            &nested_url,
            "[InternetShortcut]\r\nURL=https://example.com\r\n",
        )
        .expect("write nested url");

        let mut desktop_collector = AppCollector::new();
        let mut desktop_idx = ShortcutIdentityIndex::default();
        scan_shortcut_dir_recursive(
            &base,
            0,
            0,
            true,
            false,
            &mut desktop_collector,
            &mut desktop_idx,
        );
        let desktop_names: Vec<&str> = desktop_collector
            .apps
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert!(desktop_names.contains(&"TopApp"));
        assert!(!desktop_names.contains(&"NestedApp"));

        let mut start_collector = AppCollector::new();
        let mut start_idx = ShortcutIdentityIndex::default();
        scan_shortcut_dir_recursive(
            &base,
            0,
            4,
            false,
            true,
            &mut start_collector,
            &mut start_idx,
        );
        let start_names: Vec<&str> = start_collector
            .apps
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert!(start_names.contains(&"TopApp"));
        assert!(start_names.contains(&"NestedApp"));

        let _ = fs::remove_dir_all(&base);
    }
}
