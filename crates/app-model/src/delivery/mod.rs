//! Durable delivery lifecycle for already-committed command intents.
//!
//! This module owns post-commit delivery only: atomic claims, attempt
//! fencing, crash recovery, acknowledgement closure, retry eligibility,
//! exhaustion, and scope disposition. It does not perform synchronization,
//! conflict resolution, transport selection, or the original command.
//!
//! Host adapters own storage atomicity/durability, transport outcome
//! classification (including what counts as completion evidence), worker
//! scheduling/wakeups, retry policy values, and receiver deduplication.

use crate::command::ScopeAuthority;

/// Structured scope captured immutably at enqueue. Never parsed from an
/// operation-id string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordScope {
    Namespace { namespace: String, generation: u64 },
    Background { lane: String },
}

impl RecordScope {
    pub fn namespace(namespace: impl Into<String>, generation: u64) -> Self {
        Self::Namespace {
            namespace: namespace.into(),
            generation,
        }
    }

    pub fn background(lane: impl Into<String>) -> Self {
        Self::Background { lane: lane.into() }
    }

    fn is_valid(&self) -> bool {
        match self {
            Self::Namespace { namespace, .. } => !namespace.trim().is_empty(),
            Self::Background { lane } => !lane.trim().is_empty(),
        }
    }
}

/// Immutable intent created by Command and preserved across attempts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryIntent {
    pub operation_id: String,
    pub command: String,
    pub payload: String,
    pub created_at_ms: i64,
    pub scope: RecordScope,
    pub ordering_lane: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimInfo {
    pub claim_token: String,
    pub worker_id: String,
    pub expires_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInfo {
    pub code: &'static str,
    pub exhausted: bool,
}

/// Durable record as stored by an adapter. Mutated only by the
/// coordinator inside a store transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRecord {
    pub intent: DeliveryIntent,
    pub sequence: u64,
    pub claim: Option<ClaimInfo>,
    pub attempt_count: u64,
    pub next_attempt_at_ms: i64,
    pub completed: bool,
    pub terminal: Option<TerminalInfo>,
    pub user_actionable_code: Option<&'static str>,
    pub last_outcome_code: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub operation_id: String,
    pub scope: RecordScope,
    pub claim_token: String,
    pub attempt_number: u64,
    pub expires_at_ms: i64,
}

/// Transaction view supplied by a host storage adapter. Records are
/// snapshots inside one adapter transaction; the coordinator performs
/// conditional logic against this snapshot and the adapter must commit
/// it atomically (or reject on conflict).
pub trait DeliveryTx {
    fn records(&self) -> Vec<StoredRecord>;
    fn insert(&mut self, record: StoredRecord) -> Result<(), ()>;
    fn replace(&mut self, record: StoredRecord) -> Result<(), ()>;
    fn remove(&mut self, operation_id: &str, scope: &RecordScope) -> Result<(), ()>;

    /// Composition scope guard (composition contract §5.6.1): an
    /// atomic conditional write on the durable scope head, executed
    /// inside the claim transaction. Returns `true` iff the head
    /// still equals `scope`'s captured generation at write time.
    ///
    /// The default returns `true` (no protection) solely to keep
    /// pre-composition standalone adapters compiling. Any adapter
    /// used under the composition spine MUST override this with a
    /// real conditional write (contract §5.3 mechanism family);
    /// the spine's reference adapter does. Default-true adapters
    /// prove Delivery lifecycle logic only.
    fn guard_scope(&mut self, _scope: &RecordScope) -> Result<bool, ()> {
        Ok(true)
    }
}

/// Host storage port. `transact` must be atomic: either every staged
/// write commits or none does. Multi-worker stores must also make
/// conditional claim transitions atomic within their concurrency domain.
pub trait DeliveryStore {
    type Tx: DeliveryTx;

