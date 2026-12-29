//! Snapshot types crossing to TSX + conversion from core states.
//!
//! Generic contract transport only (frozen). App-specific DTOs and
//! converters live in the application core, never in this crate.

mod contract;

pub use contract::{
    ActionOutcome, ActionOutcomeKind, ActivityValue, AvailabilityValue, ProblemValue,
    RecoveryValue, SectionEnvelope,
};
