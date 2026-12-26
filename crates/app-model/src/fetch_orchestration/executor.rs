//! Delegated-shape adapter (design §7.3/C14, WP8): an M8
//! session-module `DelegatedExecutor` over planner session state.
//! Not the M4 delivery adapter: the module record here is the
//! plan-store `SessionRecord` keyed by the deterministic work id.

use std::sync::Arc;

use crate::delivery::StartedReclaimPolicy;
use crate::lifecycle::{DelegationState, DelegatedExecutor, LifecycleError, WorkRecord};

use super::plan_store::{PlanError, PlanStore, PlanTx};
use super::types::{EpisodeKey, SessionRecord, SessionState};

pub struct SessionDelegatedAdapter<S: PlanStore> {
    plan_store: Arc<S>,
    worker_id: String,
}

impl<S: PlanStore> SessionDelegatedAdapter<S> {
    pub fn new(plan_store: Arc<S>, worker_id: String) -> Self {
        SessionDelegatedAdapter {
            plan_store,
            worker_id,
        }
    }

    fn session_for_work(&self, work_id: &str) -> Option<SessionRecord> {
        let prefix = format!("{work_id}:");
        self.plan_store
            .transact(|tx| {
                Ok(tx
                    .sessions()
                    .into_iter()
                    .find(|s| s.session_id.starts_with(&prefix)))
            })
            .ok()
            .flatten()
    }

    fn update_session<F: FnOnce(&mut SessionRecord)>(
        &self,
        work_id: &str,
        f: F,
    ) -> Result<Option<SessionRecord>, LifecycleError> {
        let mut updated = None;
        self.plan_store
            .transact(|tx| {
                let mut sessions = tx.sessions();
                if let Some(rec) = sessions
                    .iter_mut()
                    .find(|s| s.session_id.starts_with(&format!("{work_id}:")))
                {
                    f(rec);
                    tx.put_session(rec).map_err(|_| PlanError::Store)?;
                    updated = Some(rec.clone());
                }
                Ok::<(), PlanError>(())
            })
            .map_err(|_| LifecycleError::Store)?;
        Ok(updated)
    }
}

impl<S: PlanStore + Send + Sync> DelegatedExecutor for SessionDelegatedAdapter<S> {
    fn claim(&self, work: &WorkRecord) -> Result<(), LifecycleError> {
        // Start the session arm. Bookkeeping: the session
        // generation becomes the recorded attempt generation so
        // chunk commits fence against this claim (delegated
        // exemption: no two-write sentinel dance, §7.3).
        self.update_session(&work.work_id, |rec| {
            if matches!(rec.state, SessionState::Queued | SessionState::Paused) {
                rec.state = SessionState::Active;
            }
            rec.recorded_attempt_generation = rec.session_generation;
        })?;
        Ok(())
    }

    fn state(&self, work: &WorkRecord) -> Result<DelegationState, LifecycleError> {
        let Some(session) = self.session_for_work(&work.work_id) else {
            return Ok(DelegationState::Pending);
        };
        Ok(match session.state {
            SessionState::Active | SessionState::Verifying => DelegationState::InProgress,
            SessionState::Complete => DelegationState::Completed,
            SessionState::Failed | SessionState::Revoked => DelegationState::TerminalFailed,
            SessionState::Queued | SessionState::Paused | SessionState::Abandoned => {
                DelegationState::Pending
            }
        })
    }

    fn worker_id(&self) -> &str {
        &self.worker_id
    }

    fn abandon(&self, work: &WorkRecord) -> Result<bool, LifecycleError> {
        self.update_session(&work.work_id, |rec| {
            if !matches!(rec.state, SessionState::Complete | SessionState::Revoked) {
                rec.state = SessionState::Abandoned;
            }
        })?;
        // After abandon, this module holds no claim for the work.
        Ok(self.claimed_token(work).is_none())
    }

    fn recover_claim(&self, work: &WorkRecord) -> Result<bool, LifecycleError> {
        Ok(self
            .session_for_work(&work.work_id)
            .is_some_and(|s| s.state == SessionState::Active))
    }

    fn claimed_token(&self, work: &WorkRecord) -> Option<String> {
        self.session_for_work(&work.work_id)
            .filter(|s| s.state == SessionState::Active)
            .map(|s| format!("{}:{}", s.session_id, s.session_generation))
    }

    fn intent_policy(
        &self,
        work: &WorkRecord,
    ) -> Result<StartedReclaimPolicy, LifecycleError> {
        // Read from the durable RegistrationRecord.definition via
        // the works ledger, never from the caller (§7.3/C14).
        let episode: Option<EpisodeKey> = self
            .plan_store
            .transact(|tx| {
                Ok(tx
                    .works_ledger()
                    .into_iter()
                    .find(|e| e.work_id == work.work_id)
                    .map(|e| e.episode))
            })
            .map_err(|_| LifecycleError::Store)?;
        let Some(episode) = episode else {
            return Ok(StartedReclaimPolicy::RetainUncertain);
        };
        let reg = self
            .plan_store
            .transact(|tx| {
                Ok(tx
                    .registrations()
                    .into_iter()
                    .find(|r| r.identity == episode.identity && r.episode_nonce == episode.nonce))
            })
            .map_err(|_| LifecycleError::Store)?
            .ok_or(LifecycleError::UnknownDefinition)?;
        Ok(match &reg.definition.started_reclaim {
            Some((authority_id, declaration_version)) => {
                StartedReclaimPolicy::IdempotentDeclared {
                    authority_id: authority_id.clone(),
                    declaration_version: *declaration_version,
                }
            }
            None => StartedReclaimPolicy::RetainUncertain,
        })
    }
}
