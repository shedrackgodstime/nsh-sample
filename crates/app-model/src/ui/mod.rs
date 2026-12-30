//! UI presentation mapping (pure, reusable, no IO).
//!
//! # Why this exists
//!
//! Query/command cores expose typed truth, but every screen still needs to
//! answer the same rendering questions: show skeleton or content? keep stale
//! content visible? show an offline state? is this a section problem or a
//! whole-screen problem? append loading? action pending? If each screen decides
//! ad hoc, behavior drifts (spinners over usable data, scary raw errors, retry
//! loops, blocked screens, lost input).
//!
//! This module is the single, reusable mapping from domain state to UI render
//! intent. It is deliberately **pure**: no platform types, no IO, no network,
//! no widgets, no app-specific copy. Hosts/ext render the returned model.
//!
//! # Principles (offline-first, calm UX)
//!
//! - Local/cached data is shown first; stale is not an error.
//! - A refresh failure never blanks usable content.
//! - No raw errors and no default retry button.
//! - Section failures are local; whole screen is blocked only when there is no
//!   usable content to show.
//! - Commands commit locally first; delivery pending is not a failure.
//! - Pagination/append failures never erase already loaded items.
//!
//! # Examples
//!
//! ```
//! use app_model::query::{ObservableQuery, Problem, Recovery};
//! use app_model::ui::{section_view, SectionView};
//!
//! let q = ObservableQuery::<Vec<String>>::new();
//! let token = q.begin_refresh();
//! q.defer_refresh(token, Problem::OfflineNoLocalData, Recovery::AutoWhenOnline);
//! assert!(matches!(
//!     section_view(&q.snapshot()),
//!     SectionView::Unavailable { problem: Problem::OfflineNoLocalData, .. }
//! ));
//! ```

use crate::command::{CommandOutcome, DeliveryState, RejectionKind};
use crate::query::{Activity, Availability, Freshness, Problem, QueryState, Recovery};

/// Render intent for one independent UI section.
///
/// # Why
///
/// A screen is usually composed of sections that load/fail independently.
/// Mapping per section prevents one stale/failed section from blanking the rest.
///
/// # Example
///
/// ```
/// use app_model::query::QueryState;
/// use app_model::ui::{section_view, SectionView};
///
/// let s: QueryState<String> = QueryState::initial();
/// assert!(matches!(section_view(&s), SectionView::Unavailable { .. }));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionView {
    /// No usable data yet and the first load is in progress.
    ///
    /// Render a shaped skeleton/placeholder (not a blank frame, not a scary
    /// error). Use only when there is no usable cached content.
    LoadingInitial,

    /// No data shown because a prerequisite is not met (selection/permission/setup).
    ///
    /// Render a calm explanatory state with the needed action; not an error.
    Locked { reason_key: Option<String> },

    /// Authoritative empty outcome (not an error).
    ///
    /// Render an empty state with explanation and a contextual action.
    Empty {
        kind: EmptyKind,
        message_key: Option<String>,
    },

    /// Usable content exists.
    ///
    /// `stale`/`syncing`/`notice` are calm status signals; they must not hide content.
    Content {
        data_present: bool,
        stale: bool,
        syncing: bool,
        notice: Option<SectionNotice>,
        last_success_at_ms: Option<i64>,
    },

    /// No usable content can be shown for this section.
    ///
    /// Render a calm unavailable/offline state mapped from typed problem/recovery.
    /// No raw error text, no automatic retry button.
    Unavailable {
        problem: Problem,
        recovery: Recovery,
        message_key: Option<String>,
    },
}

/// Why a section is empty.
///
/// # Why
///
/// "No results for this filter" and "you haven't created anything yet" need
/// different copy and actions. Treating them as the same empty state confuses users.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyKind {
    /// There is genuinely no data yet.
    NoData,
    /// Query/filter/search returned no matches.
    NoResults,
    /// Feature/content not configured yet.
    NotConfigured,
}

/// Non-blocking notice shown alongside usable content.
///
/// # Why
///
/// Users need honest status (stale/offline/sync) without turning a usable screen
/// into an error screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionNotice {
    /// Data is usable but refresh was deferred; it will recover automatically.
    RefreshDeferred,
    /// A user-initiated action needs connectivity.
    ActionNeedsConnectivity,
    /// Local/sync state needs attention but content may still be usable.
    SyncNeedsAttention,
    /// Content is unavailable offline (used when surfaced as notice/context).
    Offline,
}

