# UI Render Recipe (reusable, strict)

Status: draft (code-backed by `crates/app-model/src/ui/`).

## Why
This is the single recipe for rendering screens/sections/actions so behavior is consistent across apps and agents. Do not invent per-screen ad-hoc state machines.

## Core rule
Render from typed state only. Never from raw errors, never from string parsing in UI, never from guessed network state.

## Screen composition
1. Build each section independently with `section_view(&QueryState<T>)` (or `section_view_with` for host classification).
2. Build screen with `screen_view(vec![NamedSectionView { ... }])`.
3. Render chrome from `ScreenChrome`, but still render sections independently.

```rust
use app_model::ui::{screen_view, section_view, NamedSectionView, ScreenChrome};

let screen = screen_view(vec![
    NamedSectionView { name: "header".into(), view: section_view(&header_query.snapshot()) },
    NamedSectionView { name: "content".into(), view: section_view(&content_query.snapshot()) },
]);
// screen.chrome is summary only; section views own local rendering.
```

## Section mapping (must follow)

- `LoadingInitial` => shaped skeleton/placeholder (only when no usable data).
- `Content{..}` => render data always. If `syncing`, show subtle indicator. If `stale/notice`, show calm notice. **Do not block, do not clear data.**
- `Empty{..}` => real empty state (not error). Use `SectionClassification::Empty(NoResults|NoData|NotConfigured)` when host knows.
- `Locked{..}` => prerequisite/selection/setup state (calm, actionable). Use `SectionClassification::Locked`.
- `Unavailable{..}` => calm unavailable/offline state from typed `problem/recovery/message_key`. No raw error. No retry button by default.

## List/pagination
- Existing rows come from `SectionView::Content`.
- Footer comes from `list_footer_view(loading_more, append_failed, end_reached)`.
- Append failure is local footer only; never clear loaded rows.

## Actions / commands
Use `ActionLifecycle` per action/form:

```rust
use app_model::ui::ActionLifecycle;
let mut action = ActionLifecycle::Idle;
// on submit:
if action.can_submit() { action = action.begin(); /* dispatch command */ }
// on outcome:
action = action.resolve(&outcome);
```

- `Idle` => enabled unless blocked.
- `Submitting` (`Busy`) => preserve input, disable only that action, no double-submit.
- `Success{delivery}` => local commit succeeded; `Enqueued` means pending sync (not failure).
- `InlineFix` => keep input, show inline fix.
- `StaleIgnored` => calm no-op/refresh-needed state.
- `Failed{problem,..}` => calm mapped failure. No auto-retry loop.

Blocked before submit: `blocked_action_view(ActionBlockReason::...)` / `ActionLifecycle::availability(Some(reason))`.
Use `ActionBlockReason::AppDefined { code_key }` for app-specific gates (e.g. reauth/permission) - core stays generic.

## Per-item optimistic sync
Use `ItemSyncView`:
- local commit enqueued => `PendingSync`
- delivery success/not needed => `Synced`
- delivery failed => `Failed{problem}` (keep item, calm)
- conflict/review => `NeedsReview`

Helpers: `item_sync_from_outcome`, `item_sync_after_delivery`.

## Forbidden behaviors (must not happen)
- Raw error string/stacktrace/internal code shown to user.
- Retry button by default / automatic retry loops.
- Clearing usable content because refresh failed.
- Full-screen error when any section has usable content.
- Spinner replacing existing content during refresh.
- Pagination append failure wiping loaded rows.
- Blocking unrelated UI for an action-local problem.
- Double-submit while action is busy.
- Treating delivery pending as failure.
- App-specific taxonomy in core (map app meanings to generic typed keys/reasons).
