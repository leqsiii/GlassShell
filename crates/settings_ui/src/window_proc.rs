//! The window procedure of Settings and its delayed actions.

use super::*;

pub(super) fn execute_deferred_action(def: DeferredAction, owner_hwnd: HWND) {
    match def {
        DeferredAction::ExportBackupZip(cfg) => {
            let default_name = format!("GlassShell-v{APP_VERSION}-backup.zip");
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                &default_name,
                &dialog_title("backup.export_zip"),
            ) {
                let msg = match create_backup_zip(&cfg, &dest, "user-export") {
                    Ok(()) => format!("{}", dest.display()),
                    Err(e) => e.to_string(),
                };
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = msg;
                            st.refresh_backups();
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ImportBackupFile => {
            if let Some(src) =
                pick_import_backup_path(owner_hwnd, &dialog_title("backup.import_zip"))
            {
                restore_from(&src);
            }
        }
        DeferredAction::RestoreLocalBackupModal(src) => restore_from(&src),
        DeferredAction::DeleteLocalBackup(path) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            let Some((theme, lang)) = snap else {
                return;
            };
            if !glass_gfx::show_macos_confirm_dialog(&glass_gfx::ConfirmDialogOptions {
                title: lang.t("common.delete"),
                message: &path.display().to_string(),
                confirm_label: lang.t("common.delete"),
                cancel_label: lang.t("common.cancel"),
                danger: true,
                icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                rtl: lang.is_rtl(),
                theme: &theme,
            }) {
                return;
            }
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.status_msg = match delete_local_backup(&st.config, &path) {
                            Ok(()) => lang.t("set.backup_deleted").into(),
                            Err(e) => e,
                        };
                        st.refresh_backups();
                        st.render();
                    }
                }
            });
        }
        DeferredAction::OpenColorEditor => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    let ac = s.config.theme.accent_color;
                    Some((
                        [
                            (ac[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (ac[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (ac[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        ],
                        s.config.theme.custom_recent_accents.clone(),
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((initial_rgb, recent, theme, lang)) = snap {
                let res = show_color_editor_popover(ColorEditorOptions {
                    initial_rgb,
                    recent: &recent,
                    theme: &theme,
                    lang,
                    anchor_screen_px: None,
                    title: lang.t("wp.open_color_editor"),
                    cancel_label: lang.t("common.cancel"),
                    apply_label: lang.t("common.apply"),
                });
                if let Some(picked) = res {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.theme.accent_color = [
                                    picked.rgb[0] as f32 / 255.0,
                                    picked.rgb[1] as f32 / 255.0,
                                    picked.rgb[2] as f32 / 255.0,
                                    1.0,
                                ];
                                st.config.theme.custom_recent_accents = picked.recent;
                                st.on_draft_mutated();
                                st.status_msg =
                                    format!("{}: {}", lang.t("app_cfg.accent_color"), picked.hex);
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::OpenWallpaperSolidColorEditor => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.wallpaper.solid_color,
                        s.config.theme.custom_recent_accents.clone(),
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((initial_rgb, recent, theme, lang)) = snap {
                let res = show_color_editor_popover(ColorEditorOptions {
                    initial_rgb,
                    recent: &recent,
                    theme: &theme,
                    lang,
                    anchor_screen_px: None,
                    title: lang.t("wp.solid_color"),
                    cancel_label: lang.t("common.cancel"),
                    apply_label: lang.t("common.done"),
                });
                if let Some(picked) = res {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.wallpaper.solid_color = picked.rgb;
                                st.config.wallpaper.mode = WallpaperMode::SolidColor;
                                st.config.theme.custom_recent_accents = picked.recent;
                                st.on_draft_mutated();
                                st.status_msg =
                                    format!("{} {}", lang.t("wp.solid_color"), picked.hex);
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ExtractWallpaperAccentNow(path) => {
            if let Some((rgb, analysis)) = extract_accent_from_wallpaper_file(&path) {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.config.theme.accent_color = [
                                rgb[0] as f32 / 255.0,
                                rgb[1] as f32 / 255.0,
                                rgb[2] as f32 / 255.0,
                                1.0,
                            ];
                            st.config.theme.push_recent_accent(rgb);
                            st.wp
                                .thumb_analysis
                                .insert(path.to_string_lossy().to_string(), analysis);
                            st.on_draft_mutated();
                            st.status_msg =
                                format!("Accent #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ImportWallpaperImages => {
            let picked = pick_wallpaper_images(owner_hwnd, &dialog_title("wp.import_images"));
            if !picked.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.spawn_wallpaper_import(picked);
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ChooseSlideshowFolder => {
            if let Some(folder) =
                pick_wallpaper_folder(owner_hwnd, &dialog_title("wp.choose_folder"))
            {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.config.wallpaper.slideshow_folder =
                                folder.to_string_lossy().to_string();
                            st.on_draft_mutated();
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::AddSlideshowFolder => {
            if let Some(folder) =
                pick_wallpaper_folder(owner_hwnd, &dialog_title("wp.choose_folder"))
            {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let s = folder.to_string_lossy().to_string();
                            if !st
                                .config
                                .wallpaper
                                .slideshow_extra_folders
                                .iter()
                                .any(|f| f.eq_ignore_ascii_case(&s))
                            {
                                st.config.wallpaper.slideshow_extra_folders.push(s);
                                st.config.wallpaper.validate_and_clamp();
                                st.on_draft_mutated();
                            }
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::WallpaperContextMenu {
            path,
            source,
            screen_x,
            screen_y,
        } => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                        s.wp.monitors.clone(),
                        s.config.general.confirm_destructive_actions,
                    ))
                })
            });
            let Some((theme, lang, monitors, confirm_rm)) = snap else {
                return;
            };
            enum MenuAct {
                SetAll,
                SetMon(String),
                SetDay,
                SetNight,
                ExtractAccent,
                ShowFolder,
                Remove,
            }
            let mut entries: Vec<PopoverEntry> = Vec::new();
            let mut actions: Vec<MenuAct> = Vec::new();
            let push_act = |entries: &mut Vec<PopoverEntry>,
                            actions: &mut Vec<MenuAct>,
                            label: String,
                            danger: bool,
                            act: MenuAct| {
                let id = actions.len();
                entries.push(PopoverEntry::action(id, label, None, false, danger));
                actions.push(act);
            };
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_all").to_string(),
                false,
                MenuAct::SetAll,
            );
            if monitors.len() > 1 {
                for m in &monitors {
                    push_act(
                        &mut entries,
                        &mut actions,
                        format!(
                            "{} {}",
                            lang.t("wp.ctx_set_monitor"),
                            tabs::wallpaper_monitor_name(m, lang)
                        ),
                        false,
                        MenuAct::SetMon(m.device_id.clone()),
                    );
                }
            }
            entries.push(PopoverEntry::Separator);
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_day").to_string(),
                false,
                MenuAct::SetDay,
            );
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_night").to_string(),
                false,
                MenuAct::SetNight,
            );
            entries.push(PopoverEntry::Separator);
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_extract_accent").to_string(),
                false,
                MenuAct::ExtractAccent,
            );
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_show_folder").to_string(),
                false,
                MenuAct::ShowFolder,
            );
            if source == WallpaperSource::CustomImport {
                entries.push(PopoverEntry::Separator);
                push_act(
                    &mut entries,
                    &mut actions,
                    lang.t("wp.ctx_remove").to_string(),
                    true,
                    MenuAct::Remove,
                );
            }
            if let Some(chosen) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::AboveDock,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                if let Some(act) = actions.into_iter().nth(chosen) {
                    match act {
                        MenuAct::SetAll => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.wp.selected_path = path.to_string_lossy().to_string();
                                        st.spawn_wallpaper_apply(path, None);
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetMon(mon_id) => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.wp.selected_path = path.to_string_lossy().to_string();
                                        st.spawn_wallpaper_apply(path, Some(mon_id));
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetDay => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.config.wallpaper.day_wallpaper =
                                            path.to_string_lossy().to_string();
                                        st.on_draft_mutated();
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetNight => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.config.wallpaper.night_wallpaper =
                                            path.to_string_lossy().to_string();
                                        st.on_draft_mutated();
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::ExtractAccent => {
                            execute_deferred_action(
                                DeferredAction::ExtractWallpaperAccentNow(path),
                                owner_hwnd,
                            );
                        }
                        MenuAct::ShowFolder => {
                            reveal_file_in_explorer(&path);
                        }
                        MenuAct::Remove => {
                            let proceed = if confirm_rm {
                                glass_gfx::show_macos_confirm_dialog(
                                    &glass_gfx::ConfirmDialogOptions {
                                        title: lang.t("wp.ctx_remove"),
                                        message: &path.display().to_string(),
                                        confirm_label: lang.t("wp.ctx_remove"),
                                        cancel_label: lang.t("common.cancel"),
                                        danger: true,
                                        icon: glass_gfx::ConfirmDialogIcon::AppRestart,
                                        rtl: lang.is_rtl(),
                                        theme: &theme,
                                    },
                                )
                            } else {
                                true
                            };
                            if proceed {
                                let res = remove_custom_wallpaper(&path);
                                SET_ST.with(|c| {
                                    if let Ok(mut g) = c.try_borrow_mut() {
                                        if let Some(st) = g.as_mut() {
                                            match res {
                                                Ok(()) => st.refresh_wallpaper_tab(),
                                                Err(e) => st.status_msg = e,
                                            }
                                            st.render();
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
            }
        }
        DeferredAction::ResetSectionConfirm(tab) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((theme, lang)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("settings.reset_section_confirm"),
                    message: tab.label(lang),
                    confirm_label: lang.t("common.reset_defaults"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppRestart,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                reset_section_to_defaults(
                                    &mut st.config,
                                    &mut st.topbar_modules,
                                    tab,
                                );
                                st.on_draft_mutated();
                                st.status_msg = lang.t("settings.section_reset").into();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::SendTestNotification => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((s.config.clone(), detect_os_lang(&s.config.general.language)))
                })
            });
            if let Some((cfg, lang)) = snap {
                let item = glass_win_shell::trigger_portable_test_notification(
                    lang.t("notif.test_title"),
                    lang.t("notif.test_body"),
                );
                let handler = TEST_NOTIF_HANDLER.lock().ok().and_then(|g| *g);
                if let Some(cb) = handler {
                    cb(&item, &cfg, lang);
                }
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = lang.t("notif.test_btn").to_string();
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::RunFirstRunSetup => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|s| {
                        (
                            s.config.theme.clone(),
                            s.config.general.language.clone(),
                            glass_core::FirstRunPresetSelection::from_config(
                                &s.config,
                                s.autostart_enabled,
                            ),
                        )
                    })
                })
            });
            if let Some((theme, lang_code, current)) = snap {
                let input = glass_win_shell::detect_device_preset_input();
                let lang = detect_os_lang(&lang_code);
                if let Some(chosen) =
                    show_first_run_setup(&theme, lang, &Default::default(), &current)
                {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                glass_core::apply_first_run_preset(
                                    &mut st.config,
                                    &mut st.topbar_modules,
                                    &chosen,
                                    &input,
                                );
                                st.autostart_enabled = chosen.autostart;
                                st.on_draft_mutated();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::DeleteSpaceConfirmed(id) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|s| {
                        let name = s
                            .spaces_store
                            .spaces
                            .iter()
                            .find(|sp| sp.id == id)
                            .map(|sp| sp.name.clone())
                            .unwrap_or_else(|| format!("Space {id}"));
                        (
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                            name,
                        )
                    })
                })
            });
            if let Some((theme, lang, name)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("common.delete"),
                    message: &name,
                    confirm_label: lang.t("common.delete"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                if st.spaces_store.remove_space(id) {
                                    st.save_spaces(None);
                                    st.render();
                                }
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::OpenChoices { anchor, items } => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    let lang = detect_os_lang(&s.config.general.language);
                    Some((s.dpi, s.config.theme.clone(), lang.is_rtl()))
                })
            });
            let Some((dpi, theme, rtl)) = snap else {
                return;
            };
            let scale = (dpi / 96.0).max(1.0);
            let mut pt = POINT {
                x: ((anchor.left + anchor.right) * 0.5 * scale).round() as i32,
                y: (anchor.bottom * scale).round() as i32,
            };
            // SAFETY: `pt` is a valid point in the client area of the live settings window.
            if !unsafe { ClientToScreen(owner_hwnd, &mut pt) }.as_bool() {
                glass_core::logging::log_msg(
                    LogLevel::Warn,
                    "settings",
                    "The list has no place on screen",
                );
                return;
            }
            let entries = items
                .iter()
                .enumerate()
                .map(|(id, (label, on, _))| PopoverEntry::Item {
                    id,
                    label: format!("{}  {label}", if *on { "\u{2713}" } else { "   " }),
                    danger: false,
                })
                .collect();
            let picked = show_glass_popover_themed_rtl(
                pt.x,
                pt.y,
                PopoverAnchor::BelowTopBar,
                &theme,
                rtl,
                entries,
            );
            let Some((_, _, action)) = picked.and_then(|i| items.into_iter().nth(i)) else {
                return;
            };
            let next = SET_ST.with(|c| {
                let mut guard = c.try_borrow_mut().ok()?;
                let st = guard.as_mut()?;
                let next = st.dispatch_action(action);
                st.render();
                next
            });
            if let Some(next) = next {
                execute_deferred_action(next, owner_hwnd);
            }
        }
        DeferredAction::ClearClipboardHistoryConfirmed => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|s| {
                        (
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                        )
                    })
                })
            });
            if let Some((theme, lang)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("spot.cmd_clear_clipboard"),
                    message: lang.t("pt_cfg.clear_clipboard_desc"),
                    confirm_label: lang.t("common.delete"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    let _ = clear_clipboard_history();
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.refresh_footprint();
                                st.status_msg = lang.t("pt_cfg.clear_clipboard_done").into();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ShowWhatsNewPopup => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .map(|s| (s.config.theme.clone(), s.config.general.language.clone()))
                })
            });
            if let Some((theme, lang_code)) = snap {
                let lang = detect_os_lang(&lang_code);
                let jump = show_whats_new_modal(&theme, lang);
                if let Some(tab) = jump {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.dispatch_action(ControlAction::SelectTab(tab));
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ExportDiagnostics(cfg) => {
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                "GlassShell-diagnostics.zip",
                &dialog_title("priv.export_diag"),
            ) {
                let specs = get_system_specs();
                let specs_txt = format!(
                    "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
                    specs.os_name,
                    specs.os_build,
                    specs.processor,
                    specs.memory,
                    specs.graphics.join("; ")
                );
                let res = export_diagnostics_zip(&cfg, &specs_txt, is_autostart_enabled(), &dest);
                let theme_lang = SET_ST.with(|c| {
                    c.try_borrow().ok().and_then(|g| {
                        let s = g.as_ref()?;
                        Some((
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                        ))
                    })
                });
                if res.is_ok() {
                    let path_str = dest.display().to_string();
                    if let Some((theme, lang)) = theme_lang {
                        if sheets::show_diagnostics_summary_sheet(&theme, lang, &path_str) {
                            reveal_file_in_explorer(&dest);
                        }
                    } else {
                        reveal_file_in_explorer(&dest);
                    }
                }
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = match res {
                                Ok(()) => format!("{}", dest.display()),
                                Err(e) => e.to_string(),
                            };
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ExportManifest(manifest) => {
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                "GlassShell-manifest.toml",
                &dialog_title("fp.export_manifest"),
            ) {
                let toml_dest = dest.with_extension("toml");
                let res = export_manifest_to_path(&manifest, &toml_dest);
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = match res {
                                Ok(()) => format!("{}", toml_dest.display()),
                                Err(e) => e.to_string(),
                            };
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ResetDefaults => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            let Some((theme, lang)) = snap else {
                return;
            };
            if let Some(create_bak) = sheets::show_reset_all_sheet(&theme, lang) {
                let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            let next = AppConfig::reset_defaults();
                            // Without the copy the user asked for, nothing is reset.
                            let copied = if create_bak {
                                create_auto_backup(&st.config, "pre-reset").map(|_| ())
                            } else {
                                Ok(())
                            };
                            match copied.and_then(|()| next.save_transaction()) {
                                Ok(()) => {
                                    // The edits of Windows settings were never applied.
                                    let prev = st.draft_mgr.discard();
                                    st.restore_snapshot(&prev);
                                    st.config = next;
                                    live = Some(st.sync_committed_from_current());
                                    st.status_msg = lang.t("set.reset_done").into();
                                }
                                Err(e) => {
                                    st.status_msg = format!("{}: {e}", lang.t("set.apply_failed"));
                                }
                            }
                            st.refresh_backups();
                            st.render();
                        }
                    }
                });
                if let Some((applied_cfg, diff)) = live {
                    notify_apply_cb(&applied_cfg, &diff);
                }
            }
        }
        // Windows removes the package. The shell asks before it closes and opens the list of apps.
        DeferredAction::CleanUninstall if glass_win_shell::package::is_packaged() => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.uninstall_requested = true;
                        st.closed = true;
                    }
                }
            });
        }
        DeferredAction::CleanUninstall => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            let Some((theme, lang)) = snap else {
                return;
            };
            if sheets::show_clean_uninstall_sheet(&theme, lang).is_some() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.uninstall_requested = true;
                            st.closed = true;
                        }
                    }
                });
            }
        }
        DeferredAction::NotifyLive(cfg, diff) => {
            notify_apply_cb(&cfg, &diff);
        }
    }
}

