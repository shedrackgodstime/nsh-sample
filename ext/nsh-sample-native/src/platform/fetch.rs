//! Generic refresh transport driver: sequence begin → fetch →
//! commit/fail over caller-supplied steps. This module knows no
//! section, type, or policy — the core-owned gated begin decides
//! offline behavior, the caller's fetch supplies the value, and
//! commit/fail are core steps. Transport sequencing only.

use std::future::Future;

/// Run one gated refresh:
/// - `begin` Err means core already failed the snapshot honestly
///   (e.g. offline) — stop, caller succeeds (see snapshot).
/// - fetch Err → `fail(token, msg)`, caller succeeds (the query
///   snapshot carries the failure, like sync refresh semantics).
/// - fetch Ok → `commit(value)`; a commit Err also fails the
///   query with that message and is returned to the caller.
pub(crate) async fn run<T, Fut, Commit, Fail>(
    begin: Result<u64, String>,
    fetch: Fut,
    commit: Commit,
    fail: Fail,
) -> Result<(), String>
where
    Fut: Future<Output = Result<T, String>>,
    Commit: FnOnce(T) -> Result<(), String>,
    Fail: FnOnce(u64, String),
{
    let token = match begin {
        Ok(token) => token,
        Err(_) => return Ok(()),
    };
    match fetch.await {
        Ok(value) => match commit(value) {
            Ok(()) => Ok(()),
            Err(message) => {
                fail(token, message.clone());
                Err(message)
            }
        },
        Err(message) => {
            fail(token, message);
            Ok(())
        }
    }
}
