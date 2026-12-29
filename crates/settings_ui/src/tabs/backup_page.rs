//! Backup, restore and the footprint of the shell.

use super::*;

pub(super) fn render_backup_restore(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let _ = p.note_setting_y("bak.export_import", *y);
    let _ = p.note_setting_y("bak.create_now", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("bak.create_now"),
                ControlAction::CreateQuickBackup,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("backup.export_zip"),
                ControlAction::ExportBackupZip,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("backup.import_zip"),
                ControlAction::ImportBackupFile,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("set.sec_backup_files"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let mut g_bak = InsetGroup::begin(p, *y, toggle_row_h(p.tokens) + slider_row_h(p.tokens));
    group_toggle_row(
        &mut g_bak,
        p,
        y,
        "bak.auto_update",
        p.lang.t("bak.auto_before_update"),
        p.lang.t("bak.auto_before_update_desc"),
        cfg.backup.auto_backup_before_update,
        ControlAction::ToggleAutoBackupBeforeUpdate,
        controls,
    );
    group_slider_row(
        &mut g_bak,
        p,
        y,
        "bak.retention",
        p.lang.t("bak.retention"),
        p.lang.t("bak.retention_desc"),
        SliderKind::BackupRetention,
        cfg,
        bat,
        sliders,
    );
    g_bak.end(p, y);

    button_row(
        p,
        y,
        &[(
            p.lang.t("bak.open_folder"),
            ControlAction::OpenBackupsDir,
            ButtonVariant::Secondary,
        )],
        controls,
    );

    section_heading(p, y, p.lang.t("bak.available"));
    if p.st.local_backups.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + 92.0,
        };
        if p.is_visible(empty_r) {
            draw_inset_group(&p.st.surface, empty_r, p.tokens, 1.0);
            draw_empty_state(
                &p.st.surface,
                empty_r,
                p.lang.t("bak.none"),
                Some(p.lang.t("bak.none_desc")),
                p.tokens,
                1.0,
                p.rtl,
            );
        }
        *y += 98.0;
    } else {
        let items: Vec<_> = p.st.local_backups.iter().take(8).cloned().collect();
        let row_h = backup_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut list_grp = InsetGroup::begin(p, *y, row_h * items.len() as f32);
        for b in items {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            list_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let hovered = p.is_hovered(row);
                list_grp.draw_row_highlight(p, row, hovered, false, false);

                let btn_h = 28.0_f32;
                let btn_y = row.top + (row_h - btn_h) * 0.5;
                let del_w = button_w(p, p.lang.t("common.delete")).max(76.0);
                let rst_w = button_w(p, p.lang.t("common.restore")).max(82.0);
                let gap = 6.0_f32;
                let (text_r, rst_r, del_r) = if p.rtl {
                    let dr = D2D_RECT_F {
                        left: row.left + pad,
                        top: btn_y,
                        right: row.left + pad + del_w,
                        bottom: btn_y + btn_h,
                    };
                    let rr = D2D_RECT_F {
                        left: dr.right + gap,
                        top: btn_y,
                        right: dr.right + gap + rst_w,
                        bottom: btn_y + btn_h,
                    };
                    let tr = D2D_RECT_F {
                        left: rr.right + 12.0,
                        top: row.top + 6.0,
                        right: row.right - pad,
                        bottom: row.bottom - 6.0,
                    };
                    (tr, rr, dr)
                } else {
                    let dr = D2D_RECT_F {
                        left: row.right - pad - del_w,
                        top: btn_y,
                        right: row.right - pad,
                        bottom: btn_y + btn_h,
                    };
                    let rr = D2D_RECT_F {
                        left: dr.left - gap - rst_w,
                        top: btn_y,
                        right: dr.left - gap,
                        bottom: btn_y + btn_h,
                    };
                    let tr = D2D_RECT_F {
                        left: row.left + pad,
                        top: row.top + 6.0,
                        right: rr.left - 12.0,
                        bottom: row.bottom - 6.0,
                    };
                    (tr, rr, dr)
                };

                let mid_y = (text_r.top + text_r.bottom) * 0.5;
                draw_text_line(
                    p.st,
                    &b.file_name,
                    p.tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        bottom: mid_y + 1.0,
                        ..text_r
                    },
                    p.tokens.text,
                );
                let status_lbl = if b.valid {
                    p.lang.t("set.crc_ok")
                } else {
                    p.lang.t("set.corrupted")
                };
                let sub = format!(
                    "v{} · {:.1} KB · {}",
                    b.app_version,
                    b.size_bytes as f64 / 1024.0,
                    status_lbl
                );
                p.st.surface.draw_tabular_line(
                    &sub,
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        top: mid_y,
                        ..text_r
                    },
                    p.tokens.text_secondary,
                );

                draw_button(
                    &p.st.surface,
                    rst_r,
                    p.lang.t("common.restore"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(rst_r),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if rst_r.bottom > p.view_top && rst_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(rst_r),
                        action: ControlAction::RestoreLocalBackup(b.path.clone()),
                        focusable: true,
                    });
                }
                draw_button(
                    &p.st.surface,
                    del_r,
                    p.lang.t("common.delete"),
                    ButtonVariant::Danger,
                    ControlState {
                        hovered: p.is_hovered(del_r),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if del_r.bottom > p.view_top && del_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(del_r),
                        action: ControlAction::DeleteLocalBackup(b.path),
                        focusable: true,
                    });
                }
            }
            *y += row_h;
        }
        list_grp.end(p, y);
    }
}

