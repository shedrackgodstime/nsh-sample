//! TSX-facing binding surface.
//!
//! Split by ownership:
//! - this module: generic subscription plumbing (reusable).
//! - `sample`: sample-app-specific facade methods (REPLACE for a real app).

mod sample;

use nsh_core::prelude::*;

/// The one subscription path every section follows: subscribe to a
/// core query, convert each snapshot, post it to TS. Sections add
/// no variations of this — `check-boundaries.sh` enforces that this
/// helper is the only `subscribe_local` call site in this file.
pub(super) fn subscribe_section<T, S>(
    query: sample_core::app::ObservableQuery<T>,
    convert: fn(&sample_core::app::QueryState<T>) -> S,
    listener: Callback<S>,
) -> Stop
where
    T: Clone + PartialEq + Send + Sync + 'static,
    S: JsValue + 'static,
{
    let sub = query.subscribe_local(move |state| listener.post(convert(state)));
    Stop::new(move || drop(sub))
}
