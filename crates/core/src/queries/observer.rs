//! Observation: register query definitions as maintained snapshots
//! for UI/consumer reads, plus initial load and background refresh.

use super::manager::{QueryManager, Registered};
use super::query::{ObservableQuery, Query};
use std::any::Any;
use std::sync::Arc;

impl<R, K> QueryManager<R, K>
where
    R: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    /// Observe a query definition: creates its maintained snapshot,
    /// reloads it automatically whenever any of its dependency keys
    /// is published, and returns the handle consumers subscribe to.
    /// Call once per query and clone the handle to share it.
    pub fn observe<Q>(&self, query: Q) -> ObservableQuery<Q::Output>
    where
        Q: Query<R, K> + 'static,
    {
        let handle = ObservableQuery::<Q::Output>::new();
        let definition = Arc::new(query);

        let prepare = {
            let handle = handle.clone();
            let repo = self.inner.repo.clone();
            let definition = definition.clone();
            Arc::new(move || {
                // Loader panic policy: a panicking query definition
                // becomes this query's honest Error state (previous
                // data kept) instead of propagating into the writer
                // whose commit triggered the reload.
                let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    definition.execute(&repo)
                })) {
                    Ok(r) => r,
                    Err(p) => Err(format!(
                        "query panicked: {}",
                        super::query::panic_message(&p)
                    )),
                };
                let state_message = match &result {
                    Ok(Some(data)) => definition.ready_message(data),
                    Ok(None) => definition.empty_message(),
                    Err(_) => None,
                };
                handle.compute_next(result, state_message);
            })
        };
        let activate = {
            let handle = handle.clone();
            Arc::new(move || {
                handle
                    .activate_pending()
                    .map(|n| Box::new(n) as Box<dyn Any + Send>)
            })
        };
        let notify: super::manager::Notify = {
            let handle = handle.clone();
            Arc::new(move |boxed: Box<dyn Any + Send>| {
                let notification = *boxed
                    .downcast::<super::query::Notification<Q::Output>>()
                    .expect("manager notification type mismatch");
                handle.dispatch(notification);
            })
        };

        self.inner
            .queries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Registered {
                id: handle.id(),
                keys: definition.dependencies(),
                prepare,
                activate,
                notify,
            });
        handle
    }

    /// Deregister a query: later commits no longer reload it. Its
    /// snapshot stays frozen at the last published state.
    pub fn unregister<T>(&self, query: &ObservableQuery<T>)
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        self.inner
            .queries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|r| r.id != query.id());
    }

    /// Load one query now (e.g. a parameterized query registered
    /// after `load_initial`). Registered queries also reload
    /// automatically on every commit touching their dependencies.
    pub fn load<T>(&self, query: &ObservableQuery<T>)
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        self.inner.reload_one(query.id());
    }

    /// Store-first initial load of every registered query, published
    /// as one consistent update.
    pub fn load_initial(&self) {
        let regs = self.inner.matching(None);
        self.inner.run(&regs);
    }

    /// Background refresh for one query, in full: mark refreshing
    /// (data stays visible), run `fetch`, on success commit through
    /// the repository (which publishes, reloading every dependent —
    /// including this one), on failure record the exact message on
    /// this query only. Returns `Err` only when the *commit* failed;
    /// a fetch failure is reported through the query snapshot.
    pub fn refresh<T, F, C>(
        &self,
        query: &ObservableQuery<T>,
        fetch: F,
        commit: C,
    ) -> Result<(), String>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
        F: FnOnce() -> Result<T, String>,
        C: FnOnce(&R, &T) -> Result<(), String>,
    {
        let token = query.begin_refresh();
        // Panic policy: a panicking fetch/commit is isolated to this
        // query's error state (store transaction, if any, already
        // rolled back during unwind) — never propagates to the
        // runtime caller and never leaves `refreshing` stuck.
        let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch)) {
            Ok(r) => r,
            Err(p) => Err(format!(
                "refresh fetch panicked: {}",
                super::query::panic_message(&p)
            )),
        };
        match fetched {
            Ok(value) => {
                let committed =
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        commit(&self.inner.repo, &value)
                    })) {
                        Ok(r) => r,
                        Err(p) => Err(format!(
                            "commit panicked: {}",
                            super::query::panic_message(&p)
                        )),
                    };
                match committed {
                    Ok(()) => {
                        // The commit normally published and reloaded this
                        // query already; reloading once more settles the
                        // refreshing flag even if the commit forgot to
                        // publish. Dedupe makes the repeat free.
                        self.inner.reload_one(query.id());
                        Ok(())
                    }
                    Err(message) => {
                        query.fail_refresh(token, message.clone());
                        Err(message)
                    }
                }
            }
            Err(message) => {
                query.fail_refresh(token, message);
                Ok(())
            }
        }
    }
}
