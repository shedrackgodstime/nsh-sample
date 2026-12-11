//! Public application API. Hosts depend on these exports, not on the
//! internal application implementation or the host framework.

mod application;
mod composition;
pub(crate) mod demo;

pub use crate::{
    AppError, AppResult, Connectivity, DataKey, DiagnosticCategory, DiagnosticEvent,
    DiagnosticOutcome, ObservableQuery, PushNotification, PushRegistrar, PushState, QueryState,
    Status, UiCopy,
};
pub use application::{ApplicationWith, PendingRefresh, RemoteData, RemoteFuture};
pub use composition::{ComposedApp, compose_app, compose_with};
pub use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
