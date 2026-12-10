//! Platform capability implementations: everything in here is an
//! adapter over an NSH/platform API, implementing a port whose
//! types and trait live in `crates/core` (`ports.rs`).
//!
//! Rules for this directory:
//! - One file per capability (`connectivity`, `push`, …), added
//!   when a feature needs it — many exist in NSH (see
//!   nsh.dev/docs/device-and-environment, modules/nsh-extra);
//!   we adopt them one port at a time, core-owned contract first.
//! - No business logic, no policy, no copy: translate platform
//!   facts/calls into core values and forward. Decisions live in
//!   core; presentation lives in TSX.

pub mod connectivity;
pub mod fetch;
pub mod push;
