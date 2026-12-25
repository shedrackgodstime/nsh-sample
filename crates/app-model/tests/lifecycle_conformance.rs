//! Shared LifecycleStore conformance suite against the in-memory
//! adapter (SQLite adapter runs the same suite in
//! lifecycle_sqlite.rs via tests/common).

mod common;

use common::*;
use std::sync::Arc;

#[test]
fn mem_adapter_conformance_suite() {
    run_conformance_suite(|| Arc::new(MemStore::default()));
}
