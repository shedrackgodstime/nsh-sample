//! Module 5 — the composition spine (docs/composition-contract.md, rev. 3.1).
//!
//! This module joins the four provisionally frozen boundaries
//! (`query`, `command`, `readiness`, `delivery`) into one sealed
//! composition. It owns *joining only*: durable scope generation,
//! the bootstrap sequence, the sealed command path (in-transaction
//! atomic scope guard, request-bound receipts, canonical delivery
//! record), scope-stamped publication, and switch invalidation.
//! The internal lifecycles of the four modules are unchanged.
//!
//! # What is enforced here (not delegated to host discipline)
//!
//! - **Durable scope head.** Generations come from the store, never
//!   from a volatile counter that resets on restart (§4).
//! - **Atomic scope guard.** Every scoped command, bootstrap apply,
//!   delivery claim, and send initiation performs a conditional
//!   write on the durable head inside its transaction (§5.3). A
//!   point-in-time authority check alone is never sufficient.
//! - **Request-bound receipts.** Idempotency is answered from a
//!   receipt that binds `operation_id` to command kind + canonical
//!   request fingerprint + the original committed outcome — never
//!   from the delivery record (§5.4). Duplicates reproduce the
//!   original outcome; id reuse with a different request is a
//!   typed rejection.
//! - **One canonical delivery record**, created inside the command
//!   transaction (§5.7). No mapping copy, no thread-local context.
//! - **Scope-stamped publication.** Every publication carries the
//!   token it began under; a superseded publication is suppressed
//!   at the gate (§6.5). Scope switch invalidates snapshots to
//!   `Unresolved` under the new token before new-scope exposure.
//! - **Bootstrap ownership.** Baseline load (one consistent read
//!   snapshot, §6.4) → availability derivation → reconcile fetch →
//!   atomic apply under the guard → publish → readiness events.
//!
//! # Host obligations (declared, not hidden)
//!
//! - A `CompositionStore` adapter whose transactions are atomic and
//!   which implements the §5.3 mechanism family (conditional write
//!   / serializable / strict-2PL). Adapters without it prove logic
//!   only and must be labelled as such.
//! - A snapshot-isolated read for the baseline (§6.4), or writer
//!   fencing for the read phase.
//! - Transport + outcome classification, scheduler/wakeups,
//!   retention horizons (receipts and delivery records purge
//!   independently, §5.4), availability mapping policy.
//!
//! See `docs/composition-contract.md` for the full contract and
//! the conformance probes (§10) this module is proven against.

mod spine;
mod store;

pub use spine::{BootstrapOutcome, Composition, RemoteSnapshot, ScopeHandle, TransitionError};
pub use store::{ComposedTx, CompositionStore, Receipt, ScopeHead};

#[cfg(test)]
mod bootstrap_contract_tests;