/// Whole-screen chrome decision derived from section views.
///
/// # Why
///
/// Section state is authoritative per section; screen chrome is only a summary.
/// This prevents one bad section from forcing a full-screen error when other
/// sections still have usable content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenChrome {
    /// Render sections normally (including mixed states).
    Normal,
    /// No usable content anywhere and sections are still loading.
    FullScreenLoading,
    /// No usable content anywhere because data is offline/unavailable.
    FullScreenOffline,
    /// No usable content anywhere; calm unavailable state.
    FullScreenUnavailable,
}

/// Reusable screen container.
///
/// # Why
///
/// Screens should compose section views, not invent their own top-level logic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenView {
    pub chrome: ScreenChrome,
    pub sections: Vec<NamedSectionView>,
}

/// Named section view for a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedSectionView {
    pub name: String,
    pub view: SectionView,
}

/// Footer state for paged/append lists.
///
/// # Why
///
/// Append failures must not erase already-loaded items. The footer is local state.
///
/// # Example
///
/// ```
/// use app_model::ui::{list_footer_view, ListFooterView};
/// assert_eq!(list_footer_view(false, false, true), ListFooterView::EndReached);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFooterView {
    /// No footer state.
    Hidden,
    /// Loading next page; keep existing rows visible.
    LoadingMore,
    /// Next page failed; keep rows visible and offer local retry.
    AppendFailed,
    /// No more items.
    EndReached,
}

/// Typed problem for action/sync UI (no raw error, no string heuristics).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionProblem {
    None,
    ConnectivityRequired,
    UnknownRecoverable,
    NeedsReview,
}

/// Action/command UI state.
///
/// # Why
///
/// Commands are local-commit-first and separate from M8 fetch. UI must not
/// reuse fetch retry/error patterns for commands, and must not lose user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionView {
    /// No active action.
    Idle,
    /// Action submitted/running locally or remotely; preserve input.
    Submitting,
    /// Local commit succeeded. `delivery` may still be pending/enqueued.
    Success { delivery: DeliveryState },
    /// User can fix input/action; keep input and show inline guidance.
    InlineFix {
        kind: RejectionKind,
        code_key: &'static str,
    },
    /// Precondition/stale scope; calm no-op or refresh prompt.
    StaleIgnored { code_key: &'static str },
    /// Command failed; show calm mapped message. No auto-retry loop.
    Failed {
        problem: ActionProblem,
        code_key: &'static str,
    },
}

/// Per-item optimistic/local-first sync state.
///
/// # Why
///
/// Lists often show items that are saved locally but not yet synced. This must be
/// calm and explicit, never a scary global error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSyncView {
    /// Confirmed/synced.
    Synced,
    /// Saved locally, waiting to sync.
    PendingSync,
    /// Sync failed; keep item and show calm local status.
    Failed { problem: ActionProblem },
    /// Needs user review/conflict resolution.
    NeedsReview,
}

/// Host classification hook for section states that query truth alone cannot name.
///
/// # Why
///
/// The query core knows "empty/loading/content/error-shape", but only the host
/// knows whether empty means "no data yet" vs "no search results", or whether a
/// section is locked behind a missing prerequisite. This keeps taxonomy general
/// while allowing correct UX.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionClassification {
    /// Use default mapping.
    Default,
    /// Override empty classification.
    Empty(EmptyKind),
    /// Section is locked by a prerequisite/selection/permission.
    Locked { reason_key: Option<String> },
}

/// Map a query snapshot to a reusable section view using default classification.
pub fn section_view<T>(state: &QueryState<T>) -> SectionView {
    section_view_with(state, SectionClassification::Default)
}

