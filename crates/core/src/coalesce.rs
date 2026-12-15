use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

struct WorkerState<T> {
    latest: Option<T>,
    stopped: bool,
}

/// Single background worker thread with a latest-value coalescing slot.
///
/// Rapid calls to [`submit`](Self::submit) overwrite any pending value instead of
/// spawning new OS threads or queuing redundant intermediate updates.
pub struct LatestValueWorker<T: Send + 'static> {
    state: Arc<(Mutex<WorkerState<T>>, Condvar)>,
    handle: Option<thread::JoinHandle<()>>,
}

impl<T: Send + 'static> LatestValueWorker<T> {
    /// Spawns a single named background worker thread that sleeps on a kernel
    /// `Condvar` when idle (0% CPU) and invokes `handler` with the most recent value.
    pub fn spawn<F>(thread_name: &str, mut handler: F) -> Self
    where
        F: FnMut(T) + Send + 'static,
    {
        let state = Arc::new((
            Mutex::new(WorkerState {
                latest: None,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let bg = Arc::clone(&state);
        let handle = thread::Builder::new()
            .name(thread_name.to_string())
            .spawn(move || loop {
                let next_val = {
                    let Ok(guard) = bg.0.lock() else {
                        break;
                    };
                    let Ok(mut guard) = bg
                        .1
                        .wait_while(guard, |st| st.latest.is_none() && !st.stopped)
                    else {
                        break;
                    };
                    if let Some(v) = guard.latest.take() {
                        v
                    } else if guard.stopped {
                        break;
                    } else {
                        continue;
                    }
                };
                handler(next_val);
            })
            .ok();

        Self { state, handle }
    }

    /// Overwrites any pending coalesced value with `value` and wakes the worker.
    pub fn submit(&self, value: T) {
        if let Ok(mut guard) = self.state.0.lock() {
            if !guard.stopped {
                guard.latest = Some(value);
                self.state.1.notify_one();
            }
        }
    }
}

impl<T: Send + 'static> Drop for LatestValueWorker<T> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.stopped = true;
            self.state.1.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Pure interval check used by [`EventThrottle::allow`].
#[inline]
pub const fn should_allow_event(now_ms: u64, last_ms: u64, min_interval_ms: u64) -> bool {
    last_ms == 0 || now_ms.saturating_sub(last_ms) >= min_interval_ms
}

/// Lock-free monotonic millisecond throttle for high-frequency event streams.
pub struct EventThrottle {
    last_ms: AtomicU64,
    min_interval_ms: u64,
}

impl EventThrottle {
    pub const fn new(min_interval_ms: u64) -> Self {
        Self {
            last_ms: AtomicU64::new(0),
            min_interval_ms,
        }
    }

    /// Returns `true` and records `now_ms` if at least `min_interval_ms` have elapsed
    /// since the last allowed event (or if no event has been recorded yet).
    pub fn allow(&self, now_ms: u64) -> bool {
        let mut prev = self.last_ms.load(Ordering::Relaxed);
        loop {
            if !should_allow_event(now_ms, prev, self.min_interval_ms) {
                return false;
            }
            let next = now_ms.max(1);
            match self.last_ms.compare_exchange_weak(
                prev,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(actual) => prev = actual,
            }
        }
    }

    pub fn reset(&self) {
        self.last_ms.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn latest_value_worker_coalesces_burst_to_final_value() {
        let (started_tx, started_rx) = mpsc::channel::<u32>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let processed = Arc::new(Mutex::new(Vec::<u32>::new()));
        let proc_bg = Arc::clone(&processed);

        let worker = LatestValueWorker::spawn("test-coalesce", move |val: u32| {
            if val == 0 {
                let _ = started_tx.send(val);
                let _ = release_rx.recv_timeout(Duration::from_secs(2));
            }
            if let Ok(mut g) = proc_bg.lock() {
                g.push(val);
            }
        });

        worker.submit(0);
        assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)), Ok(0));

        // While worker is busy on 0, burst 1..=20 into the latest-value slot.
        for v in 1..=20 {
            worker.submit(v);
        }
        let _ = release_tx.send(());
        drop(worker);

        let vals = processed.lock().unwrap();
        assert_eq!(vals.first().copied(), Some(0));
        assert_eq!(vals.last().copied(), Some(20));
        // Coalescing MUST collapse the 20-item burst into far fewer executions (normally 2 total: 0 and 20).
        assert!(vals.len() <= 3, "expected coalesced burst, got {:?}", *vals);
    }

    #[test]
    fn event_throttle_enforces_interval_and_allows_after_window() {
        assert!(should_allow_event(10, 0, 100));
        assert!(!should_allow_event(50, 10, 100));
        assert!(!should_allow_event(109, 10, 100));
        assert!(should_allow_event(110, 10, 100));
        assert!(!should_allow_event(5, 10, 100)); // saturating_sub = 0 < 100

        let throttle = EventThrottle::new(100);
        assert!(throttle.allow(1000));
        assert!(!throttle.allow(1000));
        assert!(!throttle.allow(1050));
        assert!(!throttle.allow(1099));
        assert!(throttle.allow(1100));
        assert!(!throttle.allow(1199));
        assert!(throttle.allow(1250));
        throttle.reset();
        assert!(throttle.allow(10));
    }
}
