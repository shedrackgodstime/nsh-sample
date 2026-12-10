//! One-off execution: the same query definitions the UI observes,
//! run once for internal logic (validation, operation inputs).
//! No state is created or maintained.

use super::manager::QueryManager;
use super::query::Query;

impl<R, K> QueryManager<R, K>
where
    R: Send + Sync + 'static,
    K: Clone + PartialEq + Send + Sync + 'static,
{
    /// Run a query once against the repository and return its
    /// result. Never subscribes, never publishes.
    pub fn execute<Q>(&self, query: Q) -> Result<Option<Q::Output>, String>
    where
        Q: Query<R, K>,
    {
        // Same panic policy as observed reloads: a panicking query
        // definition is an Err, never a caller panic.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            query.execute(&self.inner.repo)
        })) {
            Ok(r) => r,
            Err(p) => Err(format!(
                "query panicked: {}",
                super::query::panic_message(&p)
            )),
        }
    }
}
