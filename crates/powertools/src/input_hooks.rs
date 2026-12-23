//! Owner of every `WH_KEYBOARD_LL` hook in the shell.
//!
//! All of them live on one `glass-input-hooks` thread with its own message loop, so a key press
//! never waits for a UI frame (`DwmFlush`) or a slow call on the UI thread.
//!
//! - The thread exists only while at least one hook is wanted.
//! - [`set`] is synchronous: the hook is installed or removed when it returns.
//! - The hook thread never waits on the UI thread, so waiting for it cannot deadlock.
//! - Hook procedures run on the hook thread: they may only touch atomics and locks
//!   (`try_lock`), never UI-thread `thread_local!` state.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP,
};

pub(crate) type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

/// How long a caller waits for the hook thread to acknowledge a command.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    QuickLook,
    AltTab,
    Fallback,
    Layout,
    WinKey,
}

const SLOT_COUNT: usize = 5;

impl Slot {
    const fn index(self) -> usize {
        self as usize
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Installs and removes hooks; replaced by a fake in tests.
trait Backend: Clone + Send + 'static {
    fn install(&mut self, slot: Slot, proc: HookProc) -> Option<isize>;
    fn remove(&mut self, handle: isize);
}

#[derive(Clone, Copy)]
struct Win32Backend;

impl Backend for Win32Backend {
    fn install(&mut self, slot: Slot, proc: HookProc) -> Option<isize> {
        // SAFETY: `proc` is a `catch_unwind`-wrapped `extern "system"` function with static
        // lifetime; the handle is released by `remove` on this same thread.
        let installed = unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), hinst, 0)
        };
        match installed {
            Ok(hook) => Some(hook.0 as isize),
            Err(e) => {
                log_msg(
                    LogLevel::Error,
                    "input-hooks",
                    &format!("Failed to install the {slot:?} keyboard hook: {e}"),
                );
                None
            }
        }
    }

    fn remove(&mut self, handle: isize) {
        // SAFETY: `handle` was returned by `SetWindowsHookExW` and is removed exactly once.
        if let Err(e) = unsafe { UnhookWindowsHookEx(HHOOK(handle as *mut _)) } {
            // Windows drops a low-level hook on its own after a timeout.
            log_msg(
                LogLevel::Warn,
                "input-hooks",
                &format!("Failed to remove a keyboard hook: {e}"),
            );
        }
    }
}

enum Command {
    Set(Slot, Option<HookProc>),
    Reinstall,
    Stop,
}

/// Which slots hold a live hook, and whether any slot still wants one.
#[derive(Clone, Copy)]
struct Reply {
    installed: u8,
    idle: bool,
}

struct Worker {
    tx: Sender<(Command, Sender<Reply>)>,
    thread_id: u32,
    join: JoinHandle<()>,
}

impl Worker {
    fn spawn<B: Backend>(backend: B) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name("glass-input-hooks".into())
            .spawn(move || run(backend, rx, ready_tx))
            .map_err(|e| {
                log_msg(
                    LogLevel::Error,
                    "input-hooks",
                    &format!("Failed to start the hook thread: {e}"),
                );
            })
            .ok()?;
        let thread_id = ready_rx.recv_timeout(REPLY_TIMEOUT).ok()?;
        Some(Self {
            tx,
            thread_id,
            join,
        })
    }

    fn call(&self, command: Command) -> Option<Reply> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx.send((command, reply_tx)).ok()?;
        // SAFETY: Wakes the worker's `GetMessageW`; its queue exists before it reports ready.
        if let Err(e) = unsafe { PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(0)) }
        {
            log_msg(
                LogLevel::Error,
                "input-hooks",
                &format!("Failed to wake the hook thread: {e}"),
            );
        }
        match reply_rx.recv_timeout(REPLY_TIMEOUT) {
            Ok(reply) => Some(reply),
            Err(e) => {
                log_msg(
                    LogLevel::Error,
                    "input-hooks",
                    &format!("The hook thread did not answer: {e}"),
                );
                None
            }
        }
    }

    fn stop(self) {
        // Without an acknowledgement the thread may be stuck: leave it rather than hang the UI.
        if self.call(Command::Stop).is_some() && self.join.join().is_err() {
            log_msg(LogLevel::Error, "input-hooks", "The hook thread panicked");
        }
    }
}

