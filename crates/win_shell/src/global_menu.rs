use crate::com_guard::ComApartmentGuard;
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use windows::core::{Interface, VARIANT};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    TreeScope_Children, TreeScope_Subtree, UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId,
    UIA_InvokePatternId, UIA_MenuBarControlTypeId, UIA_MenuItemControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, PostMessageW,
    SetForegroundWindow,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalMenuItem {
    pub index: usize,
    pub title: String,
}

enum WorkerRequest {
    QueryWindow(isize),
    InvokeItem { hwnd: isize, index: usize },
    Shutdown,
}

struct WorkerHandle {
    tx: Sender<WorkerRequest>,
    join: Option<std::thread::JoinHandle<()>>,
}

/// Non-blocking, lazy-started Windows UI Automation worker that reads top-level menu bar items
/// of the active window (File, Edit, View, Help, etc.) and invokes them when clicked in the TopBar.
pub struct GlobalMenuService {
    tx: Mutex<Option<WorkerHandle>>,
    suspended: std::sync::atomic::AtomicBool,
    latest: Arc<Mutex<(isize, Vec<GlobalMenuItem>)>>,
    notify_hwnd: isize,
    notify_msg: u32,
}

impl GlobalMenuService {
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        Self {
            tx: Mutex::new(None),
            suspended: std::sync::atomic::AtomicBool::new(false),
            latest: Arc::new(Mutex::new((0isize, Vec::new()))),
            notify_hwnd,
            notify_msg,
        }
    }

    fn send_request(&self, req: WorkerRequest) {
        if self.suspended.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let Ok(mut guard) = self.tx.lock() else {
            return;
        };
        if guard.is_none() {
            let (tx, rx) = mpsc::channel::<WorkerRequest>();
            let latest_bg = Arc::clone(&self.latest);
            let notify_hwnd = self.notify_hwnd;
            let notify_msg = self.notify_msg;
            match thread::Builder::new()
                .name("glass-uia-globalmenu".into())
                .spawn(move || worker_loop(rx, latest_bg, notify_hwnd, notify_msg))
            {
                Ok(join) => {
                    *guard = Some(WorkerHandle {
                        tx,
                        join: Some(join),
                    });
                }
                Err(e) => {
                    log_msg(
                        LogLevel::Warn,
                        "global_menu",
                        &format!("UIA worker could not start: {e}"),
                    );
                }
            }
        }
        if let Some(handle) = guard.as_ref() {
            if let Err(e) = handle.tx.send(req) {
                log_msg(
                    LogLevel::Warn,
                    "global_menu",
                    &format!("UIA worker request not delivered: {e}"),
                );
            }
        }
    }

    /// Stops and joins the lazy UIA worker, if it was started.
    pub fn suspend(&self) {
        if self
            .suspended
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        let worker = self.tx.lock().ok().and_then(|mut g| g.take());
        if let Some(handle) = worker {
            if let Err(e) = handle.tx.send(WorkerRequest::Shutdown) {
                log_msg(
                    LogLevel::Warn,
                    "global_menu",
                    &format!("UIA worker stop not delivered: {e}"),
                );
            }
            if let Some(join) = handle.join {
                if join.join().is_err() {
                    log_msg(LogLevel::Warn, "global_menu", "UIA worker panicked");
                }
            }
        }
        if let Ok(mut latest) = self.latest.lock() {
            *latest = (0, Vec::new());
        }
    }

    /// Lets the next request start a fresh worker. Idempotent.
    pub fn resume(&self) {
        self.suspended
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub fn request_for_foreground(&self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(fg, Some(&mut pid));
        }
        if pid == std::process::id() {
            return;
        }
        self.send_request(WorkerRequest::QueryWindow(fg.0 as isize));
    }

    pub fn current_items(&self) -> (isize, Vec<GlobalMenuItem>) {
        self.latest
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| (0, Vec::new()))
    }

    pub fn invoke_item(&self, hwnd: isize, index: usize) {
        self.send_request(WorkerRequest::InvokeItem { hwnd, index });
    }
}

impl Drop for GlobalMenuService {
    fn drop(&mut self) {
        self.suspend();
    }
}

fn find_app_menu_bar_items(
    uia: &IUIAutomation,
    hwnd_val: isize,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElementArray> {
    unsafe {
        let root = uia.ElementFromHandle(HWND(hwnd_val as *mut _)).ok()?;
        let cond_mb = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_MenuBarControlTypeId.0),
            )
            .ok()?;

        let bars = root.FindAll(TreeScope_Subtree, &cond_mb).ok()?;
        let count = bars.Length().ok()?;

        let cond_item = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_MenuItemControlTypeId.0),
            )
            .ok()?;

        for i in 0..count {
            let Ok(bar) = bars.GetElement(i) else {
                continue;
            };
            let name = bar.CurrentName().map(|b| b.to_string()).unwrap_or_default();
            // Skip Win32 window System menu bar (top-left icon menu)
            if name.eq_ignore_ascii_case("System") {
                continue;
            }
            if let Ok(items) = bar.FindAll(TreeScope_Children, &cond_item) {
                if items.Length().unwrap_or(0) > 0 {
                    return Some(items);
                }
            }
        }
        None
    }
}

