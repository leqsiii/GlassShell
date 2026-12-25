//! Volume of each app inside the expanded Island (standalone and TopBar notch).
//!
//! Core Audio is read and written on one worker thread, started on first use. A closed list costs
//! nothing: the host asks for a fresh read only while the list is on screen.

use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;

use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use glass_core::spring::Spring;
use glass_core::{concentric_radius, UiLang, R_HERO};
use glass_gfx::{
    compact_slider_value_at, contrasting_text_on, draw_compact_precision_slider, draw_vec_speaker,
    ControlLight, DesignTokens, FontWeight, GfxSurface, TextAlign,
};
use glass_win_shell::{
    list_app_audio_sessions, set_app_audio_mute, set_app_audio_volume, AppAudioSession,
    ComApartmentGuard,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE};

use crate::flyouts::{cal_notif_app_color, sort_system_sounds_first};
use crate::island_notifications::{fill_round, leading, rect, text};

/// How often an open list is read again, so new and closed apps show up.
pub(crate) const REFRESH_MS: u32 = 1_000;

const CARD_INSET: f32 = 16.0;
const HEADER_H: f32 = 24.0;
const HEADER_GAP: f32 = 8.0;
const ROW_H: f32 = 48.0;
const ROW_GAP: f32 = 6.0;
const ROW_PITCH: f32 = ROW_H + ROW_GAP;
const EMPTY_H: f32 = 64.0;
/// Half a row stays visible past the third one, which is what says "there is more".
const VISIBLE_ROWS: f32 = 3.5;
const BADGE: f32 = 28.0;
const BUTTON: f32 = 28.0;
/// Header of the expanded Island above the body, plus its bottom padding.
const CHROME_H: f32 = 70.0;

/// `None` until the first read.
static SNAPSHOT: Mutex<Option<Vec<AppAudioSession>>> = Mutex::new(None);
static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);

#[derive(Debug, PartialEq)]
enum Job {
    Read,
    Volume(String, f32),
    Mute(String, bool),
}

/// A drag sends many volumes for one app: only the last one matters.
fn coalesce(jobs: Vec<Job>) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    for job in jobs {
        match &job {
            Job::Read => continue,
            Job::Volume(key, _) => {
                out.retain(|j| !matches!(j, Job::Volume(k, _) if k == key));
            }
            Job::Mute(..) => {}
        }
        out.push(job);
    }
    out
}

fn start_worker() -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    let spawned = std::thread::Builder::new()
        .name("glass-island-mixer".into())
        .spawn(move || {
            // One apartment for the life of the thread, not one per read.
            let _com = ComApartmentGuard::init_mta();
            while let Ok(first) = rx.recv() {
                let mut jobs = vec![first];
                jobs.extend(rx.try_iter());
                for job in coalesce(jobs) {
                    match job {
                        Job::Volume(key, v) => set_app_audio_volume(&key, v),
                        Job::Mute(key, muted) => set_app_audio_mute(&key, muted),
                        Job::Read => {}
                    }
                }
                publish(list_app_audio_sessions());
            }
        });
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "island", &format!("mixer thread: {e}"));
    }
    tx
}

/// A worker that died (a panic, a failed start) is replaced by the next job.
fn send(job: Job) {
    let Ok(mut slot) = JOBS.lock() else {
        return;
    };
    let job = match slot.as_ref() {
        Some(tx) => match tx.send(job) {
            Ok(()) => return,
            Err(mpsc::SendError(job)) => job,
        },
        None => job,
    };
    let tx = start_worker();
    if tx.send(job).is_err() {
        log_msg(LogLevel::Warn, "island", "mixer thread is gone");
    }
    *slot = Some(tx);
}

fn publish(mut fresh: Vec<AppAudioSession>) {
    sort_system_sounds_first(&mut fresh);
    // The level meter moves all the time and is not drawn here.
    for s in &mut fresh {
        s.peak = 0.0;
    }
    let Ok(mut snapshot) = SNAPSHOT.lock() else {
        return;
    };
    // Rows must not jump under the pointer when an app pauses: known apps keep their place.
    if let Some(old) = snapshot.as_ref() {
        fresh.sort_by_key(|s| {
            old.iter()
                .position(|o| o.key == s.key)
                .unwrap_or(usize::MAX)
        });
    }
    if snapshot.as_ref() != Some(&fresh) {
        *snapshot = Some(fresh);
        drop(snapshot);
        glass_powertools::glass_island_mixer_updated();
    }
}

/// Reads the sessions again; the Island is woken if anything changed.
pub(crate) fn refresh() {
    send(Job::Read);
}

fn with_sessions<R>(f: impl FnOnce(&[AppAudioSession]) -> R) -> R {
    let guard = SNAPSHOT.lock().ok();
    f(guard
        .as_ref()
        .and_then(|g| g.as_deref())
        .unwrap_or_default())
}

/// A copy for drawing, so the worker is not held up for a whole frame.
fn sessions_copy() -> Vec<AppAudioSession> {
    with_sessions(<[_]>::to_vec)
}

