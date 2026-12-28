use super::{
    ActionBlockReason, ActionLifecycle, ActionProblem, ActionView, EmptyKind, ItemSyncView,
    ListFooterView, NamedSectionView, ScreenChrome, SectionClassification, SectionNotice,
    SectionView, action_view_from_outcome, blocked_action_view, classify_action_problem,
    item_sync_from_outcome, list_footer_view, screen_chrome, screen_view, section_view,
    section_view_with,
};
use crate::command::{
    CommandFailure, CommandId, CommandOutcome, DeliveryState, LocalCommit, Rejection,
};
use crate::query::{Activity, Availability, DataOrigin, Freshness, Problem, QueryState, Recovery};

fn state<T>(
    data: Option<T>,
    availability: Availability,
    freshness: Freshness,
    activity: Activity,
    problem: Problem,
    recovery: Recovery,
) -> QueryState<T> {
    QueryState {
        data,
        availability,
        freshness,
        activity,
        problem,
        recovery,
        last_success_at_ms: Some(123),
        origin: DataOrigin::Unknown,
        message_key: None,
    }
}

#[test]
fn usable_data_stays_visible_when_refresh_deferred() {
    let s = state(
        Some(vec![1]),
        Availability::Full,
        Freshness::Stale,
        Activity::Idle,
        Problem::RefreshDeferred,
        Recovery::AutoWhenOnline,
    );
    assert_eq!(
        section_view(&s),
        SectionView::Content {
            data_present: true,
            stale: true,
            syncing: false,
            notice: Some(SectionNotice::RefreshDeferred),
            last_success_at_ms: Some(123)
        }
    );
}

#[test]
fn refreshing_keeps_content_and_shows_syncing() {
    let s = state(
        Some("cached".to_string()),
        Availability::Full,
        Freshness::Stale,
        Activity::Refreshing,
        Problem::None,
        Recovery::None,
    );
    assert_eq!(
        section_view(&s),
        SectionView::Content {
            data_present: true,
            stale: true,
            syncing: true,
            notice: None,
            last_success_at_ms: Some(123)
        }
    );
}

#[test]
fn initial_loading_without_data_is_skeleton() {
    let s = state::<String>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::LoadingInitial,
        Problem::None,
        Recovery::None,
    );
    assert_eq!(section_view(&s), SectionView::LoadingInitial);
}

#[test]
fn offline_no_local_data_is_calm_unavailable() {
    let s = state::<String>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::Idle,
        Problem::OfflineNoLocalData,
        Recovery::AutoWhenOnline,
    );
    assert_eq!(
        section_view(&s),
        SectionView::Unavailable {
            problem: Problem::OfflineNoLocalData,
            recovery: Recovery::AutoWhenOnline,
            message_key: None
        }
    );
}

