//! Generic queries over a repository: managing data reads and their
//! lifecycle. Observation (subscriptions, the change bus) is the
//! mechanism these queries use to stay current, not the responsibility.
//!
//! The reusable mechanism, independent of any app, store engine or UI:
//!
//! ```text
//! any write (user intent / background runtime)
//!   -> repository commits to store, THEN publishes changed keys
//!   -> QueryManager reloads only queries depending on those keys
//!   -> each affected query publishes ONE complete snapshot
//!      (data + status + refreshing + error) to its subscribers
//! ```
//!
//! Guarantees enforced here:
//! - Store-first: a query starts `Unresolved`; `load_initial()` publishes
//!   whatever the store already holds, per section independently.
//! - No stale subscribers: reloads always re-read the repository, and
//!   a late subscriber is replayed the current snapshot immediately.
//! - Honest states (`state.rs` has the full frozen matrix):
//!   `Unresolved` (never ran), `Loading` (running, no outcome),
//!   `Ready` (usable value, possibly while `refreshing`), `Empty`
//!   (authoritatively nothing), `Error` (failed, nothing usable).
//!   A failed refresh keeps prior data/status and records the exact
//!   error message; see `tests/lifecycle.rs` for every transition.
//! - No torn cross-section reads: multi-key changes prepare every
//!   affected query first, swap all states, and only then notify —
//!   a listener never observes one section new and another stale.
//! - No duplicate notifications: reloads reproducing the current
//!   snapshot are dropped.
//! - Supersede safety: `begin_refresh` issues a generation token; a
//!   later local commit invalidates it, so a slow refresh finishing
//!   late cannot overwrite newer state.
//!
//! One definition, two executions — read logic is never duplicated:
//!
//! |                | `execute()`            | `observe()`                   |
//! |----------------|------------------------|-------------------------------|
//! | returns        | result once            | maintained snapshot           |
//! | loading        | caller awaits          | core manages, per section     |
//! | auto-updates   | no                     | yes, on dependency changes    |
//! | typical caller | services / runtime     | UI                            |
//!
//! Usage is registering a query per section in a few lines; consumers
//! then only ever call `snapshot()` / `subscribe()` on the handle.
//!
//! ## Adopting in a project that already has storage + repository
//!
//! The host project's storage engine, record encoding and repository
//! stay untouched. This layer needs exactly two things from it:
//!
//! 1. **Loader context = its repository type `R`.** Define `Query`
//!    impls whose `execute` calls the repository's existing read
//!    methods. (Loaders are synchronous by design, for engine-thread
//!    hosts; expose a synchronous read facade/cache if the
//!    repository's reads are async.)
//! 2. **Change source = its commit notifications.** Either the
//!    repository already publishes changed keys after each commit
//!    (adapt via `ChangeSource`, translating key type + revision —
//!    see `tests/foreign.rs`), or pass our `ChangeBus` into the
//!    repository at construction and publish from its central
//!    commit path (one line). `QueryManager::new_with_source` /
//!    `::new` are the two wirings.
//!
//! The sample `Repository`/`Store` in this workspace are this app's
//! own implementations of that contract, used as test fixtures —
//! a host project substitutes its pair instead of adopting them.
//! See `tests/reuse.rs` for a complete consumer-side example against
//! a dummy repository — the same code an app writes against its real
//! repository.

pub mod change;
pub mod executor;
pub mod manager;
pub mod observer;
pub mod query;
pub mod state;

pub use self::change::{ChangeBus, ChangeSet, ChangeSource, Subscription as BusSubscription};
pub use self::manager::QueryManager;
pub use self::query::{ObservableQuery, Query, Subscription as QuerySubscription};
pub use self::state::{QueryState, Status};