fn update_session(key: &str, f: impl FnOnce(&mut AppAudioSession)) {
    if let Ok(mut guard) = SNAPSHOT.lock() {
        if let Some(s) = guard.iter_mut().flatten().find(|s| s.key == key) {
            f(s);
        }
    }
}

fn viewport_h(count: usize) -> f32 {
    if count == 0 {
        return EMPTY_H;
    }
    (count as f32).min(VISIBLE_ROWS) * ROW_PITCH - ROW_GAP
}

fn max_scroll(count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    (count as f32 * ROW_PITCH - ROW_GAP - viewport_h(count)).max(0.0)
}

/// Height of the expanded Island while it shows the list.
pub(crate) fn expanded_height() -> f32 {
    CHROME_H + HEADER_H + HEADER_GAP + viewport_h(with_sessions(<[_]>::len))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerHit {
    /// The volume track of the row drawn at this position.
    Slider(usize),
    Mute(usize),
}

pub(crate) struct MixerStyle<'a> {
    pub tokens: &'a DesignTokens,
    pub lang: UiLang,
    pub fg: D2D1_COLOR_F,
    pub fg_secondary: D2D1_COLOR_F,
    pub card: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub light: &'a dyn Fn(MixerHit) -> ControlLight,
}

/// What the last frame drew for one app: the hit areas refer to it by position.
struct Row {
    key: String,
    track: D2D_RECT_F,
}

struct Drag {
    key: String,
    track: D2D_RECT_F,
    value: f32,
}

pub(crate) struct Mixer {
    pub scroll: Spring,
    rows: Vec<Row>,
    drag: Option<Drag>,
    /// The last frame was drawn right to left.
    rtl: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            scroll: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            rows: Vec::new(),
            drag: None,
            rtl: false,
        }
    }
}

impl Mixer {
    pub fn rewind(&mut self) {
        self.scroll.snap(0.0);
        self.drag = None;
    }

    /// Moves by whole wheel notches (positive is up). `true` when the list has to move.
    pub fn scroll_notches(&mut self, notches: i32, animate: bool) -> bool {
        let max = max_scroll(with_sessions(<[_]>::len));
        let target = (self.scroll.target - notches as f32 * ROW_PITCH).clamp(0.0, max);
        if (target - self.scroll.target).abs() < 0.5 {
            return false;
        }
        if animate {
            self.scroll.set_target(target);
        } else {
            self.scroll.snap(target);
        }
        true
    }

