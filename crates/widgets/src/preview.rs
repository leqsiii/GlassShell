//! A widget drawn with sample data: the preview of the gallery and of a widget's settings.

use crate::gallery::widget_kind_label;
use crate::pinned_thumb::PinnedLiveStatus;
use crate::renderer::{render_widget_card_content, WidgetRenderContext};
use crate::state::{CalcRuntimeState, ClockRuntimeState};
use glass_core::{UiLang, WidgetInstance, WidgetKind};
use glass_gfx::{DesignTokens, GfxSurface};
use glass_win_shell::{
    BatteryDetails, LocalDateTime, MediaRepeatMode, MediaTrackInfo, PowerMode, WeatherDay,
    WeatherSnapshot,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// Draws `inst` centred in `area`, scaled to fit, and leaves the transform at `root`.
///
/// # Safety
/// Call on the UI thread inside a frame of `surface`.
pub(crate) unsafe fn draw_widget_preview(
    surface: &GfxSurface,
    inst: &WidgetInstance,
    tokens: DesignTokens,
    lang: UiLang,
    area: D2D_RECT_F,
    root: Matrix3x2,
    alpha: f32,
) {
    let (dw, dh) = inst.size.dimensions_dip();
    let sc = ((area.right - area.left) / dw)
        .min((area.bottom - area.top) / dh)
        .min(1.0);
    let left = (area.left + area.right - dw * sc) * 0.5;
    let top = (area.top + area.bottom - dh * sc) * 0.5;
    let sample_now = LocalDateTime::now();
    let sample_clock = ClockRuntimeState::new(300);
    let mut sample_calc = CalcRuntimeState::default();
    sample_calc.history = "21 × 2".into();
    sample_calc.display = "42".into();
    let sample_bat = BatteryDetails {
        present: true,
        percent: 84,
        is_charging: true,
        ac_online: true,
        battery_saver: false,
        remaining_secs: None,
        time_to_full_secs: Some(2100),
        power_rate_mw: Some(18500),
        remaining_capacity_mwh: Some(54000),
        max_capacity_mwh: Some(64000),
        power_mode: PowerMode::Balanced,
        screen_timeout_dc_min: 10,
        sleep_timeout_dc_min: 15,
        battery_saver_threshold: 20,
    };
    let sample_media = MediaTrackInfo {
        title: "Midnight Glass".into(),
        artist: "GlassShell Radio".into(),
        album: "Ambient".into(),
        is_playing: true,
        source_app: "Music".into(),
        position_secs: 74,
        duration_secs: 215,
        shuffle_supported: true,
        is_shuffle: false,
        repeat_supported: true,
        repeat_mode: MediaRepeatMode::None,
        ..MediaTrackInfo::default()
    };
    let sample_weather = WeatherSnapshot {
        temp: 22.0,
        feels_like: 21.0,
        humidity: 48,
        wind_kmh: 9.0,
        weather_code: 2,
        is_day: true,
        use_fahrenheit: false,
        daily: vec![
            WeatherDay {
                date: "2026-06-15".into(),
                weather_code: 0,
                temp_min: 14.0,
                temp_max: 23.0,
            },
            WeatherDay {
                date: "2026-06-16".into(),
                weather_code: 2,
                temp_min: 13.0,
                temp_max: 21.0,
            },
            WeatherDay {
                date: "2026-06-17".into(),
                weather_code: 3,
                temp_min: 12.0,
                temp_max: 19.0,
            },
            WeatherDay {
                date: "2026-06-18".into(),
                weather_code: 1,
                temp_min: 14.0,
                temp_max: 22.0,
            },
            WeatherDay {
                date: "2026-06-19".into(),
                weather_code: 0,
                temp_min: 15.0,
                temp_max: 24.0,
            },
        ],
    };
    let sample_bars: [f32; 24] = [
        0.18, 0.34, 0.56, 0.72, 0.48, 0.82, 0.66, 0.42, 0.78, 0.90, 0.60, 0.45, 0.70, 0.58, 0.38,
        0.64, 0.84, 0.52, 0.40, 0.68, 0.44, 0.28, 0.22, 0.14,
    ];
    let sample_rc = WidgetRenderContext {
        instance: inst,
        width: dw,
        height: dh,
        opacity: alpha,
        cal_month_offset: 0,
        cal_selected: None,
        photo_index: 0,
        hovered: false,
        hovered_action: None,
        pressed_action: None,
        dragging: false,
        locked: false,
        editing: false,
        lang,
        tokens: &tokens,
        now: &sample_now,
        clock_24h: true,
        clock_state: &sample_clock,
        calc_state: &sample_calc,
        pin_status: PinnedLiveStatus::Unconfigured,
        battery: &sample_bat,
        media: Some(&sample_media),
        media_position_secs: sample_media.position_secs as f32,
        media_seeking: false,
        notif_hidden: &[],
        notif_open: None,
        lyrics: Default::default(),
        media_viz_enabled: true,
        media_beat_border: false,
        media_beat_intensity: 1.18,
        media_viz_palette: glass_core::VisualizerPalette::AlbumArt,
        media_viz_duo: None,
        media_viz_bars: &sample_bars,
        media_viz_pulse: 0.42,
        layer: crate::renderer::CardLayer::All,
        media_art: None,
        media_accent: None,
        weather: Some(&sample_weather),
        weather_city: widget_kind_label(WidgetKind::Weather, lang),
        multi_city_weather: &[],
        photo_bitmap: None,
        photo_count: 0,
    };

    let card = Matrix3x2 {
        M11: sc,
        M12: 0.0,
        M21: 0.0,
        M22: sc,
        M31: left,
        M32: top,
    } * root;
    surface.d2d_ctx.SetTransform(&card);
    render_widget_card_content(surface, &sample_rc);
    surface.d2d_ctx.SetTransform(&root);
}