struct Hooks<B: Backend> {
    backend: B,
    wanted: [Option<HookProc>; SLOT_COUNT],
    handles: [Option<(Slot, isize)>; SLOT_COUNT],
}

impl<B: Backend> Hooks<B> {
    fn set(&mut self, slot: Slot, proc: Option<HookProc>) {
        let i = slot.index();
        match proc {
            Some(proc) => {
                if self.handles[i].is_none() {
                    self.handles[i] = self.backend.install(slot, proc).map(|h| (slot, h));
                }
                // A failed install is forgotten so the next settings sync tries again.
                self.wanted[i] = self.handles[i].map(|_| proc);
            }
            None => {
                self.wanted[i] = None;
                if let Some((_, handle)) = self.handles[i].take() {
                    self.backend.remove(handle);
                }
            }
        }
    }

    /// Windows can silently drop a slow hook; put every wanted one back.
    fn reinstall(&mut self) {
        for i in 0..SLOT_COUNT {
            if let (Some(proc), Some((slot, handle))) = (self.wanted[i], self.handles[i]) {
                self.backend.remove(handle);
                // A failure keeps `wanted`, with a dead handle, for the next reinstall.
                let new = self.backend.install(slot, proc).unwrap_or(0);
                self.handles[i] = Some((slot, new));
            }
        }
    }

    fn remove_all(&mut self) {
        for i in 0..SLOT_COUNT {
            self.wanted[i] = None;
            if let Some((_, handle)) = self.handles[i].take() {
                self.backend.remove(handle);
            }
        }
    }

    fn reply(&self) -> Reply {
        let installed = self
            .handles
            .iter()
            .flatten()
            .fold(0, |mask, (slot, _)| mask | slot.bit());
        Reply {
            installed,
            idle: self.wanted.iter().all(Option::is_none),
        }
    }
}

fn run<B: Backend>(backend: B, rx: Receiver<(Command, Sender<Reply>)>, ready: Sender<u32>) {
    let mut msg = MSG::default();
    // SAFETY: Creates this thread's message queue and raises only this thread's priority.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        if let Err(e) = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) {
            log_msg(
                LogLevel::Warn,
                "input-hooks",
                &format!("Failed to raise the hook thread priority: {e}"),
            );
        }
        if ready.send(GetCurrentThreadId()).is_err() {
            return;
        }
    }

    let mut hooks = Hooks {
        backend,
        wanted: [None; SLOT_COUNT],
        handles: [None; SLOT_COUNT],
    };
    loop {
        while let Ok((command, reply)) = rx.try_recv() {
            let stop = matches!(command, Command::Stop);
            match command {
                Command::Set(slot, proc) => hooks.set(slot, proc),
                Command::Reinstall => hooks.reinstall(),
                Command::Stop => hooks.remove_all(),
            }
            let _ = reply.send(hooks.reply());
            if stop {
                return;
            }
        }
        // SAFETY: Standard message loop; low-level hook callbacks are delivered inside it.
        unsafe {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            DispatchMessageW(&msg);
        }
    }
    hooks.remove_all();
}

/// Caller-side state: the worker and the mirror of its installed slots.
struct Host<B: Backend> {
    backend: B,
    worker: Option<Worker>,
    installed: u8,
}

impl<B: Backend> Host<B> {
    const fn new(backend: B) -> Self {
        Self {
            backend,
            worker: None,
            installed: 0,
        }
    }

    fn set(&mut self, slot: Slot, proc: Option<HookProc>) -> bool {
        if proc.is_some() && self.worker.is_none() {
            self.worker = Worker::spawn(self.backend.clone());
        }
        let wanted = proc.is_some();
        self.dispatch(Command::Set(slot, proc));
        self.is_set(slot) == wanted
    }

    fn reinstall(&mut self) {
        self.dispatch(Command::Reinstall);
    }

    fn is_set(&self, slot: Slot) -> bool {
        self.installed & slot.bit() != 0
    }

    fn dispatch(&mut self, command: Command) {
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        let Some(reply) = worker.call(command) else {
            // A dead thread took its hooks with it: start a fresh one next time.
            if worker.join.is_finished() {
                self.worker = None;
                self.installed = 0;
            }
            return;
        };
        self.installed = reply.installed;
        if reply.idle {
            self.shutdown();
        }
    }