    fn transact<T, F>(&self, f: F) -> Result<T, ()>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, ()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportOutcome {
    /// Remote effect applied. Completion evidence.
    Applied,
    /// Receiver accepted durable responsibility-transfer. Completion
    /// evidence only when the adapter asserts that guarantee.
    AcceptedResponsibilityTransferred,
    /// Acceptance/progress only; ownership is retained.
    Progress {
        next_attempt_at_ms: i64,
    },
    Retryable {
        code: &'static str,
        next_attempt_at_ms: i64,
    },
    /// Possible send, unknown remote outcome. Retryable only because
    /// redelivery uses the same stable identity.
    Unknown {
        code: &'static str,
        next_attempt_at_ms: i64,
    },
    Terminal {
        code: &'static str,
    },
    UserActionable {
        code: &'static str,
    },
}

impl TransportOutcome {
    fn is_completion(self) -> bool {
        matches!(
            self,
            Self::Applied | Self::AcceptedResponsibilityTransferred
        )
    }

    fn code(self) -> Option<&'static str> {
        match self {
            Self::Applied => Some("applied"),
            Self::AcceptedResponsibilityTransferred => Some("accepted_responsibility_transferred"),
            Self::Progress { .. } => Some("progress"),
            Self::Retryable { code, .. } | Self::Unknown { code, .. } => Some(code),
            Self::Terminal { code } => Some(code),
            Self::UserActionable { code } => Some(code),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionEvidence {
    Applied,
    ResponsibilityTransferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptOutcome {
    Completed,
    AlreadyCompleted,
    ProgressRecorded,
    RetryScheduled,
    Terminal,
    UserActionablePaused,
    StaleAttemptIgnored,
    ClaimLost,
    ScopeStale,
    UnknownOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionOutcome {
    Recorded,
    AlreadyCompleted,
    UnknownOperation,
    ScopeMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryError {
    Store,
    DuplicateOperation,
    InvalidScope,
    ScopeStale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryPolicy {
    pub max_attempts: u64,
}

impl Default for DeliveryPolicy {
    fn default() -> Self {
        Self { max_attempts: 5 }
    }
}

fn find_record_mut<'a>(
    records: &'a mut [StoredRecord],
    operation_id: &str,
    scope: &RecordScope,
) -> Option<&'a mut StoredRecord> {
    records
        .iter_mut()
        .find(|r| &r.intent.operation_id == operation_id && &r.intent.scope == scope)
}

fn sync_records<Tx: DeliveryTx>(
    tx: &mut Tx,
    before: &[StoredRecord],
    after: &[StoredRecord],
) -> Result<(), ()> {
    for old in before {
        if let Some(new) = after.iter().find(|r| {
            r.intent.operation_id == old.intent.operation_id && r.intent.scope == old.intent.scope
        }) {
            if new != old {
                tx.replace(new.clone())?;
            }
        }
    }
    Ok(())
}

pub struct DeliveryCoordinator<'a, S: DeliveryStore> {
    store: &'a S,
    policy: DeliveryPolicy,
    scope_authority: &'a dyn ScopeAuthority,
}

impl<'a, S: DeliveryStore> DeliveryCoordinator<'a, S> {
    pub fn new(store: &'a S, policy: DeliveryPolicy) -> Self {
        Self {
            store,
            policy,
            scope_authority: &crate::command::AllowAllScopeAuthority,
        }
    }

    pub fn with_scope_authority(mut self, scope_authority: &'a dyn ScopeAuthority) -> Self {
        self.scope_authority = scope_authority;
        self
    }

    fn scope_is_current(&self, scope: &RecordScope) -> bool {
        match scope {
            RecordScope::Namespace {
                namespace,
                generation,
            } => self
                .scope_authority
                .is_active_generation(namespace, *generation),
            RecordScope::Background { .. } => true,
        }
    }

    /// Persist a committed intent. Does not require the scope to still
    /// be current: a record committed just before a switch is retained
    /// paused rather than lost.
    pub fn enqueue(&self, intent: DeliveryIntent) -> Result<(), DeliveryError> {
        if intent.operation_id.trim().is_empty() || !intent.scope.is_valid() {
            return Err(DeliveryError::InvalidScope);
        }
        self.store
            .transact(|tx| {
                let records = tx.records();
                if records.iter().any(|r| {
                    r.intent.operation_id == intent.operation_id && r.intent.scope == intent.scope
                }) {
                    return Err(());
                }
                let sequence = records.iter().map(|r| r.sequence).max().unwrap_or(0) + 1;
                tx.insert(StoredRecord {
                    intent,
                    sequence,
                    claim: None,
                    attempt_count: 0,
                    next_attempt_at_ms: i64::MIN,
                    completed: false,
                    terminal: None,
                    user_actionable_code: None,
                    last_outcome_code: None,
                })
            })
            .map_err(|_| DeliveryError::DuplicateOperation)
    }

    pub fn inspect(
        &self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<Option<StoredRecord>, DeliveryError> {
        self.store
            .transact(|tx| {
                Ok(tx
                    .records()
                    .into_iter()
                    .find(|r| &r.intent.operation_id == operation_id && &r.intent.scope == scope))
            })
            .map_err(|_| DeliveryError::Store)
    }

    /// Atomically claim the earliest eligible record for `scope`.
    /// Attempt budget counts claims, bounding crash-loops.
    pub fn claim_next(
        &self,
        scope: &RecordScope,
        worker_id: &str,
        now_ms: i64,
        lease_expires_at_ms: i64,
    ) -> Result<Option<Claim>, DeliveryError> {
        if matches!(scope, RecordScope::Namespace { .. }) && !self.scope_is_current(scope) {
            return Err(DeliveryError::ScopeStale);
        }

        let result = self.store.transact(|tx| {
            // §5.6.1: the claim transition itself is ordered against
            // scope advance inside this transaction. A point-in-time
            // authority check above is only a fast path.
            if !tx.guard_scope(scope)? {
                return Err(());
            }
            let before = tx.records();
            let mut records = before.clone();

            loop {
                let mut changed = false;
                // Terminalize expired exhausted claims.
                for record in records.iter_mut() {
                    if record.completed
                        || record.terminal.is_some()
                        || record.user_actionable_code.is_some()
                    {
                        continue;
                    }
                    let claim_expired = record
                        .claim
                        .as_ref()
                        .is_some_and(|c| c.expires_at_ms <= now_ms);
                    if claim_expired && record.attempt_count >= self.policy.max_attempts {
                        record.claim = None;
                        record.terminal = Some(TerminalInfo {
                            code: record
                                .last_outcome_code
                                .unwrap_or("attempt_budget_exhausted"),
                            exhausted: true,
                        });
                        changed = true;
                    }
                }

                let mut candidate_indices: Vec<usize> = records
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| &r.intent.scope == scope)
                    .filter(|(_, r)| !r.completed && r.terminal.is_none())
                    .filter(|(_, r)| r.user_actionable_code.is_none())
                    .filter(|(_, r)| r.next_attempt_at_ms <= now_ms)
                    .filter(|(_, r)| r.claim.as_ref().is_none_or(|c| c.expires_at_ms <= now_ms))
                    .filter(|(_, r)| !lane_blocked(r, &records))
                    .map(|(idx, _)| idx)
                    .collect();
                candidate_indices.sort_by_key(|&idx| records[idx].sequence);

                if let Some(idx) = candidate_indices.into_iter().next() {
                    if records[idx].attempt_count >= self.policy.max_attempts {
                        // Unclaimed exhausted record (e.g. max_attempts == 0,
                        // or a crash after claim-count with no live claim).
                        records[idx].claim = None;
                        records[idx].terminal = Some(TerminalInfo {
                            code: "attempt_budget_exhausted",
                            exhausted: true,
                        });
                        sync_records(tx, &before, &records)?;
                        continue;
                    }
                    records[idx].attempt_count += 1;
                    let claim_token = format!(
                        "{}#{}",
                        records[idx].intent.operation_id, records[idx].attempt_count
                    );
                    records[idx].claim = Some(ClaimInfo {
                        claim_token: claim_token.clone(),
                        worker_id: worker_id.to_string(),
                        expires_at_ms: lease_expires_at_ms,
                    });
                    let claim = Claim {
                        operation_id: records[idx].intent.operation_id.clone(),
                        scope: records[idx].intent.scope.clone(),
                        claim_token,
                        attempt_number: records[idx].attempt_count,
                        expires_at_ms: lease_expires_at_ms,
                    };
                    sync_records(tx, &before, &records)?;
                    return Ok(Some(claim));
                }

                if changed {
                    sync_records(tx, &before, &records)?;
                }
                return Ok(None);
            }
        });
        result.map_err(|_| DeliveryError::Store)
    }

    /// Run one claimed attempt. The transport callback is invoked
    /// outside any storage transaction; host-supplied now_ms is used
    /// for all expiry/due decisions in this prototype.
    /// Standalone semantics: scope is checked at entry (the only
    /// ordering available without the composition spine). Spine
    /// hosts must use `attempt_after_initiation` after their
    /// initiation guard instead (contract §5.6.2).
    pub fn attempt<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        self.attempt_inner(claim, now_ms, transport, true)
    }

    /// Initiation-guarded attempt (composition contract §5.6.2):
    /// identical fencing to `attempt`, except there is **no**
    /// point-in-time scope recheck after the caller's initiation
    /// guard has committed. The guard commit is the linearization
    /// point; once it succeeds, the send is in-flight by definition
    /// and a later scope switch cannot retroactively abort it.
    ///
    /// `attempt` (above) keeps its standalone semantics for hosts
    /// without the composition spine: there, the pre-send scope
    /// check is the only ordering available. Composition hosts must
    /// use this entry point (via the spine's `attempt_guarded`)
    /// so the two orderings never mix silently.
    pub fn attempt_after_initiation<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        self.attempt_inner(claim, now_ms, transport, false)
    }

    fn attempt_inner<F>(
        &self,
        claim: &Claim,
        now_ms: i64,
        transport: F,
        check_scope_now: bool,
    ) -> Result<AttemptOutcome, DeliveryError>
    where
        F: FnOnce(&DeliveryIntent) -> TransportOutcome,
    {
        if check_scope_now
            && matches!(claim.scope, RecordScope::Namespace { .. })
            && !self.scope_is_current(&claim.scope)
        {
            return Ok(AttemptOutcome::ScopeStale);
        }

        // Pre-send fencing check (claim token + lease only — scope
        // currency is the caller's guard, per §5.6.2).
        let precheck = self.inspect(&claim.operation_id, &claim.scope)?;
        let Some(record) = precheck else {
            return Ok(AttemptOutcome::UnknownOperation);
        };
        if record.completed {
            return Ok(AttemptOutcome::AlreadyCompleted);
        }
        match &record.claim {
            Some(current)
                if current.claim_token == claim.claim_token && current.expires_at_ms > now_ms => {}
            _ => return Ok(AttemptOutcome::ClaimLost),
        }

        let outcome = transport(&record.intent);

        let applied = self.store.transact(|tx| {
            let before = tx.records();
            let mut records = before.clone();
            let Some(record) = find_record_mut(&mut records, &claim.operation_id, &claim.scope)
            else {
                return Ok(AttemptOutcome::UnknownOperation);
            };

            if outcome.is_completion() {
                let already = record.completed;
                record.completed = true;
                record.terminal = None;
                record.user_actionable_code = None;
                record.claim = None;
                record.last_outcome_code = outcome.code();
                sync_records(tx, &before, &records)?;
                return Ok(if already {
                    AttemptOutcome::AlreadyCompleted
                } else {
                    AttemptOutcome::Completed
                });
            }

            let fenced = record
                .claim
                .as_ref()
                .is_some_and(|c| c.claim_token == claim.claim_token);
            if !fenced {
                return Ok(AttemptOutcome::StaleAttemptIgnored);
            }

            record.last_outcome_code = outcome.code();
            let result = match outcome {
                TransportOutcome::Progress { next_attempt_at_ms } => {
                    record.claim = None;
                    record.next_attempt_at_ms = next_attempt_at_ms;
                    AttemptOutcome::ProgressRecorded
                }
                TransportOutcome::Retryable {
                    next_attempt_at_ms, ..
                }
                | TransportOutcome::Unknown {
                    next_attempt_at_ms, ..
                } => {
                    record.claim = None;
                    if record.attempt_count >= self.policy.max_attempts {
                        record.terminal = Some(TerminalInfo {
                            code: outcome.code().unwrap_or("attempt_budget_exhausted"),
                            exhausted: true,
                        });
                        AttemptOutcome::Terminal
                    } else {
                        record.next_attempt_at_ms = next_attempt_at_ms;
                        AttemptOutcome::RetryScheduled
                    }
                }
                TransportOutcome::Terminal { code } => {
                    record.claim = None;
                    record.terminal = Some(TerminalInfo {
                        code,
                        exhausted: false,
                    });
                    AttemptOutcome::Terminal
                }
                TransportOutcome::UserActionable { code } => {
                    record.claim = None;
                    record.user_actionable_code = Some(code);
                    AttemptOutcome::UserActionablePaused
                }
                TransportOutcome::Applied | TransportOutcome::AcceptedResponsibilityTransferred => {
                    unreachable!("completion handled above")
                }
            };
            sync_records(tx, &before, &records)?;
            Ok(result)
        });
        applied.map_err(|_| DeliveryError::Store)
    }

    /// Record asynchronous completion evidence (e.g. an applied ack
    /// arriving after acceptance/progress). Idempotent for retained
    /// records; ignored for purged/unknown records.
    pub fn record_completion(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        evidence: CompletionEvidence,
    ) -> Result<CompletionOutcome, DeliveryError> {
        self.store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let op_matches = records
                    .iter()
                    .any(|r| r.intent.operation_id == operation_id);
                let Some(record) = find_record_mut(&mut records, operation_id, scope) else {
                    return Ok(if op_matches {
                        CompletionOutcome::ScopeMismatch
                    } else {
                        CompletionOutcome::UnknownOperation
                    });
                };
                if record.completed {
                    return Ok(CompletionOutcome::AlreadyCompleted);
                }
                record.completed = true;
                record.terminal = None;
                record.user_actionable_code = None;
                record.claim = None;
                record.last_outcome_code = Some(match evidence {
                    CompletionEvidence::Applied => "applied",
                    CompletionEvidence::ResponsibilityTransferred => {
                        "accepted_responsibility_transferred"
                    }
                });
                sync_records(tx, &before, &records)?;
                Ok(CompletionOutcome::Recorded)
            })
            .map_err(|_| DeliveryError::Store)
    }

