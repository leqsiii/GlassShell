//! Where everything sits inside each flyout.

use super::*;

/// The part of that card that may be painted: strictly below the front one.
pub(super) fn calendar_notif_peek_clip(card: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: card.left,
        top: card.bottom + 0.5,
        right: card.right,
        bottom: card.bottom + CAL_NOTIF_PEEK_DIP + 0.5,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NotificationGroup {
    pub(super) app_name: String,
    pub(super) items: Vec<CapturedNotification>,
}

pub(super) fn group_notifications_by_app(items: &[CapturedNotification]) -> Vec<NotificationGroup> {
    let mut groups: Vec<NotificationGroup> = Vec::new();
    for item in items {
        if let Some(g) = groups
            .iter_mut()
            .find(|g| g.app_name.eq_ignore_ascii_case(&item.app_name))
        {
            g.items.push(item.clone());
        } else {
            groups.push(NotificationGroup {
                app_name: item.app_name.clone(),
                items: vec![item.clone()],
            });
        }
    }
    for g in &mut groups {
        g.items.sort_by(|a, b| {
            b.timestamp_unix_secs
                .cmp(&a.timestamp_unix_secs)
                .then_with(|| b.id.cmp(&a.id))
        });
    }
    groups.sort_by(|a, b| {
        let ta = a.items.first().map(|n| n.timestamp_unix_secs).unwrap_or(0);
        let tb = b.items.first().map(|n| n.timestamp_unix_secs).unwrap_or(0);
        tb.cmp(&ta)
    });
    groups
}

pub(crate) fn format_relative_notif_age(ts_unix: i64, now_unix: i64, lang: UiLang) -> String {
    let now_lbl = lang.t("notif.age_now");
    if ts_unix <= 0 || now_unix <= ts_unix {
        return now_lbl.to_string();
    }
    let delta = now_unix.saturating_sub(ts_unix);
    if delta < 60 {
        return now_lbl.to_string();
    }
    let (m_u, h_u, d_u) = match lang {
        UiLang::Ru | UiLang::Uk => ("м", "ч", "д"),
        UiLang::ZhCn | UiLang::ZhTw => ("分", "时", "天"),
        UiLang::Ja => ("分", "時間", "日"),
        UiLang::Ko => ("분", "시간", "일"),
        UiLang::Ar => ("د", "س", "ي"),
        _ => ("m", "h", "d"),
    };
    if delta < 3_600 {
        format!("{}{}", delta / 60, m_u)
    } else if delta < 86_400 {
        format!("{}{}", delta / 3_600, h_u)
    } else {
        format!("{}{}", delta / 86_400, d_u)
    }
}

pub(super) fn cal_grid_rows(year: i32, month: u32) -> u32 {
    let (first_col, days) = region_month_layout(year, month);
    (first_col + days).div_ceil(7).clamp(4, 6)
}

pub(super) fn cal_sep_y(year: i32, month: u32) -> f32 {
    CAL_GRID_TOP_DIP + cal_grid_rows(year, month) as f32 * CAL_CELL_H_DIP + 10.0
}

pub(super) fn cal_prev_month_days(year: i32, month: u32) -> u32 {
    let (py, pm) = if month <= 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    calendar_month_layout(py, pm).1
}

pub(crate) fn cal_notif_app_color(app_name: &str) -> D2D1_COLOR_F {
    let l = app_name.to_ascii_lowercase();
    if l.contains("telegram") {
        D2D1_COLOR_F {
            r: 0.16,
            g: 0.65,
            b: 0.89,
            a: 1.0,
        }
    } else if l.contains("steam") {
        D2D1_COLOR_F {
            r: 0.11,
            g: 0.28,
            b: 0.44,
            a: 1.0,
        }
    } else if l.contains("discord") {
        D2D1_COLOR_F {
            r: 0.35,
            g: 0.40,
            b: 0.95,
            a: 1.0,
        }
    } else if l.contains("spotify") {
        D2D1_COLOR_F {
            r: 0.11,
            g: 0.73,
            b: 0.33,
            a: 1.0,
        }
    } else if l.contains("edge") || l.contains("chrome") {
        D2D1_COLOR_F {
            r: 0.04,
            g: 0.52,
            b: 1.0,
            a: 1.0,
        }
    } else {
        let mut h = 0u32;
        for b in app_name.bytes() {
            h = h.wrapping_mul(31).wrapping_add(b as u32);
        }
        match h % 4 {
            0 => D2D1_COLOR_F {
                r: 0.04,
                g: 0.52,
                b: 1.0,
                a: 1.0,
            },
            1 => D2D1_COLOR_F {
                r: 0.36,
                g: 0.36,
                b: 0.90,
                a: 1.0,
            },
            2 => D2D1_COLOR_F {
                r: 0.19,
                g: 0.69,
                b: 0.78,
                a: 1.0,
            },
            _ => D2D1_COLOR_F {
                r: 1.0,
                g: 0.22,
                b: 0.37,
                a: 1.0,
            },
        }
    }
}

pub(super) fn cal_total_height(
    year: i32,
    month: u32,
    notifications: &[CapturedNotification],
    expanded_app: Option<&str>,
    scroll: usize,
) -> f32 {
    let sep = cal_sep_y(year, month);
    let header_area = sep + 42.0; // sep + pad + "Notifications" header row
    if notifications.is_empty() {
        return header_area + 88.0;
    }
    let groups = group_notifications_by_app(notifications);
    let mut y = header_area;
    for (drawn, g) in groups.iter().skip(scroll).enumerate() {
        if drawn >= CAL_MAX_VISIBLE_GROUPS {
            break;
        }
        let is_exp = expanded_app
            .map(|a| a.eq_ignore_ascii_case(&g.app_name))
            .unwrap_or(false);
        if is_exp && g.items.len() > 1 {
            let show_n = g.items.len().min(3);
            y += show_n as f32 * (CAL_NOTIF_CARD_H_DIP + 6.0) + 4.0;
        } else {
            let peek = if g.items.len() > 1 {
                CAL_NOTIF_PEEK_DIP
            } else {
                0.0
            };
            y += CAL_NOTIF_CARD_H_DIP + peek + CAL_NOTIF_GAP_DIP;
        }
    }
    (y + 10.0).min(580.0)
}

/// Like [`calendar_month_layout`], with columns starting at the Windows first day of the week.
pub(super) fn region_month_layout(year: i32, month: u32) -> (u32, u32) {
    let (mon0, days) = calendar_month_layout(year, month);
    let first = glass_win_shell::region_first_weekday();
    ((mon0 + 7 - first) % 7, days)
}

pub fn calendar_month_layout(year: i32, month: u32) -> (u32, u32) {
    let m = month.clamp(1, 12);
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    };
    // Sakamoto's algorithm for day-of-week of the 1st of the month (0=Sun..6=Sat)
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { year - 1 } else { year };
    let dow_sun0 = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + 1).rem_euclid(7) as u32;
    let dow_mon0 = (dow_sun0 + 6) % 7;
    (dow_mon0, days)
}

