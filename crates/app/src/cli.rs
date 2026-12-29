//! Command line: data folder, export, import, updates and uninstall.

use super::*;

pub(super) fn init_portable_paths_from_args(args: &[String]) {
    let env_dir = std::env::var("GLASSSHELL_DATA_DIR").ok();
    let _ = paths::init_paths(path_options_from_args(args, env_dir.as_deref()));
}

pub(super) fn path_options_from_args(args: &[String], env_dir: Option<&str>) -> PathInitOptions {
    let mut force_portable = false;
    let mut custom_data_dir = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--portable" => force_portable = true,
            "--data-dir" if i + 1 < args.len() => {
                custom_data_dir = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    if custom_data_dir.is_none() {
        if let Some(env_dir) = env_dir {
            if !env_dir.trim().is_empty() {
                custom_data_dir = Some(PathBuf::from(env_dir.trim()));
            }
        }
    }
    PathInitOptions {
        force_portable,
        custom_data_dir,
        allow_appdata_fallback: false,
        store_data_dir: glass_win_shell::package::packaged_data_root(),
    }
}

/// Storage flags the old shell passed to the update helper, to hand on to the updated shell.
/// What an uninstall could not remove, for a message. `None` when everything is gone.
pub(super) fn uninstall_leftovers(report: &CleanupReport, lang: UiLang) -> Option<String> {
    const SHOWN: usize = 6;
    if report.failures.is_empty() {
        return None;
    }
    let mut lines = vec![
        lang.t("app.uninstall_incomplete").to_string(),
        String::new(),
    ];
    lines.extend(report.failures.iter().take(SHOWN).cloned());
    if report.failures.len() > SHOWN {
        lines.push(format!("… +{}", report.failures.len() - SHOWN));
    }
    Some(lines.join("\n"))
}

pub(super) fn paths_storage_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--portable" => out.push(arg.clone()),
            "--data-dir" => {
                if let Some(dir) = it.next() {
                    out.extend([arg.clone(), dir.clone()]);
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn handle_cli_args(args: &[String]) -> (bool, Option<String>) {
    let mut post_update_ver: Option<String> = None;

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{APP_NAME} v{APP_VERSION}");
        return (true, None);
    }

    if args.iter().any(|a| a == "--check-portable") {
        let dirs = paths::ensure_portable_dirs();
        let p = paths::current_paths();
        let cfg = AppConfig::load_or_create();
        let manifest = collect_system_footprint_full(
            is_autostart_enabled(),
            glass_win_shell::has_app_registry_key(),
            glass_win_shell::is_desktop_context_menu_enabled(),
            None,
        );
        let saved = save_manifest(&manifest);
        println!("APP={APP_NAME} v{APP_VERSION}");
        println!("MODE={}", p.mode_label());
        println!("PORTABLE={}", p.is_portable());
        println!("MARKER_PRESENT={}", p.marker_present);
        println!("READONLY={}", p.portable_dir_readonly);
        println!("EXE_DIR={}", p.exe_dir.display());
        println!("DATA_DIR={}", p.data_dir.display());
        println!("CONFIG_PATH={}", AppConfig::config_path().display());
        println!("SCHEMA_VERSION={}", cfg.schema_version);
        println!("MANIFEST_ENTRIES={}", manifest.entries.len());
        if let Err(e) = dirs.and(saved.map(drop)) {
            eprintln!("Portable check failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--wait-pid" {
        if let Ok(pid) = args[2].parse::<u32>() {
            unsafe {
                if let Ok(hproc) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let _ = WaitForSingleObject(hproc, 4000);
                    let _ = CloseHandle(hproc);
                }
            }
        }
        return (false, None);
    }

    if args.len() >= 3 && args[1] == "--watchdog" {
        if let Ok(pid) = args[2].parse::<u32>() {
            run_watchdog_loop(pid);
        }
        return (true, None);
    }

    if args.len() >= 7 && args[1] == "--apply-update" {
        let pid = args[2].parse::<u32>().unwrap_or(0);
        let target_dir = Path::new(&args[3]);
        let staged_dir = Path::new(&args[4]);
        let rollback_dir = Path::new(&args[5]);
        let new_ver = &args[6];
        let value_of = |flag: &str| {
            let at = args[7..].iter().position(|a| a == flag)?;
            Some(args.get(8 + at).map_or("", String::as_str))
        };
        let expected_hash = value_of(UPDATE_HASH_ARG);
        let from_version = value_of(UPDATE_FROM_ARG);
        let relaunch = !args.iter().any(|a| a == "--no-restart");
        if let Err(e) = apply_staged_update_cli_with_options(
            pid,
            target_dir,
            staged_dir,
            rollback_dir,
            from_version,
            new_ver,
            expected_hash,
            relaunch,
            &paths_storage_args(&args[7..]),
        ) {
            log_msg(LogLevel::Error, "updater", &format!("Update failed: {e}"));
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--post-update" {
        post_update_ver = Some(args[2].clone());
    }

    if args.len() >= 2 && (args[1] == "--uninstall" || args[1] == "--uninstall-self") {
        unsafe {
            if let Ok(running) = FindWindowW(w!("GlassShellDock"), PCWSTR::null()) {
                if !running.0.is_null() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(running, Some(&mut pid));
                    let _ = PostMessageW(running, WM_CLOSE, WPARAM(0), LPARAM(0));
                    if pid != 0 && pid != std::process::id() {
                        if let Ok(hproc) =
                            OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid)
                        {
                            // Time to bring the taskbar back and save. The update waits as long.
                            if WaitForSingleObject(hproc, 12_000) != WAIT_OBJECT_0 {
                                let _ = TerminateProcess(hproc, 0);
                                let _ = WaitForSingleObject(hproc, 1000);
                            }
                            let _ = CloseHandle(hproc);
                        }
                    }
                }
            }
        }
        let delete_exe = args[1] == "--uninstall-self";
        // Read before the uninstall removes the config.
        let lang = detect_os_lang(&AppConfig::load_or_create().general.language);
        let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let title_w = to_wide(lang.t("app.clean_uninstall_title"));
        let report = clean_uninstall(delete_exe);
        let left = uninstall_leftovers(&report, lang);
        let msg_w = to_wide(left.as_deref().unwrap_or(lang.t("app.uninstalled_msg")));
        let icon = if left.is_some() {
            MB_ICONWARNING
        } else {
            MB_ICONINFORMATION
        };
        unsafe {
            MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | icon,
            );
        }
        if left.is_some() {
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--export" {
        let cfg = AppConfig::load_or_create();
        let dest = Path::new(&args[2]);
        let res = if dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            create_backup_zip(&cfg, dest, "cli-export")
        } else {
            cfg.export_to_path(dest)
        };
        if let Err(e) = res {
            eprintln!("Export failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--import" {
        let src = Path::new(&args[2]);
        let cur = AppConfig::load_or_create();
        if let Err(e) = restore_backup(&cur, src, BackupCategory::All) {
            eprintln!("Import failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--diagnostics" {
        let cfg = AppConfig::load_or_create();
        let specs = get_system_specs();
        let specs_txt = format!(
            "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
            specs.os_name,
            specs.os_build,
            specs.processor,
            specs.memory,
            specs.graphics.join("; ")
        );
        if let Err(e) = export_diagnostics_zip(
            &cfg,
            &specs_txt,
            is_autostart_enabled(),
            Path::new(&args[2]),
        ) {
            eprintln!("Diagnostics export failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    (false, post_update_ver)
}

pub(super) fn export_diagnostics_interactive(cfg: &AppConfig, owner: HWND) {
    let lang = detect_os_lang(&cfg.general.language);
    let title = lang.t("spot.cmd_diagnostics").to_string();
    if let Some(dest) = pick_export_zip_path(owner, "GlassShell-diagnostics.zip", &title) {
        let cfg_clone = cfg.clone();
        std::thread::spawn(move || {
            let specs = get_system_specs();
            let specs_txt = format!(
                "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
                specs.os_name,
                specs.os_build,
                specs.processor,
                specs.memory,
                specs.graphics.join("; ")
            );
            match export_diagnostics_zip(&cfg_clone, &specs_txt, is_autostart_enabled(), &dest) {
                Ok(()) => {
                    reveal_file_in_explorer(&dest);
                    queue_bg_toast(lang.t("sheet.diag_title").into());
                }
                Err(e) => log_msg(LogLevel::Error, "diagnostics", &e),
            }
        });
    }
}