pub(super) fn measure_label_w(p: &PageCtx, text: &str) -> f32 {
    p.st.cached_font(
        p.tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        p.rtl,
    )
    .map(|fmt| p.st.surface.measure_text_width(text, &fmt))
    .unwrap_or_else(|| text.chars().count() as f32 * 7.2)
}

/// Width of a `draw_button` that shows its whole label.
pub(super) fn button_w(p: &PageCtx, label: &str) -> f32 {
    (measure_label_w(p, label) + 26.0).ceil()
}

pub(super) fn measure_badge_w(p: &PageCtx, text: &str) -> f32 {
    let text_w =
        p.st.cached_font(
            p.tokens.typography.badge,
            FontWeight::SemiBold,
            TextAlign::Center,
            p.rtl,
        )
        .map(|fmt| p.st.surface.measure_text_width(text, &fmt))
        .unwrap_or_else(|| text.chars().count() as f32 * 6.4);
    (text_w + 14.0).clamp(40.0, 140.0)
}

pub(super) fn render_footprint_cleanup(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    y: &mut f32,
) {
    render_privacy(p, controls, y);

    // The list opens by itself when it holds old files to move or remove.
    let legacy = |e: &FootprintEntry| e.ownership == OwnershipStatus::DetectedLegacy;
    let open = p.st.footprint_open || p.st.manifest.entries.iter().any(legacy);
    p.note_setting_y("fp.manifest", *y);
    section_heading(p, y, p.lang.t("fp.files_title"));
    let title = format!("{} {}", p.st.manifest.entries.len(), p.lang.t("fp.tracked"));
    let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens));
    let action = ControlAction::ToggleFootprintList;
    group_disclosure_row(&mut g, p, y, &title, open, action, controls);
    g.end(p, y);

    let entries = p.st.manifest.entries.clone();
    if open && !entries.is_empty() {
        let row_h = footprint_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut fp_grp = InsetGroup::begin(p, *y, row_h * entries.len() as f32);

        for entry in entries {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            fp_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                // Single right-aligned status/size pill (no redundant [Owned]/[Required] clutter)
                let (pill_lbl, pill_tone) = footprint_status_pill(&entry, p.lang);
                let is_autostart_active =
                    p.st.autostart_enabled && entry.location.contains(r"\Run\GlassShell");
                let is_legacy_appdata = entry.ownership == OwnershipStatus::DetectedLegacy
                    && (entry.name.contains("Legacy %APPDATA%")
                        || entry.location.contains(r"AppData\Roaming\GlassShell"));
                let badge_w = measure_badge_w(p, &pill_lbl);
                let rm_w = if is_legacy_appdata {
                    button_w(p, p.lang.t("sheet.legacy_migrate_btn")).max(138.0)
                } else {
                    button_w(p, p.lang.t("fp.remove_autostart")).max(118.0)
                };
                let badge_h = 18.0_f32;
                let badge_top = *y + 8.0;
                let title_top = *y + 7.0;
                let title_bot = *y + 27.0;

                let title_r = if p.rtl {
                    let br = D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: badge_top,
                        right: p.cx0 + pad + badge_w,
                        bottom: badge_top + badge_h,
                    };
                    draw_semantic_badge(&p.st.surface, br, &pill_lbl, pill_tone, p.tokens);
                    let mut left_x = br.right + 6.0;
                    if is_autostart_active || is_legacy_appdata {
                        let btn_lbl = if is_legacy_appdata {
                            p.lang.t("sheet.legacy_migrate_btn")
                        } else {
                            p.lang.t("fp.remove_autostart")
                        };
                        let btn_act = if is_legacy_appdata {
                            ControlAction::MigrateLegacyAppData
                        } else {
                            ControlAction::RemoveAutostartIntegration
                        };
                        let rm_r = D2D_RECT_F {
                            left: left_x,
                            top: *y + 5.0,
                            right: left_x + rm_w,
                            bottom: *y + 29.0,
                        };
                        draw_button(
                            &p.st.surface,
                            rm_r,
                            btn_lbl,
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: p.is_hovered(rm_r),
                                pressed: p.is_pressed(rm_r),
                                ..ControlState::normal()
                            },
                            p.tokens,
                            1.0,
                            p.rtl,
                        );
                        if rm_r.bottom > p.view_top && rm_r.top < p.view_bottom {
                            controls.push(HitControl {
                                rect: p.clip(rm_r),
                                action: btn_act,
                                focusable: true,
                            });
                        }
                        left_x = rm_r.right + 8.0;
                    }
                    D2D_RECT_F {
                        left: left_x,
                        top: title_top,
                        right: p.cx1 - pad,
                        bottom: title_bot,
                    }
                } else {
                    let br = D2D_RECT_F {
                        left: p.cx1 - pad - badge_w,
                        top: badge_top,
                        right: p.cx1 - pad,
                        bottom: badge_top + badge_h,
                    };
                    draw_semantic_badge(&p.st.surface, br, &pill_lbl, pill_tone, p.tokens);
                    let mut right_x = br.left - 8.0;
                    if is_autostart_active || is_legacy_appdata {
                        let btn_lbl = if is_legacy_appdata {
                            p.lang.t("sheet.legacy_migrate_btn")
                        } else {
                            p.lang.t("fp.remove_autostart")
                        };
                        let btn_act = if is_legacy_appdata {
                            ControlAction::MigrateLegacyAppData
                        } else {
                            ControlAction::RemoveAutostartIntegration
                        };
                        let rm_r = D2D_RECT_F {
                            left: right_x - rm_w,
                            top: *y + 5.0,
                            right: right_x,
                            bottom: *y + 29.0,
                        };
                        draw_button(
                            &p.st.surface,
                            rm_r,
                            btn_lbl,
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: p.is_hovered(rm_r),
                                pressed: p.is_pressed(rm_r),
                                ..ControlState::normal()
                            },
                            p.tokens,
                            1.0,
                            p.rtl,
                        );
                        if rm_r.bottom > p.view_top && rm_r.top < p.view_bottom {
                            controls.push(HitControl {
                                rect: p.clip(rm_r),
                                action: btn_act,
                                focusable: true,
                            });
                        }
                        right_x = rm_r.left - 8.0;
                    }
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: title_top,
                        right: right_x.max(p.cx0 + pad + 40.0),
                        bottom: title_bot,
                    }
                };

                draw_text_line(
                    p.st,
                    &entry.name,
                    p.tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    p.rtl,
                    title_r,
                    p.tokens.text,
                );
                // Muted monospace file/registry path
                draw_mono_line(
                    p.st,
                    &entry.location,
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    false,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + 28.0,
                        right: p.cx1 - pad,
                        bottom: *y + 44.0,
                    },
                    p.tokens.text_secondary,
                );
                // Purpose subtitle
                draw_text_line(
                    p.st,
                    glass_core::footprint::purpose_key(&entry.purpose)
                        .map_or(entry.purpose.as_str(), |key| p.lang.t(key)),
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + 44.0,
                        right: p.cx1 - pad,
                        bottom: *y + row_h - 4.0,
                    },
                    p.tokens.text_secondary,
                );
            }
            *y += row_h;
        }
        fp_grp.end(p, y);
    }

    button_row(
        p,
        y,
        &[(
            p.lang.t("fp.export_manifest"),
            ControlAction::ExportManifest,
            ButtonVariant::Secondary,
        )],
        controls,
    );

    let _ = p.note_setting_y("fp.cleanup", *y);
    section_heading(p, y, p.lang.t("fp.safe_cleanup"));
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("fp.clear_cache"),
                ControlAction::ClearCache,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("fp.clear_logs"),
                ControlAction::ClearLogs,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("fp.clear_updates"),
                ControlAction::ClearUpdates,
                ButtonVariant::Secondary,
            ),
        ][..if p.st.store_package { 2 } else { 3 }],
        controls,
    );
    let _ = p.note_setting_y("fp.uninstall", *y);
    button_row(
        p,
        y,
        &[(
            p.lang.t("cleanup.uninstall_btn"),
            ControlAction::CleanUninstall,
            ButtonVariant::Danger,
        )],
        controls,
    );
}
