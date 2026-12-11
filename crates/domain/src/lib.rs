//! Pure domain models for the core proof.
//!
//! No NSH, no storage, no observation: just the app's data definitions.
//! These types are also the wire contract: `ext` serialises them
//! generically (no hand-written snapshot DTOs), and `truth-gen` emits the
//! TypeScript declarations from the same `serde`/`schemars` metadata.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A signed-in session as stored locally. Placeholder auth in the
/// sample: created by `sign_in` with the entered display name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub user_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    pub title: String,
}

/// A lesson joined with its bookmark state — the shape lesson
/// queries publish, so presentation never decides toggle state.
///
/// The lesson fields are flattened into the wire object (`id`, `title`,
/// `bookmarked`): the view is the only shape TS receives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LessonView {
    #[serde(flatten)]
    pub lesson: Lesson,
    pub bookmarked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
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
