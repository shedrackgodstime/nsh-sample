//! Pure domain models for the core proof.
//!
//! No NSH, no storage, no observation: just the app's data definitions.
//! On the other device these stay exactly as they are; only new crates
//! (ext adapter, real storage impl) get added around core.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub lesson_id: String,
}

impl Bookmark {
    pub fn for_lesson(lesson: &Lesson) -> Self {
        Bookmark {
            lesson_id: lesson.id.clone(),
        }
    }
}