    /// A press on a slider starts a drag and sets the volume under the pointer.
    pub fn press(&mut self, hit: MixerHit, x: f32) -> bool {
        let MixerHit::Slider(i) = hit else {
            return false;
        };
        let Some(row) = self.rows.get(i) else {
            return false;
        };
        self.drag = Some(Drag {
            key: row.key.clone(),
            track: row.track,
            value: -1.0,
        });
        self.drag_to(x);
        true
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// `true` when the volume under the pointer changed.
    pub fn drag_to(&mut self, x: f32) -> bool {
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        let value = compact_slider_value_at(drag.track, x, self.rtl);
        if (value - drag.value).abs() < 0.005 {
            return false;
        }
        drag.value = value;
        update_session(&drag.key, |s| {
            s.volume = value;
            s.muted &= value <= 0.001;
        });
        send(Job::Volume(drag.key.clone(), value));
        true
    }

    pub fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn click(&mut self, hit: MixerHit) {
        let MixerHit::Mute(i) = hit else {
            return;
        };
        let Some(row) = self.rows.get(i) else {
            return;
        };
        let mut muted = false;
        update_session(&row.key, |s| {
            s.muted = !s.muted;
            muted = s.muted;
        });
        send(Job::Mute(row.key.clone(), muted));
    }

    /// Draws the list into `body` and returns its hit areas.
    pub fn draw(
        &mut self,
        surface: &GfxSurface,
        body: D2D_RECT_F,
        style: &MixerStyle,
    ) -> Vec<(D2D_RECT_F, MixerHit)> {
        let rtl = style.lang.is_rtl();
        self.rtl = rtl;
        let type_scale = &style.tokens.typography;
        let radius = concentric_radius(R_HERO, CARD_INSET);
        let width = body.right - body.left;
        let mut hits = Vec::new();
        self.rows.clear();

        text(
            surface,
            style.lang.t("sound.app_mixer"),
            type_scale.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
            rect(
                leading(body, rtl, 4.0, width - 8.0),
                body.top,
                body.top + HEADER_H,
            ),
            style.fg,
        );

        let loaded = SNAPSHOT.lock().map(|g| g.is_some()).unwrap_or(false);
        let sessions = sessions_copy();
        let sessions = sessions.as_slice();
        'list: {
            let top = body.top + HEADER_H + HEADER_GAP;
            let view = D2D_RECT_F {
                left: body.left,
                top,
                right: body.right,
                bottom: (top + viewport_h(sessions.len())).min(body.bottom),
            };
            if sessions.is_empty() {
                let key = if loaded {
                    "sound.no_active_apps"
                } else {
                    "common.loading"
                };
                fill_round(surface, view, radius, style.card);
                text(
                    surface,
                    style.lang.t(key),
                    type_scale.body,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rtl,
                    view,
                    style.fg_secondary,
                );
                break 'list;
            }

            let max = max_scroll(sessions.len());
            if self.scroll.target > max {
                self.scroll.snap(max);
            }
            // SAFETY: balanced by `PopAxisAlignedClip` below; nothing in between returns early.
            unsafe {
                surface
                    .d2d_ctx
                    .PushAxisAlignedClip(&view, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            for (i, s) in sessions.iter().enumerate() {
                let y = view.top + i as f32 * ROW_PITCH - self.scroll.value;
                let card = D2D_RECT_F {
                    left: view.left,
                    top: y,
                    right: view.right,
                    bottom: y + ROW_H,
                };
                let track_x = leading(card, rtl, 48.0, width - 48.0 - BUTTON - 22.0);
                let track = rect(track_x, y + 27.0, y + 41.0);
                self.rows.push(Row {
                    key: s.key.clone(),
                    track,
                });
                if card.bottom <= view.top || card.top >= view.bottom {
                    continue;
                }
                fill_round(surface, card, radius, style.card);

                let dragged = self
                    .drag
                    .as_ref()
                    .filter(|d| d.key == s.key)
                    .map(|d| d.value);
                let value = dragged.unwrap_or(s.volume);
                // A read that left before the drag must not flash the mute back.
                let muted = s.muted && dragged.is_none_or(|v| v <= 0.001);

                let name = if s.is_system_sounds {
                    style.lang.t("sound.system_sounds")
                } else {
                    s.name.as_str()
                };
                let badge = leading(card, rtl, 10.0, BADGE);
                let cy = y + ROW_H * 0.5;
                let color = cal_notif_app_color(name);
                if let Ok(brush) = surface.get_or_create_brush(color) {
                    // SAFETY: called between `BeginDraw` and `EndDraw` of this surface.
                    unsafe {
                        surface.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (badge.0 + badge.1) * 0.5,
                                    y: cy,
                                },
                                radiusX: BADGE * 0.5,
                                radiusY: BADGE * 0.5,
                            },
                            &brush,
                        );
                    }
                }
                let initial: String = name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect())
                    .unwrap_or_default();
                text(
                    surface,
                    &initial,
                    type_scale.body,
                    FontWeight::Bold,
                    TextAlign::Center,
                    false,
                    rect(badge, cy - BADGE * 0.5, cy + BADGE * 0.5),
                    contrasting_text_on(color),
                );
                text(
                    surface,
                    name,
                    type_scale.secondary,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                    rect(track_x, y + 5.0, y + 24.0),
                    if muted { style.fg_secondary } else { style.fg },
                );
                draw_compact_precision_slider(surface, track, value, muted, style.tokens, 1.0, rtl);

                let button = rect(
                    leading(card, rtl, width - BUTTON - 10.0, BUTTON),
                    cy - BUTTON * 0.5,
                    cy + BUTTON * 0.5,
                );
                let light = (style.light)(MixerHit::Mute(i));
                let drawn = light.draw_fill(
                    surface,
                    button,
                    BUTTON * 0.5,
                    style.card,
                    style.card_hover,
                    style.tokens,
                    1.0,
                );
                light.draw_glint(surface, drawn, BUTTON * 0.5, style.tokens, 1.0);
                let ink = if muted { style.tokens.danger } else { style.fg };
                if let Err(e) = draw_vec_speaker(
                    surface,
                    (button.left + button.right) * 0.5,
                    cy,
                    13.0,
                    ink,
                    muted,
                ) {
                    log_msg(LogLevel::Debug, "island", &format!("speaker glyph: {e}"));
                }

                // Clipped to the list, so a half hidden row cannot be hit outside it.
                for (mut r, hit) in [(track, MixerHit::Slider(i)), (button, MixerHit::Mute(i))] {
                    r.top = r.top.max(view.top);
                    r.bottom = r.bottom.min(view.bottom);
                    if r.bottom > r.top {
                        hits.push((r, hit));
                    }
                }
            }
            // SAFETY: matches the push above.
            unsafe {
                surface.d2d_ctx.PopAxisAlignedClip();
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_keeps_only_the_last_volume_of_each_app() {
        let jobs = vec![
            Job::Volume("a".into(), 0.1),
            Job::Read,
            Job::Volume("b".into(), 0.5),
            Job::Mute("a".into(), true),
            Job::Volume("a".into(), 0.9),
        ];
        assert_eq!(
            coalesce(jobs),
            vec![
                Job::Volume("b".into(), 0.5),
                Job::Mute("a".into(), true),
                Job::Volume("a".into(), 0.9),
            ]
        );
    }

    #[test]
    fn the_list_grows_to_a_cap() {
        assert_eq!(viewport_h(0), EMPTY_H);
        assert_eq!(viewport_h(2), 2.0 * ROW_PITCH - ROW_GAP);
        assert_eq!(viewport_h(20), viewport_h(4));
        assert_eq!(max_scroll(2), 0.0);
        assert!(max_scroll(6) > 0.0);
    }
}
