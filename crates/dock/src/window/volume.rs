//! The wheel over an icon changes the volume of that app.

use super::*;
use glass_core::LogLevel;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

/// One wheel notch.
const VOLUME_STEP: f32 = 0.05;

struct Job {
    hwnd: isize,
    item_id: String,
    windows: Vec<isize>,
    exe_paths: Vec<String>,
    notches: i32,
}

/// Newest answer of the worker: item id and level.
static ANSWER: Mutex<Option<(String, Option<f32>)>> = Mutex::new(None);

/// Started by the first turn of the wheel, then sleeps in `recv`.
fn worker() -> Option<&'static Sender<Job>> {
    static WORKER: OnceLock<Option<Sender<Job>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            let spawned = std::thread::Builder::new()
                .name("glass-dock-volume".into())
                .spawn(move || {
                    let mut next = rx.recv().ok();
                    while let Some(mut job) = next.take() {
                        // Notches that arrived during the last enumeration go in one step.
                        while let Ok(more) = rx.try_recv() {
                            if more.item_id == job.item_id {
                                job.notches += more.notches;
                            } else {
                                next = Some(more);
                                break;
                            }
                        }
                        run(job);
                        if next.is_none() {
                            next = rx.recv().ok();
                        }
                    }
                });
            match spawned {
                Ok(_) => Some(tx),
                Err(e) => {
                    log_msg(
                        LogLevel::Warn,
                        "dock",
                        &format!("volume worker did not start: {e}"),
                    );
                    None
                }
            }
        })
        .as_ref()
}

fn run(job: Job) {
    let level = glass_win_shell::step_app_audio_volume(
        &job.windows,
        &job.exe_paths,
        job.notches as f32 * VOLUME_STEP,
    );
    let Ok(mut answer) = ANSWER.lock() else {
        return;
    };
    *answer = Some((job.item_id, level));
    drop(answer);
    // SAFETY: posting to a window that is already gone only fails.
    if let Err(e) = unsafe {
        PostMessageW(
            HWND(job.hwnd as *mut _),
            WM_APP_DOCK_VOLUME_READY,
            WPARAM(0),
            LPARAM(0),
        )
    } {
        log_msg(
            LogLevel::Warn,
            "dock",
            &format!("volume answer was not delivered: {e}"),
        );
    }
}

impl DockHostState {
    pub(super) fn wheel_volume(&mut self, x_px: i32, y_px: i32, raw_delta: i16) {
        let notches = glass_gfx::wheel_slider_notches(self.dock_hwnd.0 as isize, raw_delta);
        if notches == 0 || self.menu_open || self.drag_active {
            return;
        }
        let x = px_to_dip(x_px, self.dpi);
        let y = px_to_dip(y_px, self.dpi);
        let Some(item) = self
            .model
            .hit_test_icon(x, y)
            .and_then(|i| self.model.items.get(i))
        else {
            return;
        };
        let mut exe_paths: Vec<String> = item.windows.iter().map(|w| w.exe_path.clone()).collect();
        match &item.kind {
            DockItemKind::Pinned { path, .. } => exe_paths.push(path.clone()),
            DockItemKind::RunningApp { exe_path }
            | DockItemKind::MinimizedWindow { exe_path, .. } => exe_paths.push(exe_path.clone()),
            _ => return,
        }
        exe_paths.retain(|p| !p.is_empty());
        let job = Job {
            hwnd: self.dock_hwnd.0 as isize,
            item_id: item.id.clone(),
            windows: item.windows.iter().map(|w| w.hwnd).collect(),
            exe_paths,
            notches,
        };
        if worker().is_none_or(|tx| tx.send(job).is_err()) {
            log_msg(LogLevel::Warn, "dock", "volume worker is not running");
        }
    }

    pub(super) fn show_volume_note(&mut self) {
        let answer = ANSWER.lock().ok().and_then(|mut a| a.take());
        if let Some((id, level)) = answer {
            let fill = level.unwrap_or(0.0);
            // A fresh read-out starts at its level; only further notches glide.
            if self.model.volume_note.as_ref().map(|n| &n.0) != Some(&id) {
                self.model.volume_fill.snap(fill);
            }
            self.model.volume_fill.set_target(fill);
            self.model.volume_note = Some((id, level));
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            self.mark_animating();
        }
    }
}