/// Map a query snapshot to a reusable section view with a host classification hook.
///
/// # Why
///
/// This centralizes the "stale-not-error / no-blanking / calm-offline / no-retry"
/// rules so every screen renders the same way, while letting host provide the
/// small semantic bit it owns (no-results/prerequisite/locked).
///
/// # Example
///
/// ```
/// use app_model::query::QueryState;
/// use app_model::ui::{section_view_with, EmptyKind, SectionClassification, SectionView};
///
/// let mut s: QueryState<Vec<String>> = QueryState::initial();
/// s.availability = app_model::query::Availability::Empty;
/// s.origin = app_model::query::DataOrigin::LocalCache;
/// let v = section_view_with(&s, SectionClassification::Empty(EmptyKind::NoResults));
/// assert!(matches!(v, SectionView::Empty { kind: EmptyKind::NoResults, .. }));
/// ```
pub fn section_view_with<T>(
    state: &QueryState<T>,
    classification: SectionClassification,
) -> SectionView {
    if let SectionClassification::Locked { reason_key } = classification {
        return SectionView::Locked { reason_key };
    }
    let syncing = matches!(
        state.activity,
        Activity::Refreshing | Activity::Warming | Activity::SyncingLocal
    );
    let has_data = matches!(
        state.availability,
        Availability::Full | Availability::Partial
    ) && state.data.is_some();

    if has_data {
        let stale = matches!(state.freshness, Freshness::Stale)
            || syncing
            || state.problem != Problem::None;
        let notice = match state.problem {
            Problem::RefreshDeferred | Problem::LoadDeferred => {
                Some(SectionNotice::RefreshDeferred)
            }
            Problem::OfflineNoLocalData => Some(SectionNotice::Offline),
            Problem::ActionNeedsConnectivity => Some(SectionNotice::ActionNeedsConnectivity),
            Problem::SyncNeedsAttention => Some(SectionNotice::SyncNeedsAttention),
            _ => None,
        };
        return SectionView::Content {
            data_present: true,
            stale,
            syncing,
            notice,
            last_success_at_ms: state.last_success_at_ms,
        };
    }

    match state.availability {
        Availability::Empty => SectionView::Empty {
            kind: match classification {
                SectionClassification::Empty(kind) => kind,
                _ => EmptyKind::NoData,
            },
            message_key: state.message_key.clone(),
        },
        Availability::None
            if matches!(state.activity, Activity::LoadingInitial | Activity::Warming) =>
        {
            SectionView::LoadingInitial
        }
        Availability::None => SectionView::Unavailable {
            problem: state.problem,
            recovery: state.recovery,
            message_key: state.message_key.clone(),
        },
        Availability::Full | Availability::Partial => SectionView::Unavailable {
            problem: Problem::ContentUnavailable,
            recovery: Recovery::AutoWhenOnline,
            message_key: state.message_key.clone(),
        },
    }
}

/// Derive screen chrome from already-mapped sections.
///
/// # Why
///
/// Whole-screen states are rare and should only happen when there is no usable
/// content. This keeps partial failures local.
pub fn screen_chrome(sections: &[(&str, SectionView)]) -> ScreenChrome {
    let mut any_content = false;
    let mut any_loading = false;
    let mut any_empty_or_locked = false;
    let mut any_non_offline_unavailable = false;
    let mut any_offline_unavailable = false;

    for (_, s) in sections {
        match s {
            SectionView::Content {
                data_present: true, ..
            } => any_content = true,
            SectionView::LoadingInitial => any_loading = true,
            SectionView::Empty { .. } | SectionView::Locked { .. } => any_empty_or_locked = true,
            SectionView::Unavailable {
                problem: Problem::OfflineNoLocalData,
                ..
            } => {
                any_offline_unavailable = true;
            }
            SectionView::Unavailable { .. }
            | SectionView::Content {
                data_present: false,
                ..
            } => {
                any_non_offline_unavailable = true;
            }
        }
    }

    if any_content || any_empty_or_locked {
        // Usable/resolved sections exist, or an authoritative empty/locked state exists.
        return ScreenChrome::Normal;
    }
    if sections.is_empty() {
        return ScreenChrome::FullScreenUnavailable;
    }
    if any_loading && !any_offline_unavailable && !any_non_offline_unavailable {
        return ScreenChrome::FullScreenLoading;
    }
    if any_offline_unavailable && !any_non_offline_unavailable && !any_loading {
        return ScreenChrome::FullScreenOffline;
    }
    if any_loading {
        // Mixed loading + unavailable and no content: keep loading chrome until resolved.
        return ScreenChrome::FullScreenLoading;
    }
    ScreenChrome::FullScreenUnavailable
}

