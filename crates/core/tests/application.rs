use sample_core::app::{
    Activity, Availability, Connectivity, DiagnosticModule, DiagnosticOutcome, EvidenceDetail,
    EvidenceKind, IntentOutcomeKind, Lesson, PendingRefresh, Problem, Profile, Recovery,
    RemoteData, RemoteFuture, compose_app, compose_with,
};
use sample_storage::MemoryStore;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};

fn noop_waker() -> Waker {
    struct N;
    impl Wake for N {
        fn wake(self: Arc<Self>) {}
    }
    Arc::new(N).into()
}

fn block_on<F: std::future::Future>(mut fut: F) -> F::Output {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let mut fut = unsafe { std::pin::Pin::new_unchecked(&mut fut) };
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(v) => v,
        Poll::Pending => panic!("unexpectedly pending"),
    }
}

struct UpdatedRemote;

impl RemoteData for UpdatedRemote {
    fn fetch_profile(&self) -> RemoteFuture<Profile> {
        Box::pin(async {
            Ok(Profile {
                id: "u1".to_string(),
                name: "Updated".to_string(),
            })
        })
    }

    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn block_on_ready<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(NoopWake));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("test remote should complete immediately"),
    }
}

#[test]
fn explicit_demo_bootstrap_loads_sample_data() {
    let app = compose_app();
    // Demo bootstrap starts signed out: data sections stay gated
    // until sign-in (placeholder auth), then store-first data shows.
    assert_eq!(
        app.observe_profile().snapshot().availability,
        Availability::Empty
    );
    app.sign_in("Amina").unwrap();
    let profile = app.observe_profile().snapshot();
    assert_eq!(profile.availability, Availability::Full);
    assert_eq!(profile.data.unwrap().name, "Amina");

    let lessons = app.observe_lessons().snapshot();
    assert_eq!(lessons.data.as_ref().unwrap().len(), 2);
    assert!(lessons.data.unwrap()[1].bookmarked);
}

#[test]
fn composition_loads_the_app_and_refresh_is_an_application_operation() {
    let store = Arc::new(MemoryStore::seeded(
        Some(sample_core::app::Session {
            user_id: "u1".to_string(),
            display_name: "Stored".to_string(),
        }),
        Some(Profile {
            id: "u1".to_string(),
            name: "Stored".to_string(),
        }),
        Vec::new(),
        Vec::new(),
    ));
    let app = compose_with(store, Arc::new(UpdatedRemote));

    let initial = app.observe_profile().snapshot();
    assert_eq!(initial.availability, Availability::Full);
    assert_eq!(initial.data.as_ref().unwrap().name, "Stored");
    assert!(
        app.observe_diagnostics()
            .snapshot()
            .data
            .unwrap()
            .iter()
            .any(|event| {
                event.module == DiagnosticModule::Query
                    && event.entity.query_label == Some("profile")
                    && event.outcome == Some(DiagnosticOutcome::Succeeded)
            })
    );

    block_on_ready(app.refresh_profile()).unwrap();
    let refreshed = app.observe_profile().snapshot();
    assert_eq!(refreshed.data.unwrap().name, "Updated");
    assert_eq!(refreshed.activity, Activity::Idle);

    let events = app.observe_diagnostics().snapshot().data.unwrap();
    assert!(events.iter().any(|event| {
        event.outcome == Some(DiagnosticOutcome::Succeeded)
            && matches!(&event.detail, EvidenceDetail::Host(host)
                if host.category_code == "repository"
                    && host.operation == "save_profile"
                    && host.changed_key_codes == vec!["profile"])
    }));
    assert!(events.iter().any(|event| {
        event.kind == EvidenceKind::Transition
            && event.outcome.is_none()
            && matches!(&event.detail, EvidenceDetail::Host(host)
                if host.category_code == "runtime" && host.operation == "refresh_profile")
    }));
    assert!(events.iter().any(|event| {
        event.outcome == Some(DiagnosticOutcome::Succeeded)
            && matches!(&event.detail, EvidenceDetail::Host(host)
                if host.category_code == "runtime" && host.operation == "refresh_profile")
    }));
}

