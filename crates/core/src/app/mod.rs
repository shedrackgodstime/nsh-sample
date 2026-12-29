//! Public application API. Hosts depend on these exports, not on the
//! internal application implementation or the host framework.

mod application;
mod composition;
pub(crate) mod demo;

pub use crate::{
    Activity, AppError, AppResult, Availability, Connectivity, DataKey, DataOrigin,
    DiagnosticModule, DiagnosticOutcome, EvidenceDetail, EvidenceKind, EvidenceRecord, Freshness,
    HostEvidence, ObservableQuery, Problem, PushNotification, PushRegistrar, PushState, QueryState,
    Recovery,
};
pub use application::{
    ApplicationWith, PendingRefresh, RemoteData, RemoteFuture, SectionSubscription,
};
pub use app_model::ui::{
    FieldError, FieldKind, FieldModel, FieldValue, FormModel, FormOutcome, IntentOutcome,
    IntentOutcomeKind, RowView, SectionNotice, SectionRenderModel, SectionView, UiHost,
};
pub use composition::{ComposedApp, compose_app, compose_with};
pub use sample_domain::{Bookmark, Lesson, LessonView, Profile, Session};