/// Build a reusable screen view from named sections.
pub fn screen_view(sections: Vec<NamedSectionView>) -> ScreenView {
    let borrowed: Vec<(&str, SectionView)> = sections
        .iter()
        .map(|s| (s.name.as_str(), s.view.clone()))
        .collect();
    let chrome = screen_chrome(&borrowed);
    ScreenView { chrome, sections }
}

/// Map list append state to footer view.
///
/// # Why
///
/// Pagination failures are local; existing rows remain visible.
pub fn list_footer_view(
    loading_more: bool,
    append_failed: bool,
    end_reached: bool,
) -> ListFooterView {
    if loading_more {
        ListFooterView::LoadingMore
    } else if append_failed {
        ListFooterView::AppendFailed
    } else if end_reached {
        ListFooterView::EndReached
    } else {
        ListFooterView::Hidden
    }
}

/// Reason an action cannot start (pre-action gate).
///
/// # Why
///
/// "Needs connection" or "missing prerequisite" must be shown only when it is a
/// real, typed block. This avoids ad-hoc string checks scattered across screens.
///
/// App-specific meanings (e.g. reauthentication/permission escalation) must map
/// to `AppDefined` with a host-owned code key; core does not name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionBlockReason {
    /// Action requires connectivity but none is available.
    ConnectivityRequired,
    /// A required prerequisite is missing (selection, permission, setup).
    PrerequisiteMissing,
    /// Action is not allowed in current state.
    NotAllowed,
    /// Host/app-defined block (e.g. reauthentication). Core stays generic.
    AppDefined { code_key: &'static str },
}

/// Whether an action control should be enabled.
///
/// # Why
///
/// Prevents inconsistent button behavior (double-submit, offline-only submit,
/// blocked action with no explanation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionAvailability {
    /// Action can be triggered now.
    Enabled,
    /// Action is running; preserve input and prevent duplicate submit.
    Busy,
    /// Action cannot start; show calm reason.
    Blocked(ActionBlockReason),
}

/// Action lifecycle state (reusable for buttons/forms/submissions).
///
/// # Why
///
/// Screens need a single lifecycle model so they don't invent their own
/// "isSubmitting/error/success" booleans with inconsistent behavior.
/// Local commit is success; pending delivery is still success-with-progress.
///
/// # Example
///
/// ```
/// use app_model::ui::{ActionLifecycle, ActionView};
///
/// let mut a = ActionLifecycle::Idle;
/// a = a.begin();
/// assert!(matches!(a, ActionLifecycle::Submitting));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionLifecycle {
    /// No action in progress.
    Idle,
    /// Submitted; preserve input and disable only this action.
    Submitting,
    /// Resolved to a final view.
    Resolved(ActionView),
}

impl ActionLifecycle {
    /// Transition to submitting. Caller should preserve user input.
    pub fn begin(self) -> Self {
        ActionLifecycle::Submitting
    }

    /// Resolve from a command outcome.
    pub fn resolve(self, outcome: &CommandOutcome) -> Self {
        ActionLifecycle::Resolved(action_view_from_outcome(outcome))
    }

    /// Reset after the user acknowledges/dismisses the outcome.
    pub fn reset(self) -> Self {
        ActionLifecycle::Idle
    }

    /// Current render view.
    pub fn view(&self) -> ActionView {
        match self {
            ActionLifecycle::Idle => ActionView::Idle,
            ActionLifecycle::Submitting => ActionView::Submitting,
            ActionLifecycle::Resolved(v) => *v,
        }
    }

    /// Whether a new submit is allowed (prevents double-submit).
    pub fn can_submit(&self) -> bool {
        !matches!(self, ActionLifecycle::Submitting)
    }

    /// Availability for the action control.
    pub fn availability(&self, block: Option<ActionBlockReason>) -> ActionAvailability {
        if matches!(self, ActionLifecycle::Submitting) {
            ActionAvailability::Busy
        } else if let Some(reason) = block {
            ActionAvailability::Blocked(reason)
        } else {
            ActionAvailability::Enabled
        }
    }
}