struct CountingRemote {
    profile_calls: Arc<AtomicUsize>,
}

impl RemoteData for CountingRemote {
    fn fetch_profile(&self) -> RemoteFuture<Profile> {
        self.profile_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Ok(Profile {
                id: "u1".to_string(),
                name: "Updated".to_string(),
            })
        })
    }

    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

struct FailingRemote;

impl RemoteData for FailingRemote {
    fn fetch_profile(&self) -> RemoteFuture<Profile> {
        Box::pin(async { Err("net down".to_string()) })
    }

    fn fetch_lessons(&self) -> RemoteFuture<Vec<Lesson>> {
        Box::pin(async { Err("net down".to_string()) })
    }
}

fn seeded_app<R: RemoteData + 'static>(
    remote: R,
) -> sample_core::app::ApplicationWith<Arc<MemoryStore>> {
    let store = Arc::new(MemoryStore::seeded(
        Some(sample_core::app::Session {
            user_id: "u1".to_string(),
            display_name: "Stored".to_string(),
        }),
        Some(Profile {
            id: "u1".to_string(),
            name: "Stored".to_string(),
        }),
        Vec::new(),
        Vec::new(),
    ));
    compose_with(store, Arc::new(remote))
}

#[test]
fn offline_refresh_defers_through_the_facade_and_retries_on_reconnect() {
    let calls = Arc::new(AtomicUsize::new(0));
    let app = seeded_app(CountingRemote {
        profile_calls: calls.clone(),
    });

    app.set_connectivity(Connectivity::offline());
    block_on_ready(app.refresh_profile()).unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "fetch must not run offline"
    );
    let state = app.observe_profile().snapshot();
    assert_eq!(state.problem, Problem::RefreshDeferred, "{state:?}");
    assert_eq!(
        state.recovery,
        Recovery::AutoWhenOnline,
        "offline deferral auto-recovers: {state:?}"
    );
    assert_eq!(state.data.unwrap().name, "Stored");

    let pending = app.set_connectivity(Connectivity {
        online: true,
        expensive: false,
        constrained: false,
    });
    assert_eq!(pending, vec![PendingRefresh::Profile]);

    // The host re-issues parked refreshes (ext spawns this call).
    block_on_ready(app.refresh_profile()).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        app.observe_profile().snapshot().data.unwrap().name,
        "Updated"
    );
}

#[test]
fn online_fetch_failure_is_typed_deferral_through_the_facade() {
    // Start from a genuine no-data failure (reads failing at
    // load): a refresh failure there lands as typed LoadDeferred
    // with automatic recovery - snapshots carry no raw error text
    // and no manual-retry affordance (v2 contract).
    let store = Arc::new(MemoryStore::seeded(
        Some(sample_core::app::Session {
            user_id: "u1".to_string(),
            display_name: "Stored".to_string(),
        }),
        None,
        Vec::new(),
        Vec::new(),
    ));
    store.set_fail_reads(true);
    let app = compose_with(store.clone(), Arc::new(FailingRemote));
    let initial = app.observe_profile().snapshot();
    assert_eq!(initial.availability, Availability::None, "{initial:?}");
    assert_eq!(initial.problem, Problem::LoadDeferred, "{initial:?}");
    store.set_fail_reads(false);

    block_on_ready(app.refresh_profile()).unwrap();
    let state = app.observe_profile().snapshot();
    assert_eq!(state.availability, Availability::None);
    assert_eq!(state.problem, Problem::LoadDeferred);
    assert_eq!(
        state.recovery,
        Recovery::AutoWhenOnline,
        "genuine failure with no usable data defers typed: {state:?}"
    );
}

#[test]
fn rename_requires_a_session_and_never_invents_identity() {
    let app = compose_app();
    let err = app.save_profile("Bello").unwrap_err();
    assert!(
        err.to_string().contains("sign in"),
        "signed-out write refused like reads: {err}"
    );

    app.sign_in("Amina").unwrap();
    app.save_profile("Bello").unwrap();
    let profile = app
        .observe_profile()
        .snapshot()
        .data
        .expect("profile created by rename");
    assert_eq!(
        profile.id, "amina",
        "id derives from the session, never invented"
    );
    assert_eq!(profile.name, "Bello");
}