fn worker_loop(
    rx: Receiver<WorkerRequest>,
    latest: Arc<Mutex<(isize, Vec<GlobalMenuItem>)>>,
    notify_hwnd: isize,
    notify_msg: u32,
) {
    let Ok(_com) = ComApartmentGuard::init_mta() else {
        return;
    };
    unsafe {
        let Ok(uia): Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };

        let mut reqs = Vec::new();
        // Reactive, so no polling timer: `Shutdown` always gets its own wakeup and is handled
        // before anything the worker has in the same batch.
        loop {
            let Ok(first) = rx.recv() else {
                return;
            };
            reqs.push(first);
            while let Ok(newer) = rx.try_recv() {
                reqs.push(newer);
            }
            if reqs.iter().any(|r| matches!(r, WorkerRequest::Shutdown)) {
                return;
            }
            for req in reqs.drain(..) {
                match req {
                    WorkerRequest::Shutdown => break,
                    WorkerRequest::QueryWindow(hwnd_val) => {
                        let mut result = Vec::new();
                        if let Some(items) = find_app_menu_bar_items(&uia, hwnd_val) {
                            let len = items.Length().unwrap_or(0).min(8);
                            for i in 0..len {
                                if let Ok(el) = items.GetElement(i) {
                                    if let Ok(bstr) = el.CurrentName() {
                                        let clean = bstr.to_string().replace('&', "");
                                        let trimmed = clean.trim();
                                        if !trimmed.is_empty() && trimmed.len() <= 20 {
                                            result.push(GlobalMenuItem {
                                                index: i as usize,
                                                title: trimmed.to_string(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        let mut changed = false;
                        if let Ok(mut guard) = latest.lock() {
                            if *guard != (hwnd_val, result.clone()) {
                                *guard = (hwnd_val, result);
                                changed = true;
                            }
                        }
                        if changed && notify_hwnd != 0 && notify_msg != 0 {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut _),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                    WorkerRequest::InvokeItem { hwnd, index } => {
                        let target = HWND(hwnd as *mut _);
                        if !target.0.is_null() && IsWindow(target).as_bool() {
                            let cur_fg = GetForegroundWindow();
                            let cur_tid = GetCurrentThreadId();
                            let fg_tid = if !cur_fg.0.is_null() {
                                GetWindowThreadProcessId(cur_fg, None)
                            } else {
                                0
                            };
                            let tgt_tid = GetWindowThreadProcessId(target, None);
                            let attach_fg = fg_tid != 0
                                && fg_tid != cur_tid
                                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
                            let attach_tgt = tgt_tid != 0
                                && tgt_tid != cur_tid
                                && tgt_tid != fg_tid
                                && AttachThreadInput(cur_tid, tgt_tid, true).as_bool();
                            let _ = BringWindowToTop(target);
                            let _ = SetForegroundWindow(target);
                            if attach_tgt {
                                let _ = AttachThreadInput(cur_tid, tgt_tid, false);
                            }
                            if attach_fg {
                                let _ = AttachThreadInput(cur_tid, fg_tid, false);
                            }
                            thread::sleep(std::time::Duration::from_millis(30));
                        }
                        if let Some(items) = find_app_menu_bar_items(&uia, hwnd) {
                            if let Ok(el) = items.GetElement(index as i32) {
                                let mut handled = false;
                                if let Ok(pat) = el.GetCurrentPattern(UIA_ExpandCollapsePatternId) {
                                    if let Ok(ec) = pat.cast::<IUIAutomationExpandCollapsePattern>()
                                    {
                                        if ec.Expand().is_ok() {
                                            handled = true;
                                        }
                                    }
                                }
                                if !handled {
                                    if let Ok(pat) = el.GetCurrentPattern(UIA_InvokePatternId) {
                                        if let Ok(inv) = pat.cast::<IUIAutomationInvokePattern>() {
                                            if inv.Invoke().is_ok() {
                                                handled = true;
                                            }
                                        }
                                    }
                                }
                                if !handled {
                                    let _ = el.SetFocus();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_is_idempotent_and_clears_latest() {
        let svc = GlobalMenuService::start(0, 0);
        if let Ok(mut g) = svc.latest.lock() {
            *g = (
                7,
                vec![GlobalMenuItem {
                    index: 0,
                    title: "File".into(),
                }],
            );
        }
        svc.suspend();
        assert_eq!(svc.current_items(), (0, Vec::new()));
        // A second suspend is a no-op and leaves the service stopped.
        svc.suspend();
        assert_eq!(svc.current_items(), (0, Vec::new()));
        svc.resume();
    }

    #[test]
    fn requests_are_ignored_while_suspended_and_resume_restarts_lazily() {
        let svc = GlobalMenuService::start(0, 0);
        svc.suspend();
        // Must not start a worker while suspended.
        svc.send_request(WorkerRequest::QueryWindow(0));
        assert!(svc.tx.lock().unwrap().is_none());
        svc.resume();
        svc.resume();
        assert!(svc.tx.lock().unwrap().is_none(), "resume is lazy");
    }
}
