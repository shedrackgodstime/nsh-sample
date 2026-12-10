//! Platform capability implementations: everything in here is an
//! adapter over an NSH/platform API, implementing a port owned by
//! the Rust application.
//!
//! Rules for this directory:
//! - One file per capability (`connectivity`, `push`, …), added
//!   when a feature needs it — many exist in NSH (see
//!   nsh.dev/docs/device-and-environment, modules/nsh-extra);
//!   we adopt them one port at a time, application-owned contract first.
//! - No business logic or policy: translate platform facts/calls
//!   into application values and forward. Presentation lives in TSX.

pub mod connectivity;
pub mod push;