#[test]
fn generic_section_model_and_action_are_domain_free_at_the_boundary() {
    let app = compose_app();
    app.sign_in("Amina").unwrap();

    // Generic sections carry display rows + opaque action ids only.
    let lessons = app.section_model("lessons").expect("lessons section");
    assert_eq!(lessons.rows.len(), 2);
    let row = &lessons.rows[0];
    assert!(!row.text.is_empty());
    let action_id = row.action_id.clone().expect("row action");
    assert!(action_id.starts_with("toggle_bookmark:"));
    assert!(row.action_label.is_some());

    // Dispatching the opaque id runs the intent; rows re-derive.
    let outcome = app.run_section_action(&action_id);
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
    let after = app.section_model("lessons").expect("lessons section");
    assert_ne!(after.rows[0].action_label, lessons.rows[0].action_label);

    // Subscription replays the current model.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let seen2 = seen.clone();
    let sub = app
        .subscribe_section("lessons", move |model| {
            *seen2.lock().unwrap() = model.rows.len();
        })
        .expect("subscription");
    assert_eq!(*seen.lock().unwrap(), 2);
    drop(sub);

    // Unknown ids/actions are typed, never panics.
    assert!(app.section_model("nope").is_none());
    assert!(app.subscribe_section("nope", |_| {}).is_none());
    assert_eq!(
        app.run_section_action("nope:1").kind,
        IntentOutcomeKind::Failed
    );

    // Text-only section (no actions).
    let profile = app.section_model("profile").expect("profile section");
    assert_eq!(profile.rows.len(), 1);
    assert_eq!(profile.rows[0].text, "Amina");
    assert!(profile.rows[0].action_id.is_none());
}

#[test]
fn generic_text_form_and_session_section_drive_login() {
    let app = compose_app();

    // Signed out: session section carries no rows.
    let session = app.section_model("session").expect("session section");
    assert!(session.rows.is_empty());

    // Empty login is rejected by core with its user-safe message.
    let outcome = app.run_text_form("login", "   ");
    assert_eq!(outcome.kind, IntentOutcomeKind::InlineFix);
    assert_eq!(outcome.message_key.as_deref(), Some("name must not be empty"));

    // Valid login succeeds typed; session section now carries the name.
    let outcome = app.run_text_form("login", "Amina");
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
    let session = app.section_model("session").expect("session section");
    assert_eq!(session.rows.len(), 1);
    assert_eq!(session.rows[0].text, "Amina");

    // Unknown forms fail typed, never panic.
    assert_eq!(
        app.run_text_form("nope", "x").kind,
        IntentOutcomeKind::Failed
    );
}

#[test]
fn generic_form_submit_validates_per_field_and_settings_commit_instantly() {
    let app = compose_app();

    // Login form model: two fields with kinds, empty initials.
    let login = app.form_model("login").expect("login form");
    assert_eq!(login.fields.len(), 2);
    assert_eq!(login.fields[1].kind, sample_core::app::FieldKind::Password);

    // Both fields empty -> both field errors, no sign-in.
    let outcome = app.submit_form(
        "login",
        &[
            ("name".to_string(), sample_core::app::FieldValue::Text("  ".to_string())),
            ("password".to_string(), sample_core::app::FieldValue::Text(String::new())),
        ],
    );
    assert_eq!(outcome.kind, IntentOutcomeKind::InlineFix);
    assert_eq!(outcome.field_errors.len(), 2);
    assert_eq!(outcome.field_errors[0].field_id, "name");
    assert_eq!(outcome.field_errors[1].field_id, "password");
    assert!(app.section_model("session").unwrap().rows.is_empty());

    // Valid submit signs in; session section carries the name.
    let outcome = app.submit_form(
        "login",
        &[
            ("name".to_string(), sample_core::app::FieldValue::Text("Amina".to_string())),
            ("password".to_string(), sample_core::app::FieldValue::Text("secret".to_string())),
        ],
    );
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
    assert_eq!(app.section_model("session").unwrap().rows[0].text, "Amina");

    // Settings: instant field commits persist into the form model.
    let settings = app.form_model("settings").expect("settings form");
    assert_eq!(
        settings.fields[0].value,
        sample_core::app::FieldValue::Bool(true)
    );
    let outcome = app.set_field(
        "settings",
        "notifications",
        sample_core::app::FieldValue::Bool(false),
    );
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
    assert_eq!(
        app.form_model("settings").unwrap().fields[0].value,
        sample_core::app::FieldValue::Bool(false)
    );

    // Unknown form/field targets fail typed.
    assert_eq!(app.submit_form("nope", &[]).kind, IntentOutcomeKind::Failed);
    assert_eq!(
        app.set_field("settings", "nope", sample_core::app::FieldValue::Bool(true)).kind,
        IntentOutcomeKind::Failed
    );
    assert!(app.form_model("nope").is_none());
}