/// Map a command outcome to UI render intent.
///
/// # Why
///
/// Command results must be calm, typed, and local-commit-first. Delivery pending
/// is progress, not failure. Raw codes stay machine-facing; UI uses mapped keys.
pub fn command_view(outcome: &CommandOutcome) -> ActionView {
    action_view_from_outcome(outcome)
}

/// Map a final command outcome to an action view.
pub fn action_view_from_outcome(outcome: &CommandOutcome) -> ActionView {
    match outcome {
        CommandOutcome::Committed { delivery, .. } => ActionView::Success {
            delivery: *delivery,
        },
        CommandOutcome::Rejected(r) => match r.kind {
            RejectionKind::Actionable => ActionView::InlineFix {
                kind: r.kind,
                code_key: r.code,
            },
            RejectionKind::Preconditions => ActionView::StaleIgnored { code_key: r.code },
        },
        CommandOutcome::Failed(f) => ActionView::Failed {
            problem: map_command_problem(f.problem),
            code_key: f.code,
        },
    }
}

fn map_command_problem(problem: crate::command::CommandProblem) -> ActionProblem {
    match problem {
        crate::command::CommandProblem::None => ActionProblem::None,
        crate::command::CommandProblem::ConnectivityRequired => ActionProblem::ConnectivityRequired,
        crate::command::CommandProblem::NeedsReview => ActionProblem::NeedsReview,
        crate::command::CommandProblem::UnknownRecoverable => ActionProblem::UnknownRecoverable,
    }
}

/// Central typed classification for action failure codes.
///
/// # Why
///
/// Compatibility helper for legacy/manual callers. Prefer typed
/// `CommandFailure.problem`; this remains as a single boundary mapping.
pub fn classify_action_problem(code: &'static str) -> ActionProblem {
    match code {
        "network_unavailable" | "offline" | "connectivity_required" => {
            ActionProblem::ConnectivityRequired
        }
        "conflict_needs_review" | "needs_review" => ActionProblem::NeedsReview,
        _ => ActionProblem::UnknownRecoverable,
    }
}

/// Map a pre-action block reason to an action view.
///
/// # Why
///
/// Some actions cannot start (offline-only action, missing prerequisite). This is
/// not a command failure; show a calm local block and preserve input.
pub fn blocked_action_view(reason: ActionBlockReason) -> ActionView {
    match reason {
        ActionBlockReason::ConnectivityRequired => ActionView::Failed {
            problem: ActionProblem::ConnectivityRequired,
            code_key: "connectivity_required",
        },
        ActionBlockReason::PrerequisiteMissing => ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "prerequisite_missing",
        },
        ActionBlockReason::NotAllowed => ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "not_allowed",
        },
        ActionBlockReason::AppDefined { code_key } => ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key,
        },
    }
}

/// Generic pending-work/sync badge for a section or screen.
///
/// # Why
///
/// Local-first writes create pending work. Users need calm status ("syncing/pending")
/// without a blocking error modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingWorkView {
    pub pending_count: u32,
    pub failed_count: u32,
    pub needs_review_count: u32,
}

impl PendingWorkView {
    pub const fn new(pending_count: u32, failed_count: u32, needs_review_count: u32) -> Self {
        Self {
            pending_count,
            failed_count,
            needs_review_count,
        }
    }

    /// Whether to show any badge/indicator.
    pub const fn is_visible(&self) -> bool {
        self.pending_count > 0 || self.failed_count > 0 || self.needs_review_count > 0
    }
}

/// Build a pending-work badge from per-item sync states.
///
/// # Why
///
/// Screens often need a calm "syncing / needs attention" summary without
/// scanning UI state ad hoc.
pub fn pending_work_from_items(items: &[ItemSyncView]) -> PendingWorkView {
    let mut pending = 0u32;
    let mut failed = 0u32;
    let mut review = 0u32;
    for item in items {
        match item {
            ItemSyncView::PendingSync => pending += 1,
            ItemSyncView::Failed { .. } => failed += 1,
            ItemSyncView::NeedsReview => review += 1,
            ItemSyncView::Synced => {}
        }
    }
    PendingWorkView::new(pending, failed, review)
}

/// Freshness presentation hint derived from query state.
///
/// # Why
///
/// Stale data is allowed; UI should show "updated X ago / stale" consistently when
/// useful, without treating it as an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreshnessView {
    pub stale: bool,
    pub last_success_at_ms: Option<i64>,
}