#[test]
fn empty_is_not_error() {
    let s = state::<String>(
        None,
        Availability::Empty,
        Freshness::Unknown,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    assert_eq!(
        section_view(&s),
        SectionView::Empty {
            kind: EmptyKind::NoData,
            message_key: None
        }
    );
}

#[test]
fn empty_can_be_classified_as_no_results() {
    let s = state::<Vec<String>>(
        None,
        Availability::Empty,
        Freshness::Unknown,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    assert_eq!(
        section_view_with(&s, SectionClassification::Empty(EmptyKind::NoResults)),
        SectionView::Empty {
            kind: EmptyKind::NoResults,
            message_key: None
        }
    );
}

#[test]
fn locked_section_classification_wins() {
    let s = state::<String>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::LoadingInitial,
        Problem::None,
        Recovery::None,
    );
    assert_eq!(
        section_view_with(
            &s,
            SectionClassification::Locked {
                reason_key: Some("select_project".into())
            }
        ),
        SectionView::Locked {
            reason_key: Some("select_project".into())
        }
    );
}

#[test]
fn screen_stays_normal_when_one_section_fails() {
    let sections = vec![
        (
            "header",
            SectionView::Content {
                data_present: true,
                stale: false,
                syncing: false,
                notice: None,
                last_success_at_ms: None,
            },
        ),
        (
            "feed",
            SectionView::Unavailable {
                problem: Problem::LoadDeferred,
                recovery: Recovery::AutoWhenOnline,
                message_key: None,
            },
        ),
    ];
    assert_eq!(screen_chrome(&sections), ScreenChrome::Normal);
}

#[test]
fn screen_is_loading_only_when_nothing_usable_and_all_loading() {
    let sections = vec![
        ("a", SectionView::LoadingInitial),
        ("b", SectionView::LoadingInitial),
    ];
    assert_eq!(screen_chrome(&sections), ScreenChrome::FullScreenLoading);
}

#[test]
fn screen_is_offline_when_no_content_and_offline() {
    let sections = vec![(
        "a",
        SectionView::Unavailable {
            problem: Problem::OfflineNoLocalData,
            recovery: Recovery::AutoWhenOnline,
            message_key: None,
        },
    )];
    assert_eq!(screen_chrome(&sections), ScreenChrome::FullScreenOffline);
}

#[test]
fn screen_view_builds_named_sections() {
    let sv = screen_view(vec![
        NamedSectionView {
            name: "a".into(),
            view: SectionView::LoadingInitial,
        },
        NamedSectionView {
            name: "b".into(),
            view: SectionView::Empty {
                kind: EmptyKind::NoData,
                message_key: None,
            },
        },
    ]);
    assert_eq!(sv.chrome, ScreenChrome::Normal);
    assert_eq!(sv.sections.len(), 2);
}

#[test]
fn list_footer_is_local_and_non_destructive() {
    assert_eq!(
        list_footer_view(true, false, false),
        ListFooterView::LoadingMore
    );
    assert_eq!(
        list_footer_view(false, true, false),
        ListFooterView::AppendFailed
    );
    assert_eq!(
        list_footer_view(false, false, true),
        ListFooterView::EndReached
    );
    assert_eq!(
        list_footer_view(false, false, false),
        ListFooterView::Hidden
    );
}

#[test]
fn action_lifecycle_is_idle_submitting_outcome() {
    let mut a = ActionLifecycle::Idle;
    assert_eq!(a.view(), ActionView::Idle);
    a = a.begin();
    assert_eq!(a.view(), ActionView::Submitting);
    let out = CommandOutcome::Committed {
        command: CommandId("save"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::Enqueued,
    };
    a = a.resolve(&out);
    assert_eq!(
        a.view(),
        ActionView::Success {
            delivery: DeliveryState::Enqueued
        }
    );
    a = a.reset();
    assert_eq!(a.view(), ActionView::Idle);
}

#[test]
fn command_actions_are_structural_and_calm() {
    let ok = CommandOutcome::Committed {
        command: CommandId("save"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::Enqueued,
    };
    assert_eq!(
        action_view_from_outcome(&ok),
        ActionView::Success {
            delivery: DeliveryState::Enqueued
        }
    );

    let rej = CommandOutcome::Rejected(Rejection::actionable(CommandId("save"), "bad_input"));
    assert_eq!(
        action_view_from_outcome(&rej),
        ActionView::InlineFix {
            kind: crate::command::RejectionKind::Actionable,
            code_key: "bad_input"
        }
    );

    let stale = CommandOutcome::Rejected(Rejection::precondition(CommandId("save"), "stale_scope"));
    assert_eq!(
        action_view_from_outcome(&stale),
        ActionView::StaleIgnored {
            code_key: "stale_scope"
        }
    );
}

#[test]
fn command_failure_problem_is_typed_from_command_contract() {
    // compatibility helper remains centralized
    assert_eq!(
        classify_action_problem("network_unavailable"),
        ActionProblem::ConnectivityRequired
    );

    let failed = CommandOutcome::Failed(
        CommandFailure::local_commit(CommandId("save"), "network_unavailable")
            .with_problem(crate::command::CommandProblem::ConnectivityRequired),
    );
    assert_eq!(
        action_view_from_outcome(&failed),
        ActionView::Failed {
            problem: ActionProblem::ConnectivityRequired,
            code_key: "network_unavailable"
        }
    );
}

#[test]
fn blocked_action_view_is_typed() {
    assert_eq!(
        blocked_action_view(ActionBlockReason::ConnectivityRequired),
        ActionView::Failed {
            problem: ActionProblem::ConnectivityRequired,
            code_key: "connectivity_required"
        }
    );
    assert_eq!(
        blocked_action_view(ActionBlockReason::PrerequisiteMissing),
        ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "prerequisite_missing"
        }
    );
}

#[test]
fn item_sync_view_models_optimistic_states() {
    let pending = ItemSyncView::PendingSync;
    let synced = ItemSyncView::Synced;
    let failed = ItemSyncView::Failed {
        problem: ActionProblem::ConnectivityRequired,
    };
    let review = ItemSyncView::NeedsReview;
    assert_ne!(pending, synced);
    assert_ne!(failed, review);
}

#[test]
fn blocked_action_supports_generic_app_defined_reason() {
    assert_eq!(
        blocked_action_view(ActionBlockReason::AppDefined {
            code_key: "reauth_required"
        }),
        ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "reauth_required"
        }
    );
}

#[test]
fn action_availability_blocks_double_submit_and_reports_block() {
    let a = ActionLifecycle::Idle;
    assert_eq!(a.availability(None), super::ActionAvailability::Enabled);
    assert_eq!(
        a.availability(Some(ActionBlockReason::ConnectivityRequired)),
        super::ActionAvailability::Blocked(ActionBlockReason::ConnectivityRequired)
    );
    let b = a.begin();
    assert!(!b.can_submit());
    assert_eq!(b.availability(None), super::ActionAvailability::Busy);
}

#[test]
fn item_sync_maps_from_command_and_delivery() {
    let committed_pending = CommandOutcome::Committed {
        command: CommandId("c"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::Enqueued,
    };
    assert_eq!(
        super::item_sync_from_outcome(&committed_pending),
        ItemSyncView::PendingSync
    );
    let committed_done = CommandOutcome::Committed {
        command: CommandId("c"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::NotNeeded,
    };
    assert_eq!(
        super::item_sync_from_outcome(&committed_done),
        ItemSyncView::Synced
    );
    let failed = CommandOutcome::Failed(
        CommandFailure::local_commit(CommandId("c"), "offline")
            .with_problem(crate::command::CommandProblem::ConnectivityRequired),
    );
    assert_eq!(
        super::item_sync_from_outcome(&failed),
        ItemSyncView::Failed {
            problem: ActionProblem::ConnectivityRequired
        }
    );
    assert_eq!(
        super::item_sync_after_delivery(true, ActionProblem::None),
        ItemSyncView::Synced
    );
    assert_eq!(
        super::item_sync_after_delivery(false, ActionProblem::NeedsReview),
        ItemSyncView::NeedsReview
    );
}

#[test]
fn pending_work_and_freshness_views_are_calm_metadata() {
    let p = super::PendingWorkView::new(2, 0, 0);
    assert!(p.is_visible());
    assert!(!super::PendingWorkView::new(0, 0, 0).is_visible());
    let s = state(
        Some("cached".to_string()),
        Availability::Full,
        Freshness::Stale,
        Activity::Idle,
        Problem::RefreshDeferred,
        Recovery::AutoWhenOnline,
    );
    let f = super::freshness_view(&s);
    assert!(f.stale);
    assert_eq!(f.last_success_at_ms, Some(123));
}

// ---- screen/section conformance scenarios (behavior must not drift) ----

#[test]
fn scenario_feed_screen_one_section_fails_other_keeps_content() {
    let header = state(
        Some("profile".to_string()),
        Availability::Full,
        Freshness::Fresh,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    let feed = state::<Vec<String>>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::Idle,
        Problem::LoadDeferred,
        Recovery::AutoWhenOnline,
    );
    let sv = screen_view(vec![
        NamedSectionView {
            name: "header".into(),
            view: section_view(&header),
        },
        NamedSectionView {
            name: "feed".into(),
            view: section_view(&feed),
        },
    ]);
    assert_eq!(sv.chrome, ScreenChrome::Normal);
    assert!(matches!(
        sv.sections[0].view,
        SectionView::Content {
            data_present: true,
            stale: false,
            syncing: false,
            ..
        }
    ));
    assert!(matches!(
        sv.sections[1].view,
        SectionView::Unavailable {
            problem: Problem::LoadDeferred,
            ..
        }
    ));
}

#[test]
fn scenario_cached_list_refresh_deferred_never_blanks() {
    let before = state(
        Some(vec!["a".to_string()]),
        Availability::Full,
        Freshness::Fresh,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    assert!(matches!(
        section_view(&before),
        SectionView::Content { stale: false, .. }
    ));
    let during = state(
        Some(vec!["a".to_string()]),
        Availability::Full,
        Freshness::Fresh,
        Activity::Refreshing,
        Problem::None,
        Recovery::None,
    );
    assert!(matches!(
        section_view(&during),
        SectionView::Content {
            data_present: true,
            syncing: true,
            ..
        }
    ));
    let deferred = state(
        Some(vec!["a".to_string()]),
        Availability::Full,
        Freshness::Stale,
        Activity::Idle,
        Problem::RefreshDeferred,
        Recovery::AutoWhenOnline,
    );
    assert!(matches!(
        section_view(&deferred),
        SectionView::Content {
            data_present: true,
            stale: true,
            notice: Some(SectionNotice::RefreshDeferred),
            ..
        }
    ));
}

#[test]
fn scenario_offline_first_open_no_cache_is_calm_fullscreen_offline() {
    let s = state::<Vec<String>>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::Idle,
        Problem::OfflineNoLocalData,
        Recovery::AutoWhenOnline,
    );
    let sv = screen_view(vec![NamedSectionView {
        name: "feed".into(),
        view: section_view(&s),
    }]);
    assert_eq!(sv.chrome, ScreenChrome::FullScreenOffline);
}

#[test]
fn scenario_search_no_results_is_not_error() {
    let s = state::<Vec<String>>(
        None,
        Availability::Empty,
        Freshness::Fresh,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    let v = section_view_with(&s, SectionClassification::Empty(EmptyKind::NoResults));
    assert_eq!(
        v,
        SectionView::Empty {
            kind: EmptyKind::NoResults,
            message_key: None
        }
    );
    let sv = screen_view(vec![NamedSectionView {
        name: "results".into(),
        view: v,
    }]);
    assert_eq!(sv.chrome, ScreenChrome::Normal); // authoritative empty, not error
}

#[test]
fn scenario_locked_prerequisite_is_calm() {
    let s = state::<String>(
        None,
        Availability::None,
        Freshness::Unknown,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    let v = section_view_with(
        &s,
        SectionClassification::Locked {
            reason_key: Some("select_item".into()),
        },
    );
    assert_eq!(
        v,
        SectionView::Locked {
            reason_key: Some("select_item".into())
        }
    );
}

#[test]
fn scenario_compose_submit_preserves_lifecycle_and_blocks_double_submit() {
    let mut a = ActionLifecycle::Idle;
    assert_eq!(a.availability(None), super::ActionAvailability::Enabled);
    a = a.begin();
    assert_eq!(a.availability(None), super::ActionAvailability::Busy);
    // while busy, block reason is irrelevant
    assert_eq!(
        a.availability(Some(ActionBlockReason::ConnectivityRequired)),
        super::ActionAvailability::Busy
    );
    let out = CommandOutcome::Committed {
        command: CommandId("post"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::Enqueued,
    };
    a = a.resolve(&out);
    assert_eq!(
        a.view(),
        ActionView::Success {
            delivery: DeliveryState::Enqueued
        }
    );
}

#[test]
fn scenario_offline_only_action_blocked_generically() {
    let v = blocked_action_view(ActionBlockReason::ConnectivityRequired);
    assert_eq!(
        v,
        ActionView::Failed {
            problem: ActionProblem::ConnectivityRequired,
            code_key: "connectivity_required"
        }
    );
    // app-defined (e.g. reauth) stays generic
    let app = blocked_action_view(ActionBlockReason::AppDefined {
        code_key: "reauth_required",
    });
    assert_eq!(
        app,
        ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "reauth_required"
        }
    );
}

#[test]
fn scenario_pagination_append_failure_keeps_rows_local() {
    // rows remain as Content; footer shows local append failure only
    let rows = state(
        Some(vec![1, 2, 3]),
        Availability::Full,
        Freshness::Fresh,
        Activity::Idle,
        Problem::None,
        Recovery::None,
    );
    let section = section_view(&rows);
    let footer = list_footer_view(false, true, false);
    assert!(matches!(
        section,
        SectionView::Content {
            data_present: true,
            ..
        }
    ));
    assert_eq!(footer, ListFooterView::AppendFailed);
}

#[test]
fn scenario_optimistic_item_pending_then_synced_or_failed() {
    let pending = CommandOutcome::Committed {
        command: CommandId("like"),
        commit: LocalCommit::Committed,
        delivery: DeliveryState::Enqueued,
    };
    assert_eq!(item_sync_from_outcome(&pending), ItemSyncView::PendingSync);
    assert_eq!(
        super::item_sync_after_delivery(true, ActionProblem::None),
        ItemSyncView::Synced
    );
    assert_eq!(
        super::item_sync_after_delivery(false, ActionProblem::ConnectivityRequired),
        ItemSyncView::Failed {
            problem: ActionProblem::ConnectivityRequired
        }
    );
}

#[test]
fn scenario_detail_edit_failure_preserves_form_and_no_retry_loop() {
    let mut a = ActionLifecycle::Idle;
    a = a.begin(); // UI keeps input; button busy
    let failed = CommandOutcome::Failed(CommandFailure::local_commit(
        CommandId("save"),
        "local_commit_failed",
    ));
    a = a.resolve(&failed);
    assert_eq!(
        a.view(),
        ActionView::Failed {
            problem: ActionProblem::UnknownRecoverable,
            code_key: "local_commit_failed"
        }
    );
    // user can fix/retry manually by starting again; no auto loop
    assert!(a.can_submit());
}

#[test]
fn scenario_settings_disabled_when_blocked_enabled_when_ok() {
    let a = ActionLifecycle::Idle;
    assert_eq!(
        a.availability(Some(ActionBlockReason::PrerequisiteMissing)),
        super::ActionAvailability::Blocked(ActionBlockReason::PrerequisiteMissing)
    );
    assert_eq!(a.availability(None), super::ActionAvailability::Enabled);
}

#[test]
fn scenario_pending_work_badge_is_calm_and_hidden_when_zero() {
    assert!(!super::PendingWorkView::new(0, 0, 0).is_visible());
    let v = super::PendingWorkView::new(0, 1, 0);
    assert!(v.is_visible());
}

#[test]
fn pending_work_aggregates_item_sync_states() {
    let v = super::pending_work_from_items(&[
        ItemSyncView::Synced,
        ItemSyncView::PendingSync,
        ItemSyncView::Failed {
            problem: ActionProblem::ConnectivityRequired,
        },
        ItemSyncView::NeedsReview,
        ItemSyncView::PendingSync,
    ]);
    assert_eq!(v, super::PendingWorkView::new(2, 1, 1));
    assert!(v.is_visible());
}
