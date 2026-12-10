//! Sample-only bootstrap: in-memory starter data and a fake remote.

use super::{RemoteData, RemoteFuture};
use sample_domain::{Bookmark, Lesson, Profile};
use sample_storage::MemoryStore;
use std::sync::Arc;

/// Sample seed store (fixture data for the sample app only).
pub(crate) fn seeded_store() -> Arc<MemoryStore> {
    Arc::new(MemoryStore::seeded(
        None,
        Some(Profile {
            id: "u1".to_string(),
            name: "Amina".to_string(),
        }),
        vec![
            Lesson {
                id: "a".to_string(),
                title: "Lesson a".to_string(),
            },
            Lesson {
                id: "b".to_string(),
                title: "Lesson b".to_string(),
            },
        ],
        vec![Bookmark {
            lesson_id: "b".to_string(),
        }],
    ))
}

pub(crate) struct DemoRemote;

impl RemoteData for DemoRemote {
    fn fetch_profile(&self) -> RemoteFuture<Profile> {
        Box::pin(async {
            Ok(Profile {
                id: "u1".to_string(),
                name: "Amina".to_string(),
            })
        })
    }

    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>> {
        Box::pin(async {
            Ok(vec![
                Lesson {
                    id: "a".to_string(),
                    title: "Lesson a".to_string(),
                },
                Lesson {
                    id: "b".to_string(),
                    title: "Lesson b".to_string(),
                },
                Lesson {
                    id: "c".to_string(),
                    title: "Lesson c".to_string(),
                },
            ])
        })
    }
}