#[test]
fn ui_host_trait_object_serves_the_generic_surface() {
    use sample_core::app::UiHost;

    let app = compose_app();
    let host: std::sync::Arc<dyn UiHost> = std::sync::Arc::new(app);

    // Sections/forms are served through the trait alone.
    assert!(host.section_model("lessons").is_some());
    assert!(host.form_model("login").is_some());
    assert!(host.section_model("nope").is_none());

    // Form dispatch through the trait.
    let outcome = host.submit_form(
        "login",
        &[
            (
                "name".to_string(),
                sample_core::app::FieldValue::Text("Amina".to_string()),
            ),
            (
                "password".to_string(),
                sample_core::app::FieldValue::Text("secret".to_string()),
            ),
        ],
    );
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
    assert_eq!(host.section_model("session").unwrap().rows[0].text, "Amina");

    // Subscription through the trait replays the signed-in model
    // and stays live until the opaque handle is dropped.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let seen2 = seen.clone();
    let sub = host
        .subscribe_section("lessons", Box::new(move |model| {
            *seen2.lock().unwrap() = model.rows.len();
        }))
        .expect("subscription");
    assert_eq!(*seen.lock().unwrap(), 2);
    drop(sub);
}

#[test]
fn parameterized_section_id_resolves_detail_rows() {
    use sample_core::app::UiHost;

    let app = compose_app();
    // Sign in so lessons are content.
    let _ = app.submit_form(
        "login",
        &[
            ("name".to_string(), sample_core::app::FieldValue::Text("Amina".to_string())),
            ("password".to_string(), sample_core::app::FieldValue::Text("secret".to_string())),
        ],
    );

    let host: std::sync::Arc<dyn UiHost> = std::sync::Arc::new(app);
    let detail = host.section_model("lesson:a").expect("parameterized section");
    assert!(matches!(detail.view, sample_core::app::SectionView::Content { .. }));
    assert_eq!(detail.rows[0].text, "Lesson a");
    assert_eq!(detail.rows[0].nav_id, None);
    assert!(detail.rows[1].text.contains("Lesson a"));

    // Unknown id resolves to empty content-shaped model (no rows).
    let missing = host.section_model("lesson:missing").expect("parameterized section");
    assert!(missing.rows.is_empty());
}

#[test]
fn async_section_action_default_wraps_sync_outcome() {
    use sample_core::app::UiHost;

    let app = compose_app();
    let host: std::sync::Arc<dyn UiHost> = std::sync::Arc::new(app);

    // Sign in first so bookmark action is meaningful (but action itself is sync).
    let _ = host.submit_form(
        "login",
        &[
            ("name".to_string(), sample_core::app::FieldValue::Text("Amina".to_string())),
            ("password".to_string(), sample_core::app::FieldValue::Text("secret".to_string())),
        ],
    );

    let outcome = block_on(host.run_section_action_async("toggle_bookmark:a"));
    assert_eq!(outcome.kind, IntentOutcomeKind::Success);
}
