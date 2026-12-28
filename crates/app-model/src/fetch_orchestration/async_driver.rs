//! Optional async driver (design §1/C10, WP8): a
//! `std::thread` + `std::sync::Condvar` driver behind the
//! existing `tokio-watch` feature. No tokio `time`/`rt`
//! features are admitted or used; the synchronous
//! `Planner::turn` remains the semantics and this driver is
//! additive convenience, never required for conformance.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::lifecycle::LifecycleStore;

use super::Planner;
use super::plan_store::PlanStore;

struct DriverState {
    stop: bool,
    wake: bool,
}

pub struct AsyncDriver<
    S: PlanStore + Send + Sync + 'static,
    L: LifecycleStore + Send + Sync + 'static,
> {
    state: Arc<(Mutex<DriverState>, Condvar)>,
    handle: Option<JoinHandle<()>>,
    _planner: Arc<Planner<S, L>>,
}

impl<S: PlanStore + Send + Sync + 'static, L: LifecycleStore + Send + Sync + 'static>
    AsyncDriver<S, L>
{
    /// Spawn the driver thread: waits `interval_ms`, runs one
    /// `turn()`, repeats; `wake()` (e.g. from
    /// `request_cancellation`) cuts the wait short.
    pub fn start(planner: Arc<Planner<S, L>>, interval_ms: i64) -> Self {
        let state = Arc::new((
            Mutex::new(DriverState {
                stop: false,
                wake: false,
            }),
            Condvar::new(),
        ));
        let thread_state = state.clone();
        let thread_planner = planner.clone();
        let interval = Duration::from_millis(interval_ms.max(1) as u64);
        let handle = std::thread::spawn(move || {
            loop {
                {
                    let (lock, cvar) = &*thread_state;
                    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if st.stop {
                        break;
                    }
                    st.wake = false;
                    let (guard, _timeout) = cvar
                        .wait_timeout(st, interval)
                        .unwrap_or_else(|e| e.into_inner());
                    if guard.stop {
                        break;
                    }
                }
                let _ = thread_planner.turn();
            }
        });
        AsyncDriver {
            state,
            handle: Some(handle),
            _planner: planner,
        }
    }

    /// Wake the driver to run a turn now (cancellation path).
    pub fn wake(&self) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.wake = true;
        cvar.notify_all();
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        {
            let (lock, cvar) = &*self.state;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.stop = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl<S: PlanStore + Send + Sync + 'static, L: LifecycleStore + Send + Sync + 'static> Drop
    for AsyncDriver<S, L>
{
    fn drop(&mut self) {
        self.shutdown();
    }
}
