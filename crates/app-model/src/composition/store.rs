//! The composition store port (contract §3, §5, §8).
//!
//! One store domain backs everything the spine touches: the durable
//! scope head, domain rows, command receipts, and delivery records.
//! Transactions are atomic: every staged write commits or none does.
//!
//! The port is deliberately small and mechanical. All policy lives
//! in the spine (`spine.rs`); the adapter only executes conditional
//! transitions atomically. An adapter must declare which §5.3
//! mechanism family it implements (conditional write / serializable
//! / strict-2PL); adapters without one prove logic only.

use crate::delivery::{RecordScope, StoredRecord};

/// The durable scope head: `{namespace, generation}` plus the
/// unscoped marker. Generations only ever move forward; clearing
/// advances the generation and marks the head unscoped so no old
/// token can become current again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeHead {
    pub namespace: Option<String>,
    pub generation: u64,
}

/// A receipt: the idempotency answer, bound to the exact request.
/// Self-contained — a duplicate's outcome is reconstructed from
/// this row alone (§5.4 reconstruction rule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub operation_id: String,
    pub command: String,
    pub request_fingerprint: String,
    /// The original committed outcome, frozen at commit time:
    /// `true` = delivery was enqueued, `false` = local-only.
    pub outcome_enqueued: bool,
    pub created_at_ms: i64,
}

/// One atomic transaction over the composition domain.
pub trait ComposedTx {
    /// Current durable scope head (read inside the transaction).
    fn scope_head(&self) -> ScopeHead;

    /// The §5.3 atomic guard: a conditional write on the head row.
    /// Returns `true` iff the head still equals `expected` at the
    /// moment the write lock is taken (the write must take the
    /// row's write lock, ordering against concurrent switches).
    /// For background lanes (`expected == None`) this is a no-op
    /// that always succeeds.
    fn guard_scope(&mut self, expected: Option<&(String, u64)>) -> Result<bool, ()>;

    /// Advance the durable generation (switch/clear). Returns the
    /// new generation. `namespace: None` marks the head unscoped.
    fn advance_scope(&mut self, namespace: Option<String>) -> Result<u64, ()>;

    /// Receipt lookup by scoped operation id.
    fn receipt(&self, operation_id: &str) -> Option<Receipt>;

    /// Persist the receipt for a committing command.
    fn put_receipt(&mut self, receipt: Receipt) -> Result<(), ()>;

    /// Insert the canonical delivery record (created inside the
    /// command transaction). Fails on duplicate scoped identity.
    fn insert_delivery(&mut self, record: StoredRecord) -> Result<(), ()>;

    /// All delivery records, for the Delivery coordinator's
    /// snapshot-based transitions inside this transaction domain.
    fn delivery_records(&self) -> Vec<StoredRecord>;

    /// Replace/insert/delete delivery records (Delivery sync step).
    fn delivery_replace(&mut self, record: StoredRecord) -> Result<(), ()>;
    fn delivery_remove(
        &mut self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<(), ()>;

    /// Domain row read/write through the transaction (host tables).
    fn domain_get(&self, key: &str) -> Option<String>;
    fn domain_put(&mut self, key: &str, value: &str) -> Result<(), ()>;

    /// Apply one bootstrap section's rows atomically (the caller
    /// holds the transaction; any error rolls back everything).
    fn apply_section(&mut self, section: &str, rows: &[(String, String)]) -> Result<(), ()>;
}

/// The composition store: one atomic domain for head, domain,
/// receipts, and delivery records.
pub trait CompositionStore {
    type Tx: ComposedTx;

    /// Run `f` in one atomic transaction: all staged writes commit
    /// together or none do. On `Err`, nothing is visible.
    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>;

    /// Read the durable scope head outside a transaction (rehydration).
    fn scope_head(&self) -> Result<ScopeHead, ()>;

    /// Read one section's rows from one consistent snapshot
    /// (§6.4): the returned rows all come from a single store
    /// snapshot. Adapters without snapshot reads must fence
    /// writers for the read instead — and say so.
    fn snapshot_section(&self, section: &str) -> Vec<(String, String)>;
}