pub(super) fn handle_settings_lbuttonup_safe(x: i32, y: i32) {
    let mut deferred: Option<(DeferredAction, HWND)> = None;

    SET_ST.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                let had_pressed = st.pressed_pos.take().is_some();
                if st.dragging_scrollbar.take().is_some() {
                    st.render();
                    return;
                }
                if let Some((kind, _, _)) = st.dragging_slider.take() {
                    commit_slider_side_effects(st, kind);
                    st.render();
                    return;
                }
                if let Some((from_idx, cur_y)) = st.dragging_module.take() {
                    if !st.module_row_rects.is_empty() && from_idx < st.topbar_modules.modules.len()
                    {
                        let mut target_idx = st.module_row_rects[0].0;
                        for (row_idx, r) in &st.module_row_rects {
                            if cur_y > (r.top + r.bottom) * 0.5 {
                                target_idx = if from_idx < *row_idx {
                                    *row_idx
                                } else {
                                    (*row_idx + 1)
                                        .min(st.topbar_modules.modules.len().saturating_sub(1))
                                };
                            }
                        }
                        if target_idx != from_idx {
                            st.topbar_modules.move_module(from_idx, target_idx);
                            self_select_module(st, target_idx);
                        }
                    }
                    st.render();
                    return;
                }
                let xd = x as f32 * 96.0 / st.dpi;
                let yd = y as f32 * 96.0 / st.dpi;
                let owner = st.hwnd;
                if let Some(def) = st.handle_click(xd, yd) {
                    deferred = Some((def, owner));
                } else if had_pressed {
                    st.render();
                }
            }
        }
    });

    // Release mouse capture strictly after `SET_ST` has consumed drag/pressed state and dropped
    // its RefCell borrow so synchronous `WM_CAPTURECHANGED` cannot cancel the click or drag.
    unsafe {
        let _ = ReleaseCapture();
    }

    if let Some((def, owner_hwnd)) = deferred {
        execute_deferred_action(def, owner_hwnd);
    }
}