pub fn freshness_view<T>(state: &QueryState<T>) -> FreshnessView {
    FreshnessView {
        stale: matches!(state.freshness, Freshness::Stale) || state.problem != Problem::None,
        last_success_at_ms: state.last_success_at_ms,
    }
}

/// Map a local command/delivery outcome to per-item optimistic sync state.
///
/// # Why
///
/// Local commit is immediate success; delivery may still be pending or fail later.
/// This keeps per-item status calm and explicit.
pub fn item_sync_from_outcome(outcome: &CommandOutcome) -> ItemSyncView {
    match outcome {
        CommandOutcome::Committed { delivery, .. } => match delivery {
            DeliveryState::NotNeeded | DeliveryState::AlreadyApplied => ItemSyncView::Synced,
            DeliveryState::Enqueued => ItemSyncView::PendingSync,
        },
        CommandOutcome::Rejected(_) => ItemSyncView::NeedsReview,
        CommandOutcome::Failed(f) => ItemSyncView::Failed {
            problem: map_command_problem(f.problem),
        },
    }
}

/// One generic content row in a section.
///
/// Rows are the frozen core→host vocabulary: hosts render `text`
/// verbatim and, when `action_id` is present, a button labelled
/// `action_label` whose press is dispatched back through the host's
/// generic intent executor. No host ever learns domain row shapes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowView {
    /// Stable per-row identity (list keying).
    pub id: String,
    /// Display text, owned by core (data-dependent copy lives in core).
    pub text: String,
    /// Opaque intent identifier for the row action, if any.
    pub action_id: Option<String>,
    /// Data-dependent action label (e.g. toggled state), if any.
    pub action_label: Option<String>,
    /// Optional navigation target for a row press (usually a
    /// parameterized section id, e.g. `detail:<id>`). When set,
    /// pressing the row emits a navigate event to the skin —
    /// navigation itself is skin-owned, never core's.
    pub nav_id: Option<String>,
}

/// The complete generic render model for one section: the reusable
/// [`SectionView`] decision plus display rows and the query's
/// user-safe message, ready for a host to render without knowing
/// the underlying data type.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SectionRenderModel {
    pub view: SectionView,
    pub rows: Vec<RowView>,
    pub message_key: Option<String>,
}

impl Default for SectionView {
    fn default() -> Self {
        SectionView::LoadingInitial
    }
}

/// The generic surface every application core exposes to frozen
/// UI hosts (ext adapters / Rust components).
///
/// Hosts depend **only** on this trait plus the generic models in
/// this module. An application implements it by registering its
/// sections/forms (opaque string ids → generic models) and
/// dispatching generic intents; adding a section or form never
/// requires changing the host. Example applications demonstrate
/// one implementation; the trait itself contains no app nouns.
pub trait UiHost: Send + Sync {
    /// Current generic render model for a section id, if known.
    fn section_model(&self, id: &str) -> Option<SectionRenderModel>;

    /// Subscribe to a section's generic render model. The
    /// listener is replayed the current model, then receives
    /// every change. The returned opaque handle unsubscribes
    /// when dropped (on the subscribing thread).
    fn subscribe_section(
        &self,
        id: &str,
        listener: Box<dyn Fn(SectionRenderModel)>,
    ) -> Option<Box<dyn std::any::Any>>;

    /// Dispatch one generic row intent (opaque action id from a
    /// section model's rows) and return its typed outcome.
    fn run_section_action(&self, action_id: &str) -> IntentOutcome;

    /// Dispatch one generic row intent asynchronously. The
    /// component owns the pending UI and spawns this future.
    /// Default wraps the synchronous [`UiHost::run_section_action`].
    fn run_section_action_async(
        &self,
        action_id: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = IntentOutcome> + 'static>> {
        let outcome = self.run_section_action(action_id);
        Box::pin(async move { outcome })
    }

    /// Generic form definition for a form id, if known. Field
    /// values are seeded from application state.
    fn form_model(&self, form_id: &str) -> Option<FormModel>;

    /// Submit a generic form; validation and per-field errors
    /// are application-owned and returned typed.
    fn submit_form(&self, form_id: &str, values: &[(String, FieldValue)]) -> FormOutcome;

