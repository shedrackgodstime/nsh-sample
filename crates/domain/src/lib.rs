//! Pure domain models for the core proof.
//!
//! No NSH, no storage, no observation: just the app's data definitions.
//! On the other device these stay exactly as they are; only new crates
//! (ext adapter, real storage impl) get added around core.

/// A signed-in session as stored locally. Placeholder auth in the
/// sample: created by `sign_in` with the entered display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub user_id: String,
    pub display_name: String,
}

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

/// A lesson joined with its bookmark state — the shape lesson
/// queries publish, so presentation never decides toggle state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LessonView {
    pub lesson: Lesson,
    pub bookmarked: bool,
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