pub(super) fn self_select_module(st: &mut SettingsState, target_idx: usize) {
    st.selected_module_idx = Some(target_idx);
    st.sync_legacy_topbar_flags_from_modules();
}

pub(super) unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        settings_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn settings_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "settings") {
                            st.wp.evict_bitmaps();
                            if st.tab == SettingsTab::Wallpaper {
                                st.spawn_wallpaper_decode_worker();
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut drag_window = false;
            let mut capture_pointer = false;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        let drag_mod =
                            if st.tab == SettingsTab::TopBar && st.search_query.trim().is_empty() {
                                st.module_row_rects
                                    .iter()
                                    .find(|(_, r)| {
                                        let x_ok = if rtl {
                                            xd > r.left + 284.0 && xd <= r.right
                                        } else {
                                            xd >= r.left && xd < r.right - 284.0
                                        };
                                        x_ok && yd >= r.top && yd <= r.bottom
                                    })
                                    .map(|(idx, _)| *idx)
                            } else {
                                None
                            };

                        if let Some(sb_r) = st.scrollbar_rect {
                            if xd >= sb_r.left - 4.0
                                && xd <= sb_r.right + 4.0
                                && yd >= sb_r.top
                                && yd <= sb_r.bottom
                            {
                                st.dragging_scrollbar = Some((yd, st.scroll_y));
                                capture_pointer = true;
                                return;
                            }
                        }

                        if let Some(sl) = st.sliders.iter().find(|s| {
                            xd >= s.hit_rect.left
                                && xd <= s.hit_rect.right
                                && yd >= s.hit_rect.top
                                && yd <= s.hit_rect.bottom
                        }) {
                            let (kind, left, right) = (sl.kind, sl.track_left, sl.track_right);
                            st.commit_usable_width_edit();
                            st.dragging_slider = Some((kind, left, right));
                            capture_pointer = true;
                            st.update_slider_from_x(kind, left, right, xd, rtl);
                        } else if let Some(idx) = drag_mod {
                            st.selected_module_idx = Some(idx);
                            st.dragging_module = Some((idx, yd));
                            capture_pointer = true;
                            st.render();
                        } else if yd < 42.0 {
                            let on_tl = xd >= st.tl_group_rect.left
                                && xd <= st.tl_group_rect.right
                                && yd >= st.tl_group_rect.top
                                && yd <= st.tl_group_rect.bottom;
                            let hit_hdr_ctrl = st.controls.iter().any(|c| {
                                xd >= c.rect.left
                                    && xd <= c.rect.right
                                    && yd >= c.rect.top
                                    && yd <= c.rect.bottom
                            });
                            if !on_tl && !hit_hdr_ctrl {
                                drag_window = true;
                            } else {
                                st.pressed_pos = Some((xd, yd));
                                st.render();
                            }
                        } else {
                            let hit_ctrl = st.controls.iter().any(|c| {
                                xd >= c.rect.left
                                    && xd <= c.rect.right
                                    && yd >= c.rect.top
                                    && yd <= c.rect.bottom
                            });
                            if hit_ctrl {
                                st.pressed_pos = Some((xd, yd));
                                st.render();
                            }
                        }
                    }
                }
            });
            if capture_pointer {
                let _ = SetCapture(hwnd);
            } else if drag_window {
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                );
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking_mouse = true;
                        }
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        if let Some((start_y, start_scroll)) = st.dragging_scrollbar {
                            let visible_h = (st.h - 12.0 - view_top(st)).max(1.0);
                            let thumb_h =
                                st.scrollbar_rect.map(|r| r.bottom - r.top).unwrap_or(36.0);
                            let track_span = (visible_h - thumb_h).max(1.0);
                            let dy = yd - start_y;
                            let next_scroll = (start_scroll + dy * (st.max_scroll / track_span))
                                .clamp(0.0, st.max_scroll);
                            if (next_scroll - st.scroll_y).abs() > 0.05 {
                                st.snap_scroll(next_scroll);
                                st.render();
                            }
                        } else if let Some((kind, left, right)) = st.dragging_slider {
                            st.update_slider_from_x(kind, left, right, xd, rtl);
                        } else if let Some((from_idx, prev_yd)) = st.dragging_module {
                            st.hover_pos = Some((xd, yd));
                            if (yd - prev_yd).abs() >= 1.0 {
                                st.dragging_module = Some((from_idx, yd));
                                st.render();
                            }
                        } else {
                            st.hover_pos = Some((xd, yd));
                            let next_hover = st.hit_test_hover(xd, yd);
                            // Over a control the glint follows the pointer, so its moves redraw too.
                            let glint_moved = matches!(next_hover, HoverTarget::Control(_))
                                && st.config.theme.chromatic_edge != ChromaticEdgeMode::Off
                                && st.motion_tokens().enabled
                                && st
                                    .surface
                                    .pointer()
                                    .is_none_or(|p| (p.x - xd).abs().max((p.y - yd).abs()) >= 2.0);
                            // The Dock preview magnifies under the pointer; leaving it settles once.
                            let over_dock_preview = |x: f32, y: f32| {
                                st.tab == SettingsTab::Dock
                                    && st.search_query.is_empty()
                                    && x > side_w(st.config.theme.text_scale)
                                    && y > tabs::CONTENT_TOP
                                    && y < view_top(st)
                            };
                            let preview_moved = over_dock_preview(xd, yd)
                                || st
                                    .surface
                                    .pointer()
                                    .is_some_and(|p| over_dock_preview(p.x, p.y));
                            if next_hover != st.hovered_target || glint_moved || preview_moved {
                                st.hovered_target = next_hover;
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        let had_pointer = st.hover_pos.take().is_some();
                        let had_pressed = st.pressed_pos.take().is_some();
                        if had_pointer && st.tab == SettingsTab::Dock
                            || st.hovered_target != HoverTarget::None
                            || had_pressed
                        {
                            st.hovered_target = HoverTarget::None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            handle_settings_lbuttonup_safe(x, y);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.dragging_scrollbar = None;
                        let had_pressed = st.pressed_pos.take().is_some();
                        if let Some((kind, _, _)) = st.dragging_slider.take() {
                            commit_slider_side_effects(st, kind);
                        }
                        if st.dragging_module.take().is_some() || had_pressed {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let ctx_def = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let st = g.as_ref()?;
                    if st.tab != SettingsTab::Wallpaper || !st.search_query.trim().is_empty() {
                        return None;
                    }
                    let xd = x as f32 * 96.0 / st.dpi;
                    let yd = y as f32 * 96.0 / st.dpi;
                    let hits = st.wp.thumb_hit_rects.try_borrow().ok()?;
                    let (_, path, source) = hits.iter().find(|(r, _, _)| {
                        xd >= r.left && xd <= r.right && yd >= r.top && yd <= r.bottom
                    })?;
                    let mut pt = POINT { x, y };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    Some(DeferredAction::WallpaperContextMenu {
                        path: path.clone(),
                        source: *source,
                        screen_x: pt.x,
                        screen_y: pt.y,
                    })
                })
            });
            if let Some(def) = ctx_def {
                execute_deferred_action(def, hwnd);
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let mut files: Vec<std::path::PathBuf> = Vec::new();
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                if copied > 0 {
                    files.push(std::path::PathBuf::from(String::from_utf16_lossy(
                        &buf[..copied as usize],
                    )));
                }
            }
            DragFinish(hdrop);
            if !files.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab == SettingsTab::Wallpaper {
                                st.spawn_wallpaper_import(files);
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        let in_sidebar = st
                            .hover_pos
                            .map(|(hx, _)| {
                                let side = side_w(st.config.theme.text_scale);
                                if rtl {
                                    hx >= st.w - side
                                } else {
                                    hx <= side
                                }
                            })
                            .unwrap_or(false);
                        if in_sidebar && st.sidebar_max_scroll > 0.0 {
                            let base = if st.sidebar_scroll_spring.is_settled() {
                                st.sidebar_scroll_y
                            } else {
                                st.sidebar_scroll_spring.target
                            };
                            st.set_sidebar_scroll_target(base - delta as f32 * 0.45);
                            st.render();
                        } else if st.max_scroll > 0.0 {
                            let base = if st.scroll_spring.is_settled() {
                                st.scroll_y
                            } else {
                                st.scroll_spring.target
                            };
                            st.set_scroll_target(base - delta as f32 * 0.55);
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32);
            if let Some(ch) = ch {
                if !ch.is_control() {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                if st.draft_mgr.close_confirm_open {
                                    return;
                                }
                                if st.usable_width_edit.is_some() {
                                    if ch.is_ascii_digit() {
                                        if let Some(buf) = st.usable_width_edit.as_mut() {
                                            if buf.len() < 5 && !(buf.is_empty() && ch == '0') {
                                                buf.push(ch);
                                            }
                                        }
                                        st.render();
                                    }
                                    return;
                                }
                                if ch == ' '
                                    && !st.search_focused
                                    && ((st.kb_nav && st.focus_idx.is_some())
                                        || (st.tab == SettingsTab::TopBar
                                            && st.search_query.is_empty()
                                            && st.selected_module_idx.is_some()))
                                {
                                    return;
                                }
                                if st.search_query.chars().count() < 48 {
                                    st.search_focused = true;
                                    st.search_query.push(ch);
                                    st.search_selected_idx = 0;
                                    st.highlighted_setting = None;
                                    st.scroll_y = 0.0;
                                    st.render();
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl_held = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let alt_held = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;

            let mut deferred: Option<(DeferredAction, HWND)> = None;

            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    let Some(st) = guard.as_mut() else { return };
                    let lang = detect_os_lang(&st.config.general.language);
                    // Leaving the field or saving takes the typed number along.
                    if vk == VK_TAB.0 || (ctrl_held && vk == VK_S.0) {
                        st.commit_usable_width_edit();
                    }
                    if st.usable_width_edit.is_some() {
                        if vk == VK_RETURN.0 {
                            st.commit_usable_width_edit();
                            st.render();
                        } else if vk == VK_ESCAPE.0 {
                            st.usable_width_edit = None;
                            st.render();
                        } else if vk == VK_BACK.0 {
                            if let Some(buf) = st.usable_width_edit.as_mut() {
                                buf.pop();
                            }
                            st.render();
                        }
                        return;
                    }

                    if ctrl_held && vk == VK_F.0 && !st.draft_mgr.close_confirm_open {
                        st.search_focused = true;
                        st.kb_nav = false;
                        st.highlighted_setting = None;
                        st.render();
                        return;
                    }

                    if ctrl_held && vk == VK_S.0 {
                        let snap = st.current_snapshot();
                        if st.draft_mgr.is_dirty(&snap)
                            && st.draft_mgr.apply_state != ApplyBarState::Applying
                        {
                            st.start_async_apply();
                        }
                        return;
                    }

                    if ctrl_held
                        && vk == VK_Z.0
                        && !st.search_focused
                        && st.search_query.is_empty()
                        && st.draft_mgr.apply_state != ApplyBarState::Applying
                    {
                        let snap = st.current_snapshot();
                        if st.draft_mgr.is_dirty(&snap) {
                            let prev = st.draft_mgr.discard();
                            st.restore_snapshot(&prev);
                            st.status_msg = lang.t("set.changes_discarded").into();
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_ESCAPE.0 {
                        if st.draft_mgr.close_confirm_open {
                            let _ = st.dispatch_action(ControlAction::CancelClose);
                            st.render();
                        } else if st.draft_mgr.review_open {
                            st.draft_mgr.review_open = false;
                            st.render();
                        } else if !st.search_query.is_empty() {
                            st.search_query.clear();
                            st.search_selected_idx = 0;
                            st.scroll_y = 0.0;
                            st.render();
                        } else if st.lang_dropdown_open {
                            st.lang_dropdown_open = false;
                            st.render();
                        } else if st.search_focused {
                            st.search_focused = false;
                            st.render();
                        } else if st.kb_nav {
                            st.kb_nav = false;
                            st.focus_idx = None;
                            st.render();
                        } else {
                            st.request_close();
                            if !st.closed {
                                st.render();
                            }
                        }
                        return;
                    }

                    if vk == VK_BACK.0 {
                        if !st.search_query.is_empty() {
                            st.search_query.pop();
                            st.search_selected_idx = 0;
                            st.scroll_y = 0.0;
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_TAB.0 {
                        if !st.focus_targets.is_empty() {
                            st.search_focused = false;
                            st.kb_nav = true;
                            let len = st.focus_targets.len();
                            let next = match st.focus_idx {
                                None => {
                                    if shift_held {
                                        len - 1
                                    } else {
                                        0
                                    }
                                }
                                Some(cur) => {
                                    if shift_held {
                                        if cur == 0 {
                                            len - 1
                                        } else {
                                            cur - 1
                                        }
                                    } else {
                                        (cur + 1) % len
                                    }
                                }
                            };
                            st.focus_idx = Some(next);
                            if let Some(target) = st.focus_targets.get(next).copied() {
                                let rect_opt = match target {
                                    FocusTarget::Control(ci) => st.controls.get(ci).map(|c| c.rect),
                                    FocusTarget::Slider(si) => {
                                        st.sliders.get(si).map(|s| s.hit_rect)
                                    }
                                };
                                if let Some(r) = rect_opt {
                                    let snap = st.current_snapshot();
                                    let bottom_pad = if st.draft_mgr.is_dirty(&snap)
                                        || st.draft_mgr.apply_state != ApplyBarState::UpToDate
                                    {
                                        CONTENT_BOTTOM_PAD
                                    } else {
                                        18.0
                                    };
                                    let view_bottom = st.h - bottom_pad;
                                    let side = side_w(st.config.theme.text_scale);
                                    let in_content = if lang.is_rtl() {
                                        r.right < st.w - side
                                    } else {
                                        r.left > side
                                    };
                                    if in_content && st.max_scroll > 0.0 {
                                        if r.bottom > view_bottom - 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                + (r.bottom - (view_bottom - 24.0)))
                                                .clamp(0.0, st.max_scroll);
                                        } else if r.top < view_top(st) + 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                - ((view_top(st) + 24.0) - r.top))
                                                .clamp(0.0, st.max_scroll);
                                        }
                                    }
                                }
                            }
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_RETURN.0 && !st.search_query.trim().is_empty() {
                        let matches = st.cached_search_matches(lang);
                        if !matches.is_empty() {
                            let idx = st.search_selected_idx.min(matches.len() - 1);
                            let m = &matches[idx];
                            if let Some(def) = st.dispatch_action(ControlAction::JumpToSetting(
                                m.entry.tab,
                                m.entry.id,
                            )) {
                                deferred = Some((def, st.hwnd));
                            }
                        }
                        return;
                    }

                    if (vk == VK_RETURN.0 || vk == VK_SPACE.0) && st.kb_nav {
                        if let Some(FocusTarget::Control(ci)) = st.focused_target() {
                            if let Some(ctrl) = st.controls.get(ci) {
                                let act = ctrl.action.clone();
                                if let Some(def) = st.dispatch_action(act) {
                                    deferred = Some((def, st.hwnd));
                                }
                                return;
                            }
                        }
                    }

                    if (vk == VK_LEFT.0 || vk == VK_RIGHT.0) && st.kb_nav {
                        if let Some(FocusTarget::Slider(si)) = st.focused_target() {
                            if let Some(sl) = st.sliders.get(si).copied() {
                                let (min, max) = sl.kind.effective_range(&st.config);
                                let cur = sl.kind.read(&st.config, &st.battery);
                                let step = ((max - min) * 0.05).max(0.05);
                                let rtl = lang.is_rtl();
                                let dir = if (vk == VK_RIGHT.0) ^ rtl { 1.0 } else { -1.0 };
                                let next_val = (cur + dir * step).clamp(min, max);
                                sl.kind.write(&mut st.config, &mut st.battery, next_val);
                                commit_slider_side_effects(st, sl.kind);
                                st.render();
                                return;
                            }
                        }
                    }

                    if vk == VK_PRIOR.0 || vk == VK_NEXT.0 || vk == VK_HOME.0 || vk == VK_END.0 {
                        if st.max_scroll > 0.0 {
                            let snap = st.current_snapshot();
                            let bottom_pad = if st.draft_mgr.is_dirty(&snap)
                                || st.draft_mgr.apply_state != ApplyBarState::UpToDate
                            {
                                CONTENT_BOTTOM_PAD
                            } else {
                                18.0
                            };
                            let page = (st.h - bottom_pad - view_top(st) - 40.0).max(80.0);
                            let base = if st.scroll_spring.is_settled() {
                                st.scroll_y
                            } else {
                                st.scroll_spring.target
                            };
                            let target = match vk {
                                x if x == VK_PRIOR.0 => (base - page).max(0.0),
                                x if x == VK_NEXT.0 => (base + page).min(st.max_scroll),
                                x if x == VK_HOME.0 => 0.0,
                                _ => st.max_scroll,
                            };
                            st.set_scroll_target(target);
                            st.render();
                        }
                        return;
                    }

                    if matches!(vk, x if x == VK_UP.0 || x == VK_DOWN.0 || x == VK_SPACE.0) {
                        if !st.search_query.trim().is_empty() && (vk == VK_UP.0 || vk == VK_DOWN.0)
                        {
                            let matches = st.cached_search_matches(lang);
                            if !matches.is_empty() {
                                if vk == VK_UP.0 {
                                    st.search_selected_idx =
                                        st.search_selected_idx.saturating_sub(1);
                                } else {
                                    st.search_selected_idx =
                                        (st.search_selected_idx + 1).min(matches.len() - 1);
                                }
                                st.render();
                            }
                            return;
                        }

                        if st.tab == SettingsTab::TopBar
                            && st.search_query.trim().is_empty()
                            && st.selected_module_idx.is_some()
                        {
                            let len = st.topbar_modules.modules.len();
                            if len == 0 {
                                return;
                            }
                            if vk == VK_UP.0 {
                                let idx = st.selected_module_idx.unwrap_or(0);
                                if alt_held && idx > 0 {
                                    st.topbar_modules.move_module(idx, idx - 1);
                                    st.selected_module_idx = Some(idx - 1);
                                    st.sync_legacy_topbar_flags_from_modules();
                                } else {
                                    st.selected_module_idx = Some(idx.saturating_sub(1));
                                }
                                st.render();
                                return;
                            } else if vk == VK_DOWN.0 {
                                let idx = st.selected_module_idx.unwrap_or(0);
                                if alt_held && idx + 1 < len {
                                    st.topbar_modules.move_module(idx, idx + 1);
                                    st.selected_module_idx = Some(idx + 1);
                                    st.sync_legacy_topbar_flags_from_modules();
                                } else {
                                    st.selected_module_idx = Some((idx + 1).min(len - 1));
                                }
                                st.render();
                                return;
                            } else if vk == VK_SPACE.0 {
                                if let Some(idx) = st.selected_module_idx {
                                    if let Some(m) = st.topbar_modules.modules.get_mut(idx) {
                                        m.mode = m.mode.cycle();
                                        st.sync_legacy_topbar_flags_from_modules();
                                        st.render();
                                    }
                                }
                                return;
                            }
                        }

                        if alt_held && (vk == VK_UP.0 || vk == VK_DOWN.0) {
                            let cur_i = SettingsTab::ALL
                                .iter()
                                .position(|&t| t == st.tab)
                                .unwrap_or(0);
                            let next_i = if vk == VK_UP.0 {
                                cur_i.saturating_sub(1)
                            } else {
                                (cur_i + 1).min(SettingsTab::ALL.len() - 1)
                            };
                            let next_tab = SettingsTab::ALL[next_i];
                            let _ = st.dispatch_action(ControlAction::SelectTab(next_tab));
                            return;
                        }

                        if (vk == VK_UP.0 || vk == VK_DOWN.0) && st.max_scroll > 0.0 {
                            let step = 48.0;
                            st.scroll_y = if vk == VK_UP.0 {
                                (st.scroll_y - step).max(0.0)
                            } else {
                                (st.scroll_y + step).min(st.max_scroll)
                            };
                            st.render();
                        }
                    }
                }
            });

            if let Some((def, owner_hwnd)) = deferred {
                execute_deferred_action(def, owner_hwnd);
            }
            LRESULT(0)
        }
        WM_APP_UPD_CHECK_DONE => {
            let entry = UPD_CHECK_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            set_cached_update_check(Some(res.clone()));
                            match &res {
                                UpdateCheckResult::UpdateAvailable(rel) => {
                                    st.latest_release = Some(rel.clone());
                                    if st.motion_tokens().enabled {
                                        st.upd_card_enter_spring.snap(0.0);
                                        st.upd_card_enter_spring.set_target(1.0);
                                    } else {
                                        st.upd_card_enter_spring.snap(1.0);
                                    }
                                }
                                UpdateCheckResult::Skipped(rel) => {
                                    st.latest_release = Some(rel.clone());
                                }
                                UpdateCheckResult::UpToDate { .. }
                                | UpdateCheckResult::Disabled => {
                                    st.latest_release = None;
                                }
                                UpdateCheckResult::OfflineOrError(_) => {}
                            }
                            st.update_status = UpdateUiStatus::Result(res);
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_UPD_PROGRESS => {
            let entry = UPD_PROGRESS_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, (downloaded, total))) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            if total > 0 {
                                let frac = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                                if st.motion_tokens().enabled {
                                    st.upd_progress_spring.set_target(frac);
                                } else {
                                    st.upd_progress_spring.snap(frac);
                                }
                            }
                            st.update_status = UpdateUiStatus::Downloading { downloaded, total };
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_UPD_STAGE_DONE => {
            let entry = UPD_STAGE_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            let lang = detect_os_lang(&st.config.general.language);
                            match res {
                                Ok(staged) => {
                                    st.upd_progress_spring.snap(1.0);
                                    if st.motion_tokens().enabled {
                                        st.upd_card_enter_spring.snap(0.0);
                                        st.upd_card_enter_spring.set_target(1.0);
                                    } else {
                                        st.upd_card_enter_spring.snap(1.0);
                                    }
                                    st.staged_install = Some(staged.clone());
                                    st.update_status = UpdateUiStatus::ReadyToInstall(staged);
                                    st.status_msg = lang.t("upd.ready").into();
                                }
                                Err(e) => {
                                    st.update_status = UpdateUiStatus::Error(e.clone());
                                    st.status_msg = e;
                                }
                            }
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_APPLY_DONE => {
            let entry = APPLY_RESULT_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res, accent)) = entry {
                let mut live_notify: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            let lang = detect_os_lang(&st.config.general.language);
                            if let (Some(rgb), None) = (accent, &res.error) {
                                set_accent(&mut st.config.theme, rgb);
                            }
                            if res.diff.wallpaper {
                                st.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                                st.wp.current_os = get_current_windows_wallpaper();
                            }
                            let snap = st.current_snapshot();
                            let applied_cfg = res.applied_snapshot.config.clone();
                            let applied_diff = res.diff;
                            let autostart_changed = res.autostart_changed;
                            let desktop_ctx_changed = res.desktop_ctx_changed;
                            let ok = st.draft_mgr.finish_apply(&snap, res, lang);
                            if applied_diff.privacy {
                                set_log_level(if applied_cfg.privacy.diagnostic_mode {
                                    LogLevel::Debug
                                } else {
                                    applied_cfg.privacy.log_level
                                });
                            }
                            if autostart_changed || desktop_ctx_changed {
                                st.manifest = collect_system_footprint_full(
                                    st.draft_mgr.committed.system.autostart_enabled,
                                    glass_win_shell::has_app_registry_key(),
                                    st.draft_mgr.committed.system.desktop_context_menu_enabled,
                                    None,
                                );
                            }
                            if applied_diff.any() {
                                live_notify = Some((applied_cfg, applied_diff));
                            }
                            let close_after_apply = st.draft_mgr.take_close_after_apply();
                            if apply_done_closes_now(st.forced_close, ok, close_after_apply) {
                                st.closed = true;
                            } else {
                                st.stay();
                                st.render();
                            }
                        }
                    }
                });
                if let Some((cfg, diff)) = live_notify {
                    notify_apply_cb(&cfg, &diff);
                }
                for change in OUTSIDE_CHANGES.with(|q| q.take()) {
                    apply_outside_change(&*change);
                }
            }
            LRESULT(0)
        }
        WM_APP_BATTERY_REPORT_DONE => {
            let entry = BATTERY_REPORT_MAILBOX
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            if let Some((msg_gen, report)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            st.battery_report_busy = false;
                            let lang = detect_os_lang(&st.config.general.language);
                            st.status_msg = match report {
                                Some(p) => format!("{}", p.display()),
                                None => lang.t("set.power_failed").into(),
                            };
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WP_THUMB_READY => {
            let batch: Vec<WpThumbDecoded> = WP_THUMB_MAILBOX
                .lock()
                .ok()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !batch.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab != SettingsTab::Wallpaper {
                                return;
                            }
                            let mut dirty = false;
                            for item in batch {
                                st.wp.pending_thumbs.remove(&item.path);
                                if item.tab_gen != st.wp.tab_gen {
                                    continue;
                                }
                                if let Ok(bmp) = st.surface.create_icon_bitmap(
                                    item.width,
                                    item.height,
                                    &item.bgra,
                                ) {
                                    st.wp
                                        .thumb_analysis
                                        .insert(item.path.clone(), item.analysis);
                                    st.wp.thumbs.insert(item.path, bmp);
                                    dirty = true;
                                }
                            }
                            if dirty {
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WP_HERO_READY => {
            let entry = WP_HERO_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(item) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab != SettingsTab::Wallpaper || item.tab_gen != st.wp.tab_gen {
                                return;
                            }
                            if let Ok(bmp) =
                                st.surface
                                    .create_icon_bitmap(item.width, item.height, &item.bgra)
                            {
                                st.wp
                                    .thumb_analysis
                                    .insert(item.path.clone(), item.analysis);
                                st.wp.hero_bitmap =
                                    Some((item.path, item.dim_pct, item.blur_pct, bmp));
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WP_APPLY_DONE => {
            let entry = WP_APPLY_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(done) = entry {
                let mut live_notify = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if done.session_gen != st.session_gen {
                                return;
                            }
                            st.wp.busy = false;
                            let lang = detect_os_lang(&st.config.general.language);
                            match done.result {
                                Ok(applied) => {
                                    let before = st.draft_mgr.committed.config.clone();
                                    let mut next = before.clone();
                                    applied.choice.record(&mut next.wallpaper);
                                    applied.choice.record(&mut st.config.wallpaper);
                                    if let Some(rgb) = applied.accent {
                                        set_accent(&mut next.theme, rgb);
                                        set_accent(&mut st.config.theme, rgb);
                                    }
                                    st.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                                    st.wp.current_os = get_current_windows_wallpaper();
                                    st.status_msg = match next.save() {
                                        Ok(()) => lang.t(done.done_key).into(),
                                        Err(e) => e,
                                    };
                                    let mut diff = before.diff(&next);
                                    diff.wallpaper = true;
                                    st.draft_mgr.committed.config = next.clone();
                                    st.on_draft_mutated();
                                    live_notify = Some((next, diff));
                                }
                                Err(e) => {
                                    st.status_msg = e;
                                }
                            }
                            st.render();
                        }
                    }
                });
                if let Some((cfg, diff)) = live_notify {
                    notify_apply_cb(&cfg, &diff);
                }
            }
            LRESULT(0)
        }
        WM_APP_WP_IMPORT_DONE => {
            let entry = WP_IMPORT_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(done) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if done.session_gen != st.session_gen {
                                return;
                            }
                            st.wp.busy = false;
                            if let Some(last) = done.last_path {
                                st.choose_wallpaper(&last);
                            }
                            if done.imported > 0 {
                                st.refresh_wallpaper_tab();
                                st.status_msg = detect_os_lang(&st.config.general.language)
                                    .t("set.imported_n")
                                    .replace("{n}", &done.imported.to_string());
                            } else if let Some(err) = done.error {
                                st.status_msg = err;
                            }
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                let work = glass_gfx::monitor_from_point(POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                })
                .work_rect;
                let r = fit_rect(r, work);
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            let w_px = (r.right - r.left).max(1);
                            let h_px = (r.bottom - r.top).max(1);
                            st.w = w_px as f32 * 96.0 / new_dpi;
                            st.h = h_px as f32 * 96.0 / new_dpi;
                            let _ = SetWindowPos(
                                hwnd,
                                HWND::default(),
                                r.left,
                                r.top,
                                w_px,
                                h_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            let _ = st.surface.resize(w_px as u32, h_px as u32, new_dpi);
                            st.font_cache.get_mut().1.clear();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) != 0;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.window_focused != active {
                            st.window_focused = active;
                            st.render();
                        }
                    }
                }
            });
            if !active {
                // Posted: the new foreground window is known only after this message.
                if let Err(e) = PostMessageW(hwnd, WM_APP_YIELD_TOPMOST, WPARAM(0), LPARAM(0)) {
                    glass_core::logging::log_msg(
                        glass_core::config::LogLevel::Warn,
                        "settings",
                        &format!("Failed to queue the z-order change: {e}"),
                    );
                }
            } else if glass_gfx::active_modal_hwnd() == hwnd.0 as isize {
                reclaim_topmost(hwnd.0 as isize);
            } else if !windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd).as_bool()
            {
                // Restored from the Dock. Posted: the focus cannot move inside this message.
                if let Err(e) = PostMessageW(hwnd, WM_APP_FOCUS_DIALOG, WPARAM(0), LPARAM(0)) {
                    glass_core::logging::log_msg(
                        glass_core::config::LogLevel::Warn,
                        "settings",
                        &format!("Failed to queue the focus change: {e}"),
                    );
                }
            }
            // Minimizing comes here too.
            glass_win_shell::notify_window_list_changed();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_FOCUS_DIALOG => {
            let dialog = glass_gfx::active_modal_hwnd();
            if dialog != 0 && dialog != hwnd.0 as isize {
                glass_win_shell::window_control::bring_to_front(HWND(dialog as *mut _));
            }
            LRESULT(0)
        }
        WM_APP_YIELD_TOPMOST => {
            yield_topmost_to_foreground(hwnd.0 as isize);
            LRESULT(0)
        }
        WM_CLOSE => {
            let (forced, applying) = SET_ST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().map(|st| {
                            (
                                st.forced_close,
                                st.draft_mgr.apply_state == ApplyBarState::Applying,
                            )
                        })
                    })
                    .unwrap_or((false, false))
            });
            if forced {
                // A forced close never cuts an apply short: its result must reach the live config.
                if forced_wm_close_closes_now(applying) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.closed = true;
                            }
                        }
                    });
                }
                LRESULT(0)
            } else {
                // Closed from the Dock or Alt+Tab under a dialog, whose loop would keep Settings open.
                if glass_gfx::active_modal_hwnd() != hwnd.0 as isize {
                    glass_gfx::dismiss_active_modal();
                }
                let asks = SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.request_close();
                            if !st.closed {
                                st.render();
                            }
                            return st.draft_mgr.close_confirm_open;
                        }
                    }
                    false
                });
                // Closed from the Dock while minimized or behind other windows: show the question.
                if asks {
                    restore_and_focus_window(hwnd.0 as isize);
                }
                LRESULT(0)
            }
        }
        WM_DESTROY => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            glass_win_shell::notify_window_list_changed();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Asks what to restore from `src` and restores it over the saved settings, not over the draft.