    /// Commit one generic field immediately (settings pattern).
    fn set_field(&self, form_id: &str, field_id: &str, value: FieldValue) -> FormOutcome;
}

/// Build a [`SectionRenderModel`] from a query snapshot and rows
/// the host application derived from the snapshot's data.
pub fn section_render_model<T>(state: &QueryState<T>, rows: Vec<RowView>) -> SectionRenderModel {
    SectionRenderModel {
        view: section_view(state),
        rows,
        message_key: state.message_key.clone(),
    }
}

/// Typed outcome kind of a generic intent dispatch (never raw errors).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntentOutcomeKind {
    #[default]
    Success,
    InlineFix,
    StaleIgnored,
    Failed,
}

/// Typed result of one generic intent dispatch. `message_key` is
/// core-owned user-safe copy when present; hosts fall back to their
/// own generic calm copy otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentOutcome {
    pub kind: IntentOutcomeKind,
    pub message_key: Option<String>,
}

/// Generic form field kind. Hosts map each kind to the matching
/// native primitive; core owns validation and values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldKind {
    #[default]
    Text,
    Password,
    Toggle,
    /// Fixed-length one-time code (OTP/PIN).
    Code,
    /// Single-choice selection from core-owned options.
    Choice,
}

/// Generic field value transported between core and hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    Bool(bool),
}

impl Default for FieldValue {
    fn default() -> Self {
        FieldValue::Text(String::new())
    }
}

/// One option in a generic choice field (core-owned).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldOption {
    pub value: String,
    pub label: String,
}

/// One generic form field: identity, kind, and core-owned value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldModel {
    pub id: String,
    pub kind: FieldKind,
    pub value: FieldValue,
    /// Options for [`FieldKind::Choice`] (empty otherwise).
    pub options: Vec<FieldOption>,
}

/// A complete generic form definition for one form id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormModel {
    pub id: String,
    pub fields: Vec<FieldModel>,
}

/// One field-level validation error (core-owned user-safe copy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub field_id: String,
    pub message_key: String,
}

/// Typed result of a generic form submit or field commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormOutcome {
    pub kind: IntentOutcomeKind,
    pub message_key: Option<String>,
    pub field_errors: Vec<FieldError>,
}

impl FormOutcome {
    pub fn success() -> Self {
        FormOutcome {
            kind: IntentOutcomeKind::Success,
            message_key: None,
            field_errors: Vec::new(),
        }
    }

    pub fn failed() -> Self {
        FormOutcome {
            kind: IntentOutcomeKind::Failed,
            message_key: None,
            field_errors: Vec::new(),
        }
    }

    pub fn with_errors(field_errors: Vec<FieldError>) -> Self {
        FormOutcome {
            kind: IntentOutcomeKind::InlineFix,
            message_key: None,
            field_errors,
        }
    }

    pub fn from_intent(outcome: IntentOutcome) -> Self {
        FormOutcome {
            kind: outcome.kind,
            message_key: outcome.message_key,
            field_errors: Vec::new(),
        }
    }
}

impl IntentOutcome {
    pub fn success() -> Self {
        IntentOutcome {
            kind: IntentOutcomeKind::Success,
            message_key: None,
        }
    }

    pub fn inline_fix(message_key: String) -> Self {
        IntentOutcome {
            kind: IntentOutcomeKind::InlineFix,
            message_key: Some(message_key),
        }
    }

    pub fn stale_ignored() -> Self {
        IntentOutcome {
            kind: IntentOutcomeKind::StaleIgnored,
            message_key: None,
        }
    }

    pub fn failed() -> Self {
        IntentOutcome {
            kind: IntentOutcomeKind::Failed,
            message_key: None,
        }
    }
}

/// Transition per-item sync state after a delivery attempt result.
///
/// # Why
///
/// Delivery is separate from local commit; pending items may later sync or fail.
pub fn item_sync_after_delivery(success: bool, problem: ActionProblem) -> ItemSyncView {
    if success {
        ItemSyncView::Synced
    } else if matches!(problem, ActionProblem::NeedsReview) {
        ItemSyncView::NeedsReview
    } else {
        ItemSyncView::Failed { problem }
    }
}

#[cfg(test)]
mod tests;