pub(super) const MAX_VISIBLE_AUDIO_APPS: usize = 5;

pub(super) const AUDIO_APP_ROW_H: f32 = 44.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct SoundLayout {
    pub(super) mute_btn: D2D_RECT_F,
    pub(super) master_slider: D2D_RECT_F,
    pub(super) apps_header_y: f32,
    pub(super) apps_chevron: D2D_RECT_F,
    pub(super) apps_start_y: f32,
    pub(super) has_sys_first: bool,
    pub(super) visible_apps: usize,
    pub(super) apps_end_y: f32,
    pub(super) devices_header_y: f32,
    pub(super) devices_start_y: f32,
    pub(super) devices_end_y: f32,
    pub(super) input_header_y: f32,
    pub(super) input_start_y: f32,
    pub(super) input_end_y: f32,
    pub(super) has_spatial: bool,
    pub(super) spatial_header_y: f32,
    pub(super) spatial_chevron: D2D_RECT_F,
    pub(super) spatial_start_y: f32,
    pub(super) visible_spatial: usize,
    pub(super) spatial_end_y: f32,
    pub(super) total_h: f32,
}

#[cfg(test)]
pub(super) fn compute_sound_layout(
    width: f32,
    app_count: usize,
    dev_count: usize,
    input_count: usize,
) -> SoundLayout {
    compute_sound_layout_ex(
        width,
        app_count,
        false,
        0,
        dev_count,
        input_count,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_sound_layout_ex(
    width: f32,
    app_count: usize,
    has_sys_first: bool,
    spatial_count: usize,
    dev_count: usize,
    input_count: usize,
    apps_collapsed: bool,
    spatial_collapsed: bool,
) -> SoundLayout {
    let mute_btn = D2D_RECT_F {
        left: width - 82.0,
        top: 10.0,
        right: width - 54.0,
        bottom: 38.0,
    };
    let master_slider = D2D_RECT_F {
        left: 16.0,
        top: 46.0,
        right: width - 16.0,
        bottom: 82.0,
    };
    let apps_header_y = 92.0;
    let apps_chevron = D2D_RECT_F {
        left: width - 35.0,
        top: apps_header_y + 1.0,
        right: width - 16.0,
        bottom: apps_header_y + 20.0,
    };
    let apps_start_y = 120.0;
    let visible_apps = if apps_collapsed {
        0
    } else {
        app_count.min(MAX_VISIBLE_AUDIO_APPS)
    };
    let apps_end_y = if apps_collapsed {
        apps_header_y + 24.0
    } else if visible_apps > 0 {
        if has_sys_first {
            apps_start_y + 30.0 + (visible_apps - 1) as f32 * AUDIO_APP_ROW_H
        } else {
            apps_start_y + visible_apps as f32 * AUDIO_APP_ROW_H
        }
    } else {
        apps_start_y + 24.0
    };

    let devices_header_y = apps_end_y + 14.0;
    let devices_start_y = devices_header_y + 22.0;
    let visible_devices = dev_count.clamp(1, 4);
    let devices_end_y = devices_start_y + visible_devices as f32 * 32.0;

    let input_header_y = devices_end_y + 13.0;
    let input_start_y = input_header_y + 22.0;
    let visible_inputs = input_count.clamp(1, 4);
    let input_end_y = input_start_y + visible_inputs as f32 * 32.0;

    let has_spatial = spatial_count > 0;
    let spatial_header_y = input_end_y + 13.0;
    let spatial_chevron = D2D_RECT_F {
        left: width - 35.0,
        top: spatial_header_y + 1.0,
        right: width - 16.0,
        bottom: spatial_header_y + 20.0,
    };
    let spatial_start_y = spatial_header_y + 26.0;
    let visible_spatial = if !has_spatial || spatial_collapsed {
        0
    } else {
        spatial_count.min(6)
    };
    let spatial_end_y = if !has_spatial {
        input_end_y
    } else if spatial_collapsed {
        spatial_header_y + 24.0
    } else {
        spatial_start_y + visible_spatial as f32 * 30.0
    };

    // Bottom "Sound Settings" text row moved to unified header circular `⚙` button.
    let total_h = spatial_end_y + 14.0;

    SoundLayout {
        mute_btn,
        master_slider,
        apps_header_y,
        apps_chevron,
        apps_start_y,
        has_sys_first,
        visible_apps,
        apps_end_y,
        devices_header_y,
        devices_start_y,
        devices_end_y,
        input_header_y,
        input_start_y,
        input_end_y,
        has_spatial,
        spatial_header_y,
        spatial_chevron,
        spatial_start_y,
        visible_spatial,
        spatial_end_y,
        total_h,
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct WifiLayout {
    #[allow(dead_code)]
    pub(super) has_ethernet: bool,
    pub(super) eth_y: Option<f32>,
    #[allow(dead_code)]
    pub(super) has_preferred: bool,
    pub(super) wifi_conn_y: Option<f32>,
    pub(super) wifi_conn_h: f32,
    pub(super) err_y: Option<f32>,
    pub(super) pwd_box_y: Option<f32>,
    pub(super) show_other_section: bool,
    pub(super) other_hdr_y: f32,
    pub(super) other_list_y: f32,
    pub(super) visible_other: usize,
    /// Row that opens Windows location access, below whatever networks are already known.
    pub(super) location_y: f32,
    #[allow(dead_code)]
    pub(super) footer_y: f32,
    pub(super) total_h: f32,
}

/// Height of a connection row: icon, name, one quiet line under it.
pub(super) const WIFI_LINK_ROW_H: f32 = 44.0;

pub(super) fn wifi_other_networks(status: &WifiStatus) -> Vec<&WifiNetwork> {
    status
        .networks
        .iter()
        .filter(|n| !n.connected && (status.ssid.is_empty() || n.ssid != status.ssid))
        .collect()
}

pub(super) fn compute_wifi_layout_ex(
    status: &WifiStatus,
    has_pwd_prompt: bool,
    has_error: bool,
) -> WifiLayout {
    let has_ethernet = status.ethernet_connected;
    let has_preferred =
        status.has_wifi_adapter && status.radio_on && status.connected && !status.ssid.is_empty();

    let mut cur_y = 50.0_f32;
    let eth_y = if has_ethernet {
        let y = cur_y;
        cur_y += WIFI_LINK_ROW_H + 8.0;
        Some(y)
    } else {
        None
    };

    let (wifi_conn_y, wifi_conn_h) = if has_preferred {
        let h = WIFI_LINK_ROW_H + 8.0;
        let y = cur_y;
        cur_y += h;
        (Some(y), h)
    } else {
        (None, 0.0)
    };

    let err_y = if has_error {
        let y = cur_y;
        cur_y += 28.0;
        Some(y)
    } else {
        None
    };

    let pwd_box_y = if has_pwd_prompt && status.has_wifi_adapter && status.radio_on {
        let y = cur_y;
        cur_y += 96.0;
        Some(y)
    } else {
        None
    };

    let show_other_section = status.has_wifi_adapter;
    let other_hdr_y = cur_y + 2.0;
    let (other_list_y, visible_other) = if show_other_section {
        let list_y = other_hdr_y + 26.0;
        if !status.radio_on {
            cur_y = list_y + 34.0 + 6.0;
            (list_y, 1)
        } else if status.location_restricted {
            let saved_n = wifi_other_networks(status).len().min(3);
            cur_y = list_y + (saved_n + 1) as f32 * 34.0 + 6.0;
            (list_y, saved_n)
        } else {
            let other_count = wifi_other_networks(status).len();
            let vis = other_count.clamp(1, 5);
            cur_y = list_y + vis as f32 * 34.0 + 6.0;
            (list_y, vis)
        }
    } else {
        cur_y += 32.0;
        (other_hdr_y + 2.0, 0)
    };

    // Bottom "Network Settings..." text row moved to unified header circular `⚙` button.
    let footer_y = cur_y + 6.0;
    let total_h = footer_y + 4.0;
    WifiLayout {
        has_ethernet,
        eth_y,
        has_preferred,
        wifi_conn_y,
        wifi_conn_h,
        err_y,
        pwd_box_y,
        show_other_section,
        other_hdr_y,
        other_list_y,
        visible_other,
        location_y: other_list_y + visible_other as f32 * 34.0,
        footer_y,
        total_h,
    }
}

pub(super) fn compute_wifi_layout(status: &WifiStatus) -> WifiLayout {
    compute_wifi_layout_ex(status, false, false)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BatteryLayout {
    pub(super) bar_y: Option<f32>,
    pub(super) sep1_y: f32,
    pub(super) plans_hdr_y: f32,
    pub(super) plans_start_y: f32,
    /// `true` when 1..=3 plans fit in a single compact segmented pill (Sheet 03 Card 2C).
    pub(super) segmented_plans: bool,
    pub(super) visible_plans: usize,
    pub(super) plan_row_h: f32,
    pub(super) plans_end_y: f32,
    pub(super) sep2_y: f32,
    pub(super) saver_y: Option<f32>,
    pub(super) awake_y: f32,
    pub(super) total_h: f32,
}

/// Ultra-minimalist Card 2C layout: zero 4-link bottom footer!
/// On battery-less Desktop PCs (`!has_battery`), hides charging bar, `%`, Health Report, and Energy Saver.
pub(super) fn compute_battery_layout(has_battery: bool, plan_count: usize) -> BatteryLayout {
    let (bar_y, sep1_y) = if has_battery {
        (Some(58.0), 74.0)
    } else {
        (None, 52.0)
    };
    let plans_hdr_y = sep1_y + 10.0;
    let plans_start_y = if has_battery {
        plans_hdr_y + 21.0
    } else {
        sep1_y
    };
    let effective_count = if plan_count == 0 { 3 } else { plan_count };
    let segmented_plans = effective_count <= 3;
    let visible_plans = if segmented_plans {
        effective_count.clamp(1, 3)
    } else {
        effective_count.clamp(1, 4)
    };
    let plan_row_h = if segmented_plans { 36.0 } else { 32.0 };
    let plans_end_y = if segmented_plans {
        plans_start_y + plan_row_h
    } else {
        plans_start_y + visible_plans as f32 * plan_row_h
    };
    let sep2_y = plans_end_y + 12.0;
    let (saver_y, awake_y) = if has_battery {
        (Some(sep2_y + 8.0), sep2_y + 44.0)
    } else {
        (None, sep2_y + 8.0)
    };
    let total_h = awake_y + 44.0;
    BatteryLayout {
        bar_y,
        sep1_y,
        plans_hdr_y,
        plans_start_y,
        segmented_plans,
        visible_plans,
        plan_row_h,
        plans_end_y,
        sep2_y,
        saver_y,
        awake_y,
        total_h,
    }
}

pub(super) fn compute_bt_height_sections(
    available: bool,
    radio_on: bool,
    loading: bool,
    devices: &[BtDeviceInfo],
) -> f32 {
    if !available || !radio_on || (loading && devices.is_empty()) {
        return 118.0;
    }
    let paired_n = devices.iter().filter(|d| d.paired).count();
    let nearby_n = devices.iter().filter(|d| !d.paired).count();
    if paired_n == 0 && nearby_n == 0 {
        return 118.0;
    }
    let vis_rows = (paired_n + nearby_n).min(6);
    let extra_hdr = if nearby_n > 0 { 24.0 } else { 0.0 };
    76.0 + (vis_rows as f32 * 40.0) + extra_hdr + 16.0
}

pub(super) fn bt_visible_device_row_rects(
    width: f32,
    devices: &[BtDeviceInfo],
    dev_scroll: usize,
) -> Vec<(usize, D2D_RECT_F)> {
    if devices.is_empty() {
        return Vec::new();
    }
    let start = dev_scroll.min(devices.len().saturating_sub(1));
    let end = (start + 6).min(devices.len());
    let mut out = Vec::with_capacity(end - start);
    let mut ry = 76.0_f32;
    let mut shown_nearby_hdr = false;
    let mut prev_was_paired = true;
    for (slot, dev) in devices[start..end].iter().enumerate() {
        if !dev.paired && prev_was_paired && !shown_nearby_hdr {
            shown_nearby_hdr = true;
            ry += 24.0;
        }
        prev_was_paired = dev.paired;
        out.push((
            start + slot,
            D2D_RECT_F {
                left: 8.0,
                top: ry,
                right: width - 8.0,
                bottom: ry + 36.0,
            },
        ));
        ry += 40.0;
    }
    out
}

pub(super) fn wifi_disconnect_pill_rect(width: f32, wy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 94.0,
        top: wy + 10.0,
        right: width - 14.0,
        bottom: wy + 34.0,
    }
}

pub(super) fn wifi_forget_pill_rect(width: f32, wy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 158.0,
        top: wy + 10.0,
        right: width - 98.0,
        bottom: wy + 34.0,
    }
}

pub(super) fn wifi_location_cta_rect(width: f32, row_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 8.0,
        top: row_y,
        right: width - 8.0,
        bottom: row_y + 32.0,
    }
}

/// Password card controls: input, show/hide, connect, cancel.
pub(super) fn wifi_password_rects(width: f32, py: f32) -> [D2D_RECT_F; 4] {
    let mid = width * 0.5;
    let row = |left: f32, right: f32, top: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    [
        row(16.0, width - 76.0, py + 26.0, py + 52.0),
        row(width - 72.0, width - 16.0, py + 26.0, py + 52.0),
        row(16.0, mid - 3.0, py + 58.0, py + 84.0),
        row(mid + 3.0, width - 16.0, py + 58.0, py + 84.0),
    ]
}

#[derive(Debug, Clone, Copy)]
pub(super) struct DisplayLayout {
    pub(super) link_all_y: Option<f32>,
    pub(super) sliders_start_y: f32,
    pub(super) slider_step_y: f32,
    pub(super) sep_after_sliders_y: f32,
    pub(super) rows_start_y: f32,
    pub(super) warmth_y: Option<f32>,
    pub(super) hdr_y: Option<f32>,
    pub(super) sep_after_toggles_y: f32,
    pub(super) scale_y: f32,
    pub(super) sep_after_scale_y: f32,
    pub(super) proj_y: f32,
    pub(super) total_h: f32,
}

pub(super) fn battery_segmented_pill_rect(width: f32, plans_start_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 14.0,
        top: plans_start_y + 2.0,
        right: (width - 14.0).max(60.0),
        bottom: plans_start_y + 34.0,
    }
}

pub(super) fn battery_segmented_plan_hit(
    width: f32,
    plans_start_y: f32,
    count: usize,
    x: f32,
    y: f32,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pill = battery_segmented_pill_rect(width, plans_start_y);
    if !rect_hit(pill, x, y) {
        return None;
    }
    let seg_w = (pill.right - pill.left) / count as f32;
    let idx = ((x - pill.left) / seg_w.max(1.0)).floor() as isize;
    if idx < 0 {
        Some(0)
    } else {
        Some((idx as usize).min(count - 1))
    }
}

#[cfg(test)]
pub(super) fn compute_display_layout(hdr_supported: bool) -> DisplayLayout {
    compute_display_layout_ex(hdr_supported, 1, false)
}

pub(super) fn compute_display_layout_ex(
    hdr_supported: bool,
    disp_count: usize,
    show_warmth: bool,
) -> DisplayLayout {
    let multi = disp_count >= 2;
    let vis_disp = disp_count.clamp(1, 4);
    let (link_all_y, sliders_start_y, slider_step_y, sep_after_sliders_y) = if multi {
        let hdr_y = 42.0_f32;
        let start = hdr_y + 22.0;
        let step = 44.0_f32;
        (
            Some(hdr_y),
            start,
            step,
            start + vis_disp as f32 * step + 2.0,
        )
    } else {
        (None, 46.0, 34.0, 85.0)
    };
    let rows_start_y = sep_after_sliders_y + 7.0;
    let warmth_y = if show_warmth {
        Some(rows_start_y + 68.0)
    } else {
        None
    };
    let after_nl_y = rows_start_y + 68.0 + if show_warmth { 32.0 } else { 0.0 };
    let hdr_y = if hdr_supported {
        Some(after_nl_y)
    } else {
        None
    };
    let toggles_end_y = after_nl_y + if hdr_supported { 34.0 } else { 0.0 };
    let sep_after_toggles_y = toggles_end_y + 4.0;
    let scale_y = sep_after_toggles_y + 8.0;
    let sep_after_scale_y = scale_y + 30.0;

    let proj_y = sep_after_scale_y + 8.0;
    let total_h = proj_y + 46.0;
    DisplayLayout {
        link_all_y,
        sliders_start_y,
        slider_step_y,
        sep_after_sliders_y,
        rows_start_y,
        warmth_y,
        hdr_y,
        sep_after_toggles_y,
        scale_y,
        sep_after_scale_y,
        proj_y,
        total_h,
    }
}

/// The Store package cannot set the strength of Night light, so it shows no slider for it.
pub(super) fn warmth_slider_shown() -> bool {
    !glass_win_shell::package::is_packaged()
}

pub(super) fn display_link_all_rect(width: f32, link_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 92.0,
        top: link_y,
        right: width - 16.0,
        bottom: link_y + 20.0,
    }
}