    fn shutdown(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop();
        }
        self.installed = 0;
    }
}

static HOST: Mutex<Host<Win32Backend>> = Mutex::new(Host::new(Win32Backend));

fn host() -> MutexGuard<'static, Host<Win32Backend>> {
    HOST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Installs (`Some`) or removes (`None`) the hook of one feature. Returns `false` on failure.
pub(crate) fn set(slot: Slot, proc: Option<HookProc>) -> bool {
    host().set(slot, proc)
}

pub(crate) fn is_set(slot: Slot) -> bool {
    host().is_set(slot)
}

/// Re-installs every active keyboard hook (after unlock or resume).
pub fn reinstall_input_hooks() {
    host().reinstall();
}

/// Removes every keyboard hook and joins the hook thread.
pub fn shutdown_input_hooks() {
    host().shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread::ThreadId;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Op {
        Install(Slot),
        Remove(isize),
    }

    #[derive(Clone, Default)]
    struct Fake {
        log: Arc<Mutex<Vec<(Op, ThreadId)>>>,
        fail: bool,
    }

    impl Fake {
        fn ops(&self) -> Vec<Op> {
            self.log.lock().unwrap().iter().map(|(op, _)| *op).collect()
        }

        fn record(&self, op: Op) -> usize {
            let mut log = self.log.lock().unwrap();
            log.push((op, std::thread::current().id()));
            log.len()
        }
    }

    impl Backend for Fake {
        fn install(&mut self, slot: Slot, _proc: HookProc) -> Option<isize> {
            let serial = self.record(Op::Install(slot));
            (!self.fail).then_some(serial as isize)
        }

        fn remove(&mut self, handle: isize) {
            self.record(Op::Remove(handle));
        }
    }

    unsafe extern "system" fn noop_proc(_: i32, _: WPARAM, _: LPARAM) -> LRESULT {
        LRESULT(0)
    }

    const PROC: Option<HookProc> = Some(noop_proc as HookProc);

    #[test]
    fn thread_starts_lazily_and_stops_with_the_last_hook() {
        let fake = Fake::default();
        let mut host = Host::new(fake.clone());
        assert!(host.set(Slot::AltTab, None));
        assert!(host.worker.is_none());

        assert!(host.set(Slot::AltTab, PROC));
        assert!(host.set(Slot::AltTab, PROC), "second enable is a no-op");
        assert!(host.is_set(Slot::AltTab));
        assert!(host.worker.is_some());

        assert!(host.set(Slot::AltTab, None));
        assert!(!host.is_set(Slot::AltTab));
        assert!(host.worker.is_none());
        assert_eq!(fake.ops(), [Op::Install(Slot::AltTab), Op::Remove(1)]);

        let caller = std::thread::current().id();
        assert!(fake.log.lock().unwrap().iter().all(|(_, t)| *t != caller));
    }

    #[test]
    fn shutdown_removes_everything_once_and_allows_restart() {
        let fake = Fake::default();
        let mut host = Host::new(fake.clone());
        host.set(Slot::WinKey, PROC);
        host.set(Slot::Layout, PROC);
        host.shutdown();
        host.shutdown();
        assert!(!host.is_set(Slot::WinKey));
        assert_eq!(
            fake.ops()[2..],
            [Op::Remove(2), Op::Remove(1)],
            "removed in slot order"
        );
        assert!(host.set(Slot::WinKey, PROC));
        host.shutdown();
    }

    #[test]
    fn reinstall_replaces_each_active_hook() {
        let fake = Fake::default();
        let mut host = Host::new(fake.clone());
        host.set(Slot::Fallback, PROC);
        host.reinstall();
        host.shutdown();
        assert_eq!(
            fake.ops(),
            [
                Op::Install(Slot::Fallback),
                Op::Remove(1),
                Op::Install(Slot::Fallback),
                Op::Remove(3),
            ]
        );
    }

    #[test]
    fn failed_install_is_reported_and_leaves_no_thread() {
        let fake = Fake {
            fail: true,
            ..Fake::default()
        };
        let mut host = Host::new(fake);
        assert!(!host.set(Slot::QuickLook, PROC));
        assert!(!host.is_set(Slot::QuickLook));
        assert!(host.worker.is_none());
    }
}