fn restore_from(src: &std::path::Path) {
    let snap = SET_ST.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            let s = g.as_ref()?;
            Some((
                s.config.theme.clone(),
                detect_os_lang(&s.config.general.language),
                s.restore_category,
            ))
        })
    });
    let Some((theme, lang, default_scope)) = snap else {
        return;
    };
    let ver = inspect_backup(src, None).map_or_else(|_| "?".into(), |p| p.manifest.app_version);
    let size_b = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let fname = src
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let Some(scope) =
        sheets::show_restore_backup_sheet(&theme, lang, &fname, &ver, size_b, default_scope)
    else {
        return;
    };
    let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
    let mut failed = None;
    SET_ST.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                // The apply thread writes the same files.
                if st.draft_mgr.apply_state == ApplyBarState::Applying {
                    st.status_msg = lang.t("set.applying_changes").into();
                    st.render();
                    return;
                }
                st.restore_category = scope;
                match restore_backup(&st.draft_mgr.committed.config, src, scope) {
                    Ok((saved, prev)) => {
                        live = Some(st.adopt_restored(saved, scope));
                        st.refresh_backups();
                        let lang = detect_os_lang(&st.config.general.language);
                        st.status_msg = format!(
                            "{} ({fname} v{})",
                            lang.t("set.backup_restored"),
                            prev.manifest.app_version
                        );
                    }
                    Err(e) => {
                        // The safety copy is there by now.
                        st.refresh_backups();
                        failed = Some(e);
                    }
                }
                st.render();
            }
        }
    });
    if let Some((applied_cfg, diff)) = live {
        notify_apply_cb(&applied_cfg, &diff);
    }
    // The status line shows unsaved edits instead of a message, so the error gets a dialog.
    if let Some(e) = failed {
        glass_core::logging::log_msg(LogLevel::Error, "settings", &format!("Restore failed: {e}"));
        if glass_gfx::show_macos_confirm_dialog(&glass_gfx::ConfirmDialogOptions {
            title: lang.t("set.save_failed"),
            message: &e,
            confirm_label: lang.t("common.retry"),
            cancel_label: lang.t("common.cancel"),
            danger: false,
            icon: glass_gfx::ConfirmDialogIcon::AppRestart,
            rtl: lang.is_rtl(),
            theme: &theme,
        }) {
            restore_from(src);
        }
    }
}
