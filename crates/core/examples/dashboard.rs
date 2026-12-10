//! Runnable timeline of the proven problem (plain cargo, no NSH):
//!   cargo run --example dashboard -p proof-core
//! Prints exactly what each section's consumer sees, step by step.

use sample_core::{AppCore, ObservableQuery, QuerySubscription, Status};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::{Arc, Mutex};

fn lesson(id: &str) -> Lesson {
    Lesson {
        id: id.to_string(),
        title: format!("Lesson {id}"),
    }
}

fn watch<T: Clone + PartialEq + Send + Sync + std::fmt::Debug + 'static>(
    label: &str,
    query: &ObservableQuery<T>,
) -> (Arc<Mutex<()>>, QuerySubscription<T>) {
    let label = label.to_string();
    let sub = query.subscribe(move |s| {
        println!(
            "  [{label}] status={:?} refreshing={} error={:?} data={:?}",
            s.status, s.refreshing, s.error, s.data
        );
    });
    (Arc::new(Mutex::new(())), sub)
}

fn main() {
    let store = Arc::new(MemoryStore::seeded(
        None,
        Some(Profile {
            id: "u1".into(),
            name: "Amina".into(),
        }),
        vec![lesson("a"), lesson("b")],
        vec![Bookmark {
            lesson_id: "b".into(),
        }],
    ));
    let core = AppCore::new(store.clone());
    core.sign_in("Amina").unwrap();

    println!("1) open: subscribe before any load");
    assert_eq!(core.observe_lessons().snapshot().status, Status::Unresolved);
    let (_k1, _s1) = watch("lessons", &core.observe_lessons());
    let (_k2, _s2) = watch("bookmarks", &core.observe_bookmarks());

    println!("2) store-first load_initial (cached data appears at once)");
    core.load_initial();

    println!("3) background refresh succeeds with new lessons");
    core.refresh_lessons(|| Ok(vec![lesson("c"), lesson("d")])).unwrap();

    println!("4) background refresh fails (network): data kept, honest error");
    core.refresh_lessons(|| Err("network unavailable: timeout".to_string()))
        .unwrap();

    println!("5) user intent: bookmark lesson c (b stays, though its lesson is gone)");
    core.bookmark_lesson("c").unwrap();

    println!("6) store write fails: caller gets the error, nothing published");
    store.set_fail_writes(true);
    match core.bookmark_lesson("d") {
        Ok(()) => println!("  UNEXPECTED SUCCESS"),
        Err(e) => println!("  bookmark_lesson -> Err: {e}"),
    }
    println!("  bookmarks snapshot now: {:?}", core.observe_bookmarks().snapshot());
}