    /// Resume a user-actionable-paused record after the host remedy.
    pub fn resume_after_user_action(
        &self,
        operation_id: &str,
        scope: &RecordScope,
        next_attempt_at_ms: i64,
    ) -> Result<bool, DeliveryError> {
        self.store
            .transact(|tx| {
                let before = tx.records();
                let mut records = before.clone();
                let Some(record) = find_record_mut(&mut records, operation_id, scope) else {
                    return Ok(false);
                };
                if record.user_actionable_code.is_none() {
                    return Ok(false);
                }
                record.user_actionable_code = None;
                record.next_attempt_at_ms = next_attempt_at_ms;
                sync_records(tx, &before, &records)?;
                Ok(true)
            })
            .map_err(|_| DeliveryError::Store)
    }

    /// Remove a completed record at the host's retention horizon.
    /// Completion evidence after purge is ignored (see SCOPE-5).
    pub fn purge_finished(
        &self,
        operation_id: &str,
        scope: &RecordScope,
    ) -> Result<bool, DeliveryError> {
        self.store
            .transact(|tx| {
                let exists_completed = tx.records().iter().any(|r| {
                    r.intent.operation_id == operation_id && &r.intent.scope == scope && r.completed
                });
                if !exists_completed {
                    return Ok(false);
                }
                tx.remove(operation_id, scope)?;
                Ok(true)
            })
            .map_err(|_| DeliveryError::Store)
    }
}

fn lane_blocked(record: &StoredRecord, records: &[StoredRecord]) -> bool {
    let Some(lane) = &record.intent.ordering_lane else {
        return false;
    };
    records.iter().any(|other| {
        other.intent.scope == record.intent.scope
            && other.intent.ordering_lane.as_ref() == Some(lane)
            && other.sequence < record.sequence
            && !other.completed
    })
}

#[cfg(test)]
mod tests;
