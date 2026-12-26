# UI State Coverage (reusable screen/section contract)

Status: working draft for review (code-backed by `crates/app-model/src/ui/`).

## Why
We need one reusable UI mapping so every app/screen/section behaves consistently (offline-first, calm, no ad-hoc spinners/errors/retry loops), whether written by humans or agents.

## Research basis (guides)
- NN/g: skeleton screens (structured loading), empty states (status + learnability + next action), errors (human/constructive/near source/preserve input).
- Material/offline-first guidance: show available content, clear offline state, don’t treat offline as generic error, local pending/sync states.
- AppMaster/Providia/React Native SME/Open Health Stack (offline-first): local-first reads, stale is not error, subtle sync/pending indicators, auto-retry/backoff for sync, manual retry only when actionable, only block truly online-only actions with clear “Needs connection”, keep usable content visible.
- State-matrix practice: per-region states (loading/empty/error/offline/stale/partial/pagination/action) composed into screen state; partial failure stays local.

## Reusable API (current)
- `section_view(&QueryState<T>) -> SectionView` / `section_view_with(..., SectionClassification)` (default + host classification hook)
- `screen_chrome(&[(&str, SectionView)]) -> ScreenChrome`
- `screen_view(Vec<NamedSectionView>) -> ScreenView`
- `list_footer_view(loading_more, append_failed, end_reached) -> ListFooterView`
- `ActionLifecycle` (`Idle -> begin() -> resolve(outcome) -> reset()`) + `action_view_from_outcome`
- `blocked_action_view(ActionBlockReason)` (typed pre-action block)
- `classify_action_problem(code)` (single central mapping; no scattered heuristics)
- `ItemSyncView` (`Synced/PendingSync/Failed{ActionProblem}/NeedsReview`)

## Scenario matrix

| Scenario | Expected UI | API coverage | Status |
|---|---|---|---|
| First load, no local data | Section/screen skeleton (shaped), no scary error | `LoadingInitial` / `FullScreenLoading` | Covered |
| Content fresh | Show content | `Content{stale:false,syncing:false}` | Covered |
| Refreshing with data | Keep content + subtle syncing | `Content{syncing:true}` | Covered |
| Refresh failed/deferred, data exists | Keep stale content + calm notice, auto recover, no retry button | `Content{stale:true, notice:RefreshDeferred}` | Covered |
| Offline, no local data | Calm offline unavailable, auto when online | `Unavailable{OfflineNoLocalData}` / `FullScreenOffline` | Covered |
| Offline, local data exists | Keep content; show offline/deferred notice | `Content + notice` | Covered |
| Authoritative empty | Empty state (not error), with next action/copy key | `Empty{NoData,...}` | Covered |
| No search/filter results | Empty state with “no results” meaning | `section_view_with(..., SectionClassification::Empty(NoResults))` | Covered (host classifies) |
| Prerequisite/permission not ready | Calm locked state | `SectionClassification::Locked` / `SectionView::Locked` | Covered |
| One section fails, others usable | Only that section unavailable; screen normal | `ScreenChrome::Normal` | Covered |
| All sections unavailable (non-offline) | Full-screen calm unavailable | `FullScreenUnavailable` | Covered |
| List append loading | Keep rows + footer spinner | `ListFooterView::LoadingMore` | Covered |
| List append failed | Keep rows + local footer retry | `ListFooterView::AppendFailed` | Covered |
| End of list | Quiet end/footer | `ListFooterView::EndReached` | Covered |
| Command submitting | Preserve input, local pending indicator | `ActionLifecycle::begin()` / `Submitting` | Covered |
| Command local commit success | Immediate success; delivery pending not failure | `ActionView::Success{delivery}` | Covered |
| Command actionable rejection | Inline fix; preserve input | `ActionView::InlineFix` | Covered |
| Command stale/precondition | Calm stale/no-op | `ActionView::StaleIgnored` | Covered |
| Command failed recoverable | Calm mapped failure; no auto-retry loop | `ActionView::Failed{problem, code_key}` | Covered |
| Connectivity-required action | Clear “needs connection” only for that action | `ActionBlockReason::ConnectivityRequired` / `ActionProblem::ConnectivityRequired` | Covered (typed) |
| Pull-to-refresh (existing content) | Keep content, subtle refresh; no full-screen loader | `Content{syncing:true}` | Covered (UI rule) |
| Optimistic create/update/delete pending sync | Show item pending/synced/failed | `ItemSyncView` | Covered (model) |
| Per-item sync conflict/needs review | Non-blocking needs-review state | `ItemSyncView::NeedsReview` | Covered (model) |
| App-defined blocked action (e.g. reauth/permission) | Calm blocked state, preserve input, host maps copy | `ActionBlockReason::AppDefined { code_key }` / `blocked_action_view` | Covered (generic) |
| Background sync status (“N pending/failed/needs review”) | Calm global/section badge | `PendingWorkView` | Covered (model) |
| Timestamp/“last updated” display | Show freshness metadata | `FreshnessView` / `last_success_at_ms` | Covered (model/policy hook) |
| Disabled action while submitting/offline-only | Local action disable + reason | `ActionLifecycle::availability` / `ActionAvailability` | Covered |

## Gaps / next improvements
1. Keep expanding real-flow conformance tests as screens are built (feed/list/detail/search/compose/settings/app-defined blocked action) — initial catalog exists in `crates/app-model/src/ui/tests.rs` and recipe in `docs/ui-render-recipe.md`.
2. Add a generic "pending work count" source adapter pattern (from outbox/delivery state) without app taxonomy.
3. Consider typed command problem metadata (so `classify_action_problem` can become a pure mapping of typed data, not code strings).
4. Add optional host helper for common empty classification (`NoResults` for search/filter contexts) while keeping core generic.
5. Keep "auth/session expired" and similar concepts out of core; represent only as generic app-defined block/problem keys.

## Forbidden UI behaviors (must not happen)
- Raw error string/stack/code shown to user.
- Default retry button/spam retry loop.
- Clearing usable content because refresh failed.
- Full-screen error when another section has usable content.
- Spinner replacing existing content during refresh/pagination.
- Blocking unrelated UI for an online-only action.
- Treating delivery pending as failure.