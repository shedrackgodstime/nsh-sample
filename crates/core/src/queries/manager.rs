//! QueryManager core: owns the repository handle, bus subscription
//! and registry; routes change notifications to dependent queries
//! (prepare all → activate all → notify all). Observe/execute live
//! in `observer.rs` / `executor.rs`.

use super::change::{ChangeBus, ChangeSet, ChangeSource};
use std::any::Any;
use std::sync::{Arc, Mutex, Weak};

pub(super) type Prepare = Arc<dyn Fn() + Send + Sync>;
pub(super) type Activate = Arc<dyn Fn() -> Option<Box<dyn Any + Send>> + Send + Sync>;
pub(super) type Notify = Arc<dyn Fn(Box<dyn Any + Send>) + Send + Sync>;

pub(super) struct Registered<K> {
    pub(super) id: u64,
    pub(super) keys: Vec<K>,
    pub(super) prepare: Prepare,
    pub(super) activate: Activate,
    pub(super) notify: Notify,
}

pub(super) struct ManagerInner<R, K> {
    pub(super) repo: Arc<R>,
    pub(super) queries: Mutex<Vec<Registered<K>>>,
    // Serializes the prepare+activate phases of `run` across
    // concurrent publishers. A loader reads the repository first and
    // computes its next state second; without this lock a preempted
    // loader could swap a stale read in after a newer commit already
    // activated, making subscribers observe time go backwards.
    // Notify stays outside the lock so listeners may still write
    // other queries synchronously (see the delivery contract).
    pub(super) run_lock: Mutex<()>,
    // Erased subscription guard: keeps the change source subscribed
    // for the manager's lifetime, whatever its concrete type.
    pub(super) _bus_sub: Mutex<Option<Box<dyn Any + Send>>>,
}

/// Owns the repository handle, the change subscription and every
/// registered query. Construct once at composition; register one
/// query per displayable section.
pub struct QueryManager<R, K> {
    pub(super) inner: Arc<ManagerInner<R, K>>,
}

impl<R, K> QueryManager<R, K>
where
    R: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    /// `repo` must publish through `bus` after every successful
    /// commit (the repository contract) — then invalidation is
    /// automatic and no caller coordinates reloads by hand.
    /// Use this when the project has no change bus of its own: pass
    /// the same `ChangeBus` clone into the repository at
    /// construction and publish from its central commit path.
    pub fn new(repo: Arc<R>, bus: ChangeBus<K>) -> Self {
        Self::new_with_source(repo, &bus)
    }

    /// Subscribe to a project's existing commit notifications
    /// instead of `ChangeBus` — e.g. a repository runtime that
    /// already emits changed keys after each successful commit.
    /// The source adapter translates its keys into `K`; see
    /// `ChangeSource`.
    pub fn new_with_source<S>(repo: Arc<R>, source: &S) -> Self
    where
        S: ChangeSource<K>,
    {
        let inner = Arc::new(ManagerInner {
            repo,
            queries: Mutex::new(Vec::new()),
            run_lock: Mutex::new(()),
            _bus_sub: Mutex::new(None),
        });
        let weak: Weak<ManagerInner<R, K>> = Arc::downgrade(&inner);
        let sub = source.subscribe_changes(move |change: &ChangeSet<K>| {
            if let Some(mgr) = weak.upgrade() {
                mgr.on_change(change);
            }
        });
        *inner._bus_sub.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Box::new(sub) as Box<dyn Any + Send>);
        QueryManager { inner }
    }
}

impl<R, K> ManagerInner<R, K>
where
    R: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    pub(super) fn matching(&self, keys: Option<&[K]>) -> Vec<(Prepare, Activate, Notify)> {
        let queries = self.queries.lock().unwrap_or_else(|e| e.into_inner());
        queries
            .iter()
            .filter(|r| match keys {
                None => true,
                Some(keys) => r.keys.iter().any(|k| keys.contains(k)),
            })
            .map(|r| (r.prepare.clone(), r.activate.clone(), r.notify.clone()))
            .collect()
    }

    /// Prepare all, activate all, then notify — subscribers never
    /// observe a torn mix of new and stale sections.
    pub(super) fn run(&self, regs: &[(Prepare, Activate, Notify)]) {
        let mut pending = Vec::new();
        {
            // Prepare reads the repository, activate swaps the result
            // in. Holding `run_lock` across both makes the pair one
            // serialized step: every prepare re-reads the repository
            // only after the previous publisher has activated, so a
            // stale read can never overwrite a newer state.
            let _run = self.run_lock.lock().unwrap_or_else(|e| e.into_inner());
            for (prepare, _, _) in regs {
                prepare();
            }
            for (_, activate, notify) in regs {
                if let Some(notification) = activate() {
                    pending.push((notify.clone(), notification));
                }
            }
        }
        for (notify, notification) in pending {
            notify(notification);
        }
    }

    pub(super) fn reload_one(&self, id: u64) {
        let reg = {
            let queries = self.queries.lock().unwrap_or_else(|e| e.into_inner());
            queries
                .iter()
                .find(|r| r.id == id)
                .map(|r| (r.prepare.clone(), r.activate.clone(), r.notify.clone()))
        };
        if let Some(reg) = reg {
            self.run(std::slice::from_ref(&reg));
        }
    }

    pub(super) fn on_change(&self, change: &ChangeSet<K>) {
        let regs = self.matching(Some(&change.keys));
        self.run(&regs);
    }
}
