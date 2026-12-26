//! Throughput smoke for the observation pipeline (in-memory store).
//!   cargo run --release --example bench -p sample-core
//! Numbers from this device only — relative costs, not targets.

use sample_core::AppCore;
use sample_domain::{Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::Arc;
use std::time::Instant;

fn lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: id.to_string(),
    }
}

fn report(label: &str, ops: usize, elapsed: std::time::Duration) {
    let secs = elapsed.as_secs_f64();
    println!(
        "{label:<44} {ops:>7} ops  {:>8.1} ms  {:>10.0} ops/s",
        elapsed.as_millis(),
        ops as f64 / secs
    );
}

fn main() {
    let store = Arc::new(MemoryStore::seeded(
        Some(sample_domain::Session {
            user_id: "u1".to_string(),
            display_name: "Amina".to_string(),
        }),
        Some(Profile {
            id: "u1".into(),
            name: "Amina".into(),
        }),
        vec![lesson("a"), lesson("b")],
        vec![],
    ));
    let core = AppCore::new(store);
    core.load_initial();

    // One live subscriber, as a UI would hold.
    let _sub = core.observe_profile().subscribe(|_| {});
    let _sub2 = core.observe_bookmarks().subscribe(|_| {});

    let n = 20_000;
    let t = Instant::now();
    for i in 0..n {
        core.save_profile(&Profile {
            id: "u1".into(),
            name: format!("Name{i}"),
        })
        .unwrap();
    }
    report(
        "distinct profile saves (write+publish+notify)",
        n,
        t.elapsed(),
    );

    let t = Instant::now();
    for _ in 0..n {
        core.save_profile(&Profile {
            id: "u1".into(),
            name: "Name19999".into(),
        })
        .unwrap();
    }
    report("identical profile saves (deduped notify)", n, t.elapsed());

    let n2 = 10_000;
    let t = Instant::now();
    for i in 0..n2 {
        if i % 2 == 0 {
            core.bookmark_lesson("a").unwrap();
        } else {
            core.remove_bookmark("a").unwrap();
        }
    }
    report("bookmark toggles (validate+write+publish)", n2, t.elapsed());

    let n3 = 100_000;
    let t = Instant::now();
    let mut sink = 0usize;
    for _ in 0..n3 {
        sink += core
            .observe_lessons()
            .snapshot()
            .data
            .as_ref()
            .unwrap()
            .len();
    }
    report("lesson snapshot reads", n3, t.elapsed());
    println!("(snapshot sink: {sink})");
}
