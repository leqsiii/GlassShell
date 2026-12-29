//! Updates and what is new.

use super::*;

pub(super) fn render_own_updates(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let status_title = match &p.st.update_status {
        UpdateUiStatus::Idle => format!("{APP_NAME} {APP_VERSION}"),
        UpdateUiStatus::Checking => p.lang.t("upd.checking").to_string(),
        UpdateUiStatus::Result(UpdateCheckResult::UpToDate { current, latest }) => {
            glass_core::updater::format_up_to_date_status(
                p.lang.t("upd.up_to_date"),
                p.lang.t("upd.newer_than_latest_fmt"),
                current,
                latest.as_deref(),
            )
        }
        UpdateUiStatus::Result(UpdateCheckResult::UpdateAvailable(rel)) => {
            format!(
                "{}: v{} ({})",
                p.lang.t("upd.available"),
                rel.version,
                if rel.prerelease {
                    p.lang.t("set.beta_channel")
                } else {
                    p.lang.t("set.stable_channel")
                }
            )
        }
        UpdateUiStatus::Result(UpdateCheckResult::Skipped(rel)) => {
            format!("v{} — {}", rel.version, p.lang.t("upd.skip_version"))
        }
        UpdateUiStatus::Result(UpdateCheckResult::Disabled) => {
            p.lang.t("set.updates_disabled").to_string()
        }
        UpdateUiStatus::Result(UpdateCheckResult::OfflineOrError(e)) | UpdateUiStatus::Error(e) => {
            e.clone()
        }
        UpdateUiStatus::Downloading { downloaded, total } => {
            if *total > 0 {
                let pct = (*downloaded as f64 * 100.0 / *total as f64).min(100.0);
                format!(
                    "{pct:.0}% ({:.1} / {:.1} MB)",
                    *downloaded as f64 / 1_048_576.0,
                    *total as f64 / 1_048_576.0
                )
            } else {
                format!("{:.1} MB", *downloaded as f64 / 1_048_576.0)
            }
        }
        UpdateUiStatus::ReadyToInstall(staged) => {
            let sig_lbl = if staged.manifest_signature_verified {
                "SHA-256 + ECDSA P-256 OK"
            } else if staged.sha256_verified {
                "SHA-256 OK"
            } else {
                "—"
            };
            format!("v{} ({sig_lbl})", staged.version)
        }
    };

    let verify_badge = if has_release_signing_public_key() {
        p.lang.t("upd.verification_signed")
    } else {
        p.lang.t("upd.verification_sha256")
    };

    let sub_info = if let Some(rel) = &p.st.latest_release {
        let size_mb = rel
            .portable_asset
            .as_ref()
            .map(|a| format!("{:.1} MB", a.size as f64 / 1_048_576.0))
            .unwrap_or_else(|| "—".into());
        // No date when the GitHub API did not answer and only the manifest is known.
        [rel.published_at.as_str(), &size_mb, verify_badge]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        format!("MIT · 2026 leqsiii · {verify_badge}")
    };

    let ch = p.st.config.updates.channel;
    let upd_grp_h = info_row_h(p.tokens) + labeled_seg_row_h(p.tokens) + toggle_row_h(p.tokens);
    let mut upd_grp = InsetGroup::begin(p, *y, upd_grp_h);
    group_info_row(&mut upd_grp, p, y, None, &status_title, &sub_info, false);
    group_segmented_row(
        &mut upd_grp,
        p,
        y,
        Some("upd.channel"),
        Some(p.lang.t("upd.channel")),
        &[
            (
                p.lang.t("set.stable_channel"),
                ch == UpdateChannel::Stable,
                ControlAction::SetUpdateChannel(UpdateChannel::Stable),
            ),
            (
                p.lang.t("set.beta_channel"),
                ch == UpdateChannel::Beta,
                ControlAction::SetUpdateChannel(UpdateChannel::Beta),
            ),
        ],
        controls,
    );
    group_toggle_row(
        &mut upd_grp,
        p,
        y,
        "upd.auto_checks",
        p.lang.t("upd.auto_checks"),
        p.lang.t("upd.auto_checks_desc"),
        p.st.config.updates.auto_check,
        ControlAction::ToggleAutoCheckUpdates,
        controls,
    );
    upd_grp.end(p, y);

    match &p.st.update_status {
        UpdateUiStatus::Checking => {
            let prog_r = D2D_RECT_F {
                left: (p.cx0 + p.cx1) * 0.5 - 12.0,
                top: *y,
                right: (p.cx0 + p.cx1) * 0.5 + 12.0,
                bottom: *y + 24.0,
            };
            if p.is_visible(prog_r) {
                draw_progress_indicator(
                    &p.st.surface,
                    prog_r,
                    None,
                    p.st.upd_spinner_phase,
                    p.tokens,
                    1.0,
                );
            }
            *y += 30.0;
        }
        UpdateUiStatus::Downloading { total, .. } if *total > 0 => {
            let frac = p.st.upd_progress_spring.value.clamp(0.0, 1.0);
            let prog_r = D2D_RECT_F {
                left: p.cx0,
                top: *y + 2.0,
                right: p.cx1,
                bottom: *y + 8.0,
            };
            if p.is_visible(prog_r) {
                draw_progress_indicator(&p.st.surface, prog_r, Some(frac), 0.0, p.tokens, 1.0);
            }
            *y += 16.0;
        }
        UpdateUiStatus::Downloading { .. } => {
            let prog_r = D2D_RECT_F {
                left: p.cx0,
                top: *y + 2.0,
                right: p.cx1,
                bottom: *y + 8.0,
            };
            if p.is_visible(prog_r) {
                let track_w = (prog_r.right - prog_r.left).max(1.0);
                let h = (prog_r.bottom - prog_r.top).max(4.0);
                let seg_w = (track_w * 0.28).max(36.0);
                let t = (p.st.upd_spinner_phase / std::f32::consts::TAU).clamp(0.0, 1.0);
                let slide = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                let seg_left = prog_r.left + (track_w - seg_w) * slide;
                let seg_r = D2D_RECT_F {
                    left: seg_left,
                    top: prog_r.top,
                    right: seg_left + seg_w,
                    bottom: prog_r.bottom,
                };
                let r = h * 0.5;
                unsafe {
                    if let Ok(tb) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: prog_r,
                                radiusX: r,
                                radiusY: r,
                            },
                            &tb,
                        );
                    }
                    if let Ok(ab) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: seg_r,
                                radiusX: r,
                                radiusY: r,
                            },
                            &ab,
                        );
                    }
                }
            }
            *y += 16.0;
        }
        UpdateUiStatus::ReadyToInstall(_) => {
            let badge_txt = p.lang.t("upd.ready");
            let bw = measure_badge_w(p, badge_txt);
            let badge_r = if p.rtl {
                D2D_RECT_F {
                    left: p.cx1 - bw,
                    top: *y,
                    right: p.cx1,
                    bottom: *y + 20.0,
                }
            } else {
                D2D_RECT_F {
                    left: p.cx0,
                    top: *y,
                    right: p.cx0 + bw,
                    bottom: *y + 20.0,
                }
            };
            if p.is_visible(badge_r) {
                let enter_a = p.st.upd_card_enter_spring.value.clamp(0.0, 1.0);
                draw_mini_badge(
                    &p.st.surface,
                    badge_r,
                    badge_txt,
                    StatusTone::Success,
                    p.tokens,
                    enter_a,
                    p.rtl,
                );
            }
            *y += 28.0;
        }
        _ => {}
    }

    let _ = p.note_setting_y("upd.check_now", *y);
    let has_release = p.st.latest_release.is_some();
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("updates.check_now"),
                ControlAction::CheckForUpdates,
                if has_release {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                },
            ),
            (
                p.lang.t("upd.open_releases"),
                ControlAction::OpenGitHubReleases,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("upd.changelog"),
                ControlAction::OpenChangelog,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    if let Some(rel) = p.st.latest_release.clone() {
        let enter_p = p.st.upd_card_enter_spring.value.clamp(0.0, 1.0);
        *y += (1.0 - enter_p) * 6.0;
        let preview_lines: Vec<&str> = rel
            .notes
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(3)
            .collect();
        if !preview_lines.is_empty() {
            let notes_title = format!("{} — v{}", p.lang.t("upd.release_notes"), rel.version);
            let notes_preview = preview_lines.join(" · ");
            let mut notes_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
            group_info_row(
                &mut notes_grp,
                p,
                y,
                None,
                &notes_title,
                &notes_preview,
                false,
            );
            notes_grp.end(p, y);
        }
        let primary_upd_lbl = if matches!(p.st.update_status, UpdateUiStatus::ReadyToInstall(_)) {
            p.lang.t("upd.restart_install")
        } else {
            p.lang.t("updates.download_install")
        };
        button_row(
            p,
            y,
            &[
                (
                    primary_upd_lbl,
                    ControlAction::DownloadAndStageUpdate,
                    ButtonVariant::Primary,
                ),
                (
                    p.lang.t("upd.skip_version"),
                    ControlAction::SkipLatestVersion,
                    ButtonVariant::Secondary,
                ),
            ],
            controls,
        );
    }

    section_heading(p, y, p.lang.t("upd.history"));
    if p.st.update_history.is_empty() {
        let mut empty_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
        group_info_row(
            &mut empty_grp,
            p,
            y,
            None,
            p.lang.t("upd.no_history"),
            "",
            false,
        );
        empty_grp.end(p, y);
    } else {
        let hist: Vec<_> = p.st.update_history.iter().take(6).cloned().collect();
        let row_h = info_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut h_grp = InsetGroup::begin(p, *y, row_h * hist.len() as f32);
        for h in hist {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            h_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let bw = measure_badge_w(p, &h.status);
                let badge_h = 18.0_f32;
                let (title_r, badge_r) = if p.rtl {
                    (
                        D2D_RECT_F {
                            left: p.cx0 + pad + bw + 8.0,
                            top: *y + 6.0,
                            right: p.cx1 - pad,
                            bottom: *y + row_h * 0.5 + 1.0,
                        },
                        D2D_RECT_F {
                            left: p.cx0 + pad,
                            top: *y + 7.0,
                            right: p.cx0 + pad + bw,
                            bottom: *y + 7.0 + badge_h,
                        },
                    )
                } else {
                    (
                        D2D_RECT_F {
                            left: p.cx0 + pad,
                            top: *y + 6.0,
                            right: p.cx1 - pad - bw - 8.0,
                            bottom: *y + row_h * 0.5 + 1.0,
                        },
                        D2D_RECT_F {
                            left: p.cx1 - pad - bw,
                            top: *y + 7.0,
                            right: p.cx1 - pad,
                            bottom: *y + 7.0 + badge_h,
                        },
                    )
                };
                draw_text_line(
                    p.st,
                    &format!("v{} → v{}", h.from_version, h.to_version),
                    p.tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    p.rtl,
                    title_r,
                    p.tokens.text,
                );
                let tone = if h.status.eq_ignore_ascii_case("ok")
                    || h.status.eq_ignore_ascii_case("applied")
                    || h.status.eq_ignore_ascii_case("installed")
                {
                    StatusTone::Success
                } else {
                    StatusTone::Neutral
                };
                draw_mini_badge(
                    &p.st.surface,
                    badge_r,
                    &h.status,
                    tone,
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                draw_text_line(
                    p.st,
                    &h.notes,
                    p.tokens.typography.secondary,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + row_h * 0.5,
                        right: p.cx1 - pad,
                        bottom: *y + row_h - 6.0,
                    },
                    p.tokens.text_secondary,
                );
            }
            *y += row_h;
        }
        h_grp.end(p, y);
    }
}

