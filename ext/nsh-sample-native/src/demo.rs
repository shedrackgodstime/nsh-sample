//! Sample-only demo payloads: stand-ins for remote responses.
//! This module exists only so the sample app can demonstrate
//! refresh flows without a server. A real app deletes it and its
//! callers fetch real payloads in `platform/` transports — the
//! shapes they hand to core stay identical.

use sample_domain::{Lesson, Profile};

pub(crate) fn remote_profile() -> Profile {
    demo_profile("Amina")
}

fn demo_profile(name: &str) -> Profile {
    Profile {
        id: "u1".to_string(),
        name: name.to_string(),
    }
}

pub(crate) fn remote_lessons() -> Vec<Lesson> {
    vec![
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
    ]
}