pub(super) fn display_warmth_slider_rect(width: f32, warmth_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 72.0,
        top: warmth_y + 4.0,
        right: width - 66.0,
        bottom: warmth_y + 24.0,
    }
}

pub(super) fn should_show_app_route_pill(
    sess: &AppAudioSession,
    device_count: usize,
    routing_supported: bool,
) -> bool {
    routing_supported && device_count > 1 && !sess.is_system_sounds && !sess.pids.is_empty()
}

pub(super) fn app_route_pill_rect(
    width: f32,
    layout: &SoundLayout,
    visible_slot: usize,
    rtl: bool,
) -> D2D_RECT_F {
    let ry = if layout.has_sys_first {
        layout.apps_start_y + 30.0 + (visible_slot.saturating_sub(1)) as f32 * AUDIO_APP_ROW_H
    } else {
        layout.apps_start_y + visible_slot as f32 * AUDIO_APP_ROW_H
    };
    let pill_w = 88.0_f32.min((width - 210.0).max(56.0));
    if rtl {
        D2D_RECT_F {
            left: 52.0,
            top: ry + 2.0,
            right: 52.0 + pill_w,
            bottom: ry + 18.0,
        }
    } else {
        let right = width - 56.0;
        D2D_RECT_F {
            left: right - pill_w,
            top: ry + 2.0,
            right,
            bottom: ry + 18.0,
        }
    }
}

