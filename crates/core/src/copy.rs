//! Every visible word the sample UI renders, owned by core and exposed
//! as an observable section like any other fact.
//!
//! Presentation renders these fields verbatim (or interpolates core data
//! between them); it never invents a label, placeholder, button or tab
//! caption. A new word is a core change + regeneration, not a TS edit.

use crate::Repository;
use crate::queries::Query;
use crate::repository::DataKey;
use sample_storage::Store;

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct UiCopy {
    pub sign_in_title: String,
    pub display_name_placeholder: String,
    pub sign_in_action: String,
    pub retry_action: String,
    pub sign_out_action: String,
    pub today_title: String,
    pub profile_title: String,
    pub new_name_placeholder: String,
    pub save_name_action: String,
    pub lessons_title: String,
    pub refresh_lessons_action: String,
    pub bookmarks_title: String,
    pub bookmark_action: String,
    pub unbookmark_action: String,
    pub debug_action: String,
    pub diagnostics_title: String,
    pub diagnostics_subtitle: String,
    pub close_action: String,
    pub tab_overview: String,
    pub tab_queries: String,
    pub tab_repository: String,
    pub tab_runtime: String,
    pub tab_events: String,
    pub tab_performance: String,
    pub current_query_state: String,
    pub push_token_registered: String,
    pub last_press_prefix: String,
    pub last_notification_prefix: String,
    pub duration_prefix: String,
    pub changed_prefix: String,
    pub query_state_profile: String,
    pub query_state_lessons: String,
    pub query_state_bookmarks: String,
    pub query_state_connectivity: String,
    pub milliseconds_unit: String,
}

impl Default for UiCopy {
    fn default() -> Self {
        UiCopy {
            sign_in_title: "Sign in".into(),
            display_name_placeholder: "Display name".into(),
            sign_in_action: "Sign in".into(),
            retry_action: "Retry".into(),
            sign_out_action: "Sign out".into(),
            today_title: "Today".into(),
            profile_title: "Profile".into(),
            new_name_placeholder: "New name".into(),
            save_name_action: "Save name".into(),
            lessons_title: "Lessons".into(),
            refresh_lessons_action: "Refresh lessons".into(),
            bookmarks_title: "Bookmarks".into(),
            bookmark_action: "Bookmark".into(),
            unbookmark_action: "Remove".into(),
            debug_action: "Debug".into(),
            diagnostics_title: "Application diagnostics".into(),
            diagnostics_subtitle: "Bounded app events; no record payloads or raw error text."
                .into(),
            close_action: "Close".into(),
            tab_overview: "Overview".into(),
            tab_queries: "Queries".into(),
            tab_repository: "Repository".into(),
            tab_runtime: "Runtime".into(),
            tab_events: "Events".into(),
            tab_performance: "Performance".into(),
            current_query_state: "Current query state".into(),
            push_token_registered: "Push token registered".into(),
            last_press_prefix: "Last press".into(),
            last_notification_prefix: "Last notification".into(),
            duration_prefix: "Duration".into(),
            changed_prefix: "Changed".into(),
            query_state_profile: "Profile".into(),
            query_state_lessons: "Lessons".into(),
            query_state_bookmarks: "Bookmarks".into(),
            query_state_connectivity: "Connectivity".into(),
            milliseconds_unit: "ms".into(),
        }
    }
}

/// The copy section is a normal query: one core-owned snapshot, loaded
/// with every other section, so presentation has no startup special case.
pub struct CopyQuery;

impl<S: Store> Query<Repository<S>, DataKey> for CopyQuery {
    type Output = UiCopy;

    fn dependencies(&self) -> Vec<DataKey> {
        Vec::new()
    }

    fn execute(&self, _repo: &Repository<S>) -> Result<Option<UiCopy>, String> {
        Ok(Some(UiCopy::default()))
    }
}
