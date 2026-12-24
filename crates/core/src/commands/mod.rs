//! Local-first command infrastructure.
//!
//! Problem solved: a locally committed user operation must not be
//! reported as failed because background sync/delivery failed later.
//!
//! Ownership:
//! - `Command` defines typed intent + promise + mutation.
//! - `CommandExecutor` owns execution lifecycle and outcome normalization.
//! - `Repository`/`Store` own transaction + publication.
//! - `Outbox` owns durable delivery-intent records (enqueue only here).
//!
//! Hard-to-bypass rules:
//! - Consumers execute through `CommandExecutor::execute`.
//! - Handlers mutate only inside the transaction passed by executor.
//! - Executor is the only place that turns commit/enqueue/sync errors into
//!   `CommandOutcome`.
//! - After local commit succeeds, delivery failures cannot produce a
//!   rejected/failed command outcome.

mod contract;
mod executor;
mod outbox;

pub use contract::{
    CommandCategory, CommandFailure, CommandId, CommandOutcome, DeliveryState, LocalCommit,
    MutationError, Rejection, RejectionKind,
};
pub use executor::{AllowAllScopeAuthority, Command, CommandContext, CommandEffect, CommandExecutor, CommandScope, Mutation, ScopeAuthority};
pub use outbox::{DeliveryIntent, Outbox, OutboxError, OutboxRecord};

#[cfg(test)]
mod tests;