pub(super) fn truncate_pill_label(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    max_w: f32,
) -> String {
    if max_w <= 6.0 {
        return String::new();
    }
    if surface.measure_text_width(text, font) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut hi = chars.len();
    let mut lo = 0usize;
    let mut best = String::from("…");
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        if surface.measure_text_width(&cand, font) <= max_w {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best
}

pub(super) fn keyboard_layout_focus_rects(
    width: f32,
    height: f32,
    layout_count: usize,
) -> Vec<D2D_RECT_F> {
    let mut rects = Vec::new();
    let count = layout_count.min(6);
    for i in 0..count {
        let y = 12.0 + i as f32 * 32.0;
        rects.push(D2D_RECT_F {
            left: 8.0,
            top: y,
            right: width - 8.0,
            bottom: y + 30.0,
        });
    }
    let list_end = 12.0 + count as f32 * 32.0;
    let act_start = list_end + 12.0;
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start,
        right: width - 8.0,
        bottom: act_start + 30.0,
    });
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start + 30.0,
        right: width - 8.0,
        bottom: act_start + 64.0,
    });
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start + 64.0,
        right: width - 8.0,
        bottom: (height - 7.0).max(act_start + 94.0),
    });
    rects
}

pub(super) fn media_focus_rects(
    width: f32,
    sessions: &[MediaSessionItem],
    selected: usize,
    source_scroll: usize,
    viz_enabled: bool,
    lyrics_on: bool,
    pages: bool,
) -> Vec<D2D_RECT_F> {
    let mut rects = Vec::new();
    let viz_off = media_viz_offset(viz_enabled, lyrics_on);
    let has_multi = sessions.len() > 1;
    let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };
    if has_multi {
        let need_nav = sessions.len() > 3;
        let vis_count = sessions.len().min(3);
        let max_scroll = sessions.len().saturating_sub(vis_count);
        let _scroll_off = source_scroll.min(max_scroll);
        let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
        let right_x = if need_nav { width - 74.0 } else { width - 12.0 };
        let avail_w = (right_x - left_x).max(60.0);
        let track_pad = 2.5_f32;
        let seg_gap = 3.0_f32;
        let inner_w = (avail_w - track_pad * 2.0).max(48.0);
        let chip_w = (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;
        if need_nav {
            rects.push(D2D_RECT_F {
                left: 10.0,
                top: 8.0,
                right: 36.0,
                bottom: 36.0,
            });
        }
        for slot in 0..vis_count {
            let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
            rects.push(D2D_RECT_F {
                left: cx0,
                top: 10.0 + track_pad,
                right: cx0 + chip_w,
                bottom: 34.0 - track_pad,
            });
        }
        if need_nav {
            rects.push(D2D_RECT_F {
                left: right_x + 2.0,
                top: 8.0,
                right: right_x + 28.0,
                bottom: 36.0,
            });
        }
    }
    let art_top = 16.0 + top_off;
    rects.push(D2D_RECT_F {
        left: 14.0,
        top: art_top,
        right: width - 14.0,
        bottom: art_top + 60.0,
    });
    let sel_idx = selected.min(sessions.len().saturating_sub(1));
    let (shuffle_sup, repeat_sup) = sessions
        .get(sel_idx)
        .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
        .unwrap_or((false, false));
    if pages {
        rects.push(media_page_dots_rect(width, 16.0 + top_off));
    }
    let cy = art_top + 100.0 + viz_off;
    let cx = width * 0.5;
    if shuffle_sup {
        rects.push(D2D_RECT_F {
            left: cx - 117.0,
            top: cy - 15.0,
            right: cx - 87.0,
            bottom: cy + 15.0,
        });
    }
    rects.push(D2D_RECT_F {
        left: cx - 67.0,
        top: cy - 17.0,
        right: cx - 33.0,
        bottom: cy + 17.0,
    });
    rects.push(D2D_RECT_F {
        left: cx - 20.0,
        top: cy - 20.0,
        right: cx + 20.0,
        bottom: cy + 20.0,
    });
    rects.push(D2D_RECT_F {
        left: cx + 33.0,
        top: cy - 17.0,
        right: cx + 67.0,
        bottom: cy + 17.0,
    });
    if repeat_sup {
        rects.push(D2D_RECT_F {
            left: cx + 87.0,
            top: cy - 15.0,
            right: cx + 117.0,
            bottom: cy + 15.0,
        });
    }
    let vol_cy = art_top + 158.0 + viz_off;
    rects.push(D2D_RECT_F {
        left: 14.0,
        top: vol_cy - 14.0,
        right: 42.0,
        bottom: vol_cy + 14.0,
    });
    rects
}