pub(super) fn render_community(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    section_heading(p, y, p.lang.t("upd.sec_community"));
    let _ = p.note_setting_y("upd.report_bug", *y);
    let _ = p.note_setting_y("upd.feedback", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("upd.report_bug"),
                ControlAction::ReportBug,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("upd.request_feature"),
                ControlAction::RequestFeature,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("upd.discussions"),
                ControlAction::OpenDiscussions,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
    let _ = p.note_setting_y("upd.support", *y);
    let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens));
    let open = Some((p.lang.t("common.open_verb"), ControlAction::OpenDonate));
    let (title, desc) = (p.lang.t("upd.support"), p.lang.t("upd.support_desc"));
    group_action_row(&mut g, p, y, title, desc, open, controls);
    g.end(p, y);
}

pub(super) fn render_whats_new_card(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let hdr_h = 34.0;
    let row_h = 56.0;
    let ver_lbl = format!("v{APP_VERSION}");
    let total_h = hdr_h + CURRENT_HIGHLIGHTS.len() as f32 * row_h;

    section_heading(p, y, p.lang.t("wn.title"));
    let mut grp = InsetGroup::begin(p, *y, total_h);

    // Top action bar: version pill + button to reopen popup
    let hdr_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + hdr_h,
    };
    if p.is_visible(hdr_row) {
        let ver_w = measure_badge_w(p, &ver_lbl);
        let btn_w = button_w(p, p.lang.t("common.open_verb")).max(104.0);
        let (ver_r, btn_r) = if p.rtl {
            (
                D2D_RECT_F {
                    left: hdr_row.right - 14.0 - ver_w,
                    top: hdr_row.top + 8.0,
                    right: hdr_row.right - 14.0,
                    bottom: hdr_row.top + 26.0,
                },
                D2D_RECT_F {
                    left: hdr_row.left + 12.0,
                    top: hdr_row.top + 5.0,
                    right: hdr_row.left + 12.0 + btn_w,
                    bottom: hdr_row.top + 29.0,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: hdr_row.left + 14.0,
                    top: hdr_row.top + 8.0,
                    right: hdr_row.left + 14.0 + ver_w,
                    bottom: hdr_row.top + 26.0,
                },
                D2D_RECT_F {
                    left: hdr_row.right - 12.0 - btn_w,
                    top: hdr_row.top + 5.0,
                    right: hdr_row.right - 12.0,
                    bottom: hdr_row.top + 29.0,
                },
            )
        };
        draw_mini_badge(
            &p.st.surface,
            ver_r,
            &ver_lbl,
            StatusTone::Accent,
            p.tokens,
            1.0,
            p.rtl,
        );
        draw_button(
            &p.st.surface,
            btn_r,
            p.lang.t("common.open_verb"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(btn_r),
                pressed: p.is_pressed(btn_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if btn_r.bottom > p.view_top && btn_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(btn_r),
                action: ControlAction::OpenWhatsNewPopup,
                focusable: true,
            });
        }
    }
    *y += hdr_h;
    // Register header row with `grp` so the first highlight row gets a clean inset divider.
    grp.divider_if_needed(p, hdr_row.top);

    for item in CURRENT_HIGHLIGHTS {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + row_h,
        };
        grp.divider_if_needed(p, *y);
        if p.is_visible(row) {
            let hov = p.is_hovered(row);
            let focused = p.is_ctrl_focused(controls.len());
            grp.draw_row_highlight(p, row, hov || p.is_pressed(row), false, false);
            if focused {
                draw_focus_ring(
                    &p.st.surface,
                    D2D_RECT_F {
                        left: row.left + 3.0,
                        top: row.top + 2.0,
                        right: row.right - 3.0,
                        bottom: row.bottom - 2.0,
                    },
                    p.tokens.radii.sm,
                    p.tokens,
                    1.0,
                );
            }
            let pad = 14.0;
            let show_beta = item.id == "lyrics";
            let beta_txt = p.lang.t("common.beta");
            let beta_w = if show_beta {
                measure_badge_w(p, beta_txt)
            } else {
                0.0
            };
            let (title_l, title_r, beta_opt) = if show_beta {
                if p.rtl {
                    (
                        row.left + pad + beta_w + 8.0,
                        row.right - pad,
                        Some(D2D_RECT_F {
                            left: row.left + pad,
                            top: row.top + 5.0,
                            right: row.left + pad + beta_w,
                            bottom: row.top + 21.0,
                        }),
                    )
                } else {
                    (
                        row.left + pad,
                        row.right - pad - beta_w - 8.0,
                        Some(D2D_RECT_F {
                            left: row.right - pad - beta_w,
                            top: row.top + 5.0,
                            right: row.right - pad,
                            bottom: row.top + 21.0,
                        }),
                    )
                }
            } else {
                (row.left + pad, row.right - pad, None)
            };
            draw_text_line(
                p.st,
                p.lang.t(item.title_key),
                p.tokens.typography.secondary,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: title_l,
                    top: row.top + 5.0,
                    right: title_r,
                    bottom: row.top + 22.0,
                },
                p.tokens.text,
            );
            if let Some(br) = beta_opt {
                draw_mini_badge(
                    &p.st.surface,
                    br,
                    beta_txt,
                    StatusTone::Warning,
                    p.tokens,
                    1.0,
                    p.rtl,
                );
            }
            if let (Some(df), Ok(sb)) = (
                p.st.cached_font(
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                ),
                p.st.surface.get_or_create_brush(p.tokens.text_secondary),
            ) {
                p.st.surface.draw_text_wrapped_ellipsis(
                    p.lang.t(item.desc_key),
                    &df,
                    D2D_RECT_F {
                        left: row.left + pad,
                        top: row.top + 22.0,
                        right: row.right - pad,
                        bottom: row.bottom - 5.0,
                    },
                    &sb,
                );
            }
            if row.bottom > p.view_top && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(row),
                    action: ControlAction::SelectTab(crate::whats_new_modal::tab_from_id(
                        item.target_tab_id,
                    )),
                    focusable: true,
                });
            }
        }
        *y += row_h;
    }
    grp.end(p, y);
}
