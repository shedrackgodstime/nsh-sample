//! The wire contract: core types serialise with camelCase names and no
//! second, hand-written shape. `truth-gen` emits TypeScript from the same
//! `serde`/`schemars` metadata; these tests pin the JSON facts.

use sample_core::app::{
    Bookmark, Connectivity, DiagnosticCategory, DiagnosticEvent, DiagnosticOutcome, Lesson,
    LessonView, Profile, PushNotification, PushState, QueryState, Session, Status, UiCopy,
};
use serde_json::json;

#[test]
fn query_state_is_one_flat_snapshot_with_camel_case_fields() {
    let state = QueryState {
        data: Some(Profile {
            id: "u1".into(),
            name: "Amina".into(),
        }),
        status: Status::Ready,
        refreshing: false,
        error: None,
        message: Some("profile".into()),
        can_retry: false,
    };

    assert_eq!(
        serde_json::to_value(&state).unwrap(),
        json!({
            "data": { "id": "u1", "name": "Amina" },
            "status": "ready",
            "refreshing": false,
            "error": null,
            "message": "profile",
            "canRetry": false
        })
    );
}

#[test]
fn lesson_view_flattens_the_lesson_into_the_wire_object() {
    let view = LessonView {
        lesson: Lesson {
            id: "l1".into(),
            title: "Lesson a".into(),
        },
        bookmarked: true,
    };
    assert_eq!(
        serde_json::to_value(&view).unwrap(),
        json!({ "id": "l1", "title": "Lesson a", "bookmarked": true })
    );
}

#[test]
fn connectivity_label_is_derived_and_never_stored_twice() {
    let online = Connectivity::new(true, true, false);
    assert_eq!(
        serde_json::to_value(&online).unwrap(),
        json!({
            "online": true,
            "label": "Online · metered",
            "expensive": true,
            "constrained": false
        })
    );

    // A wire value carrying a label deserialises to semantic facts only;
    // the next serialisation recomputes the label from those facts.
    let decoded: Connectivity =
        serde_json::from_value(json!({"online": true, "label": "stale", "expensive": false, "constrained": false}))
            .unwrap();
    assert_eq!(decoded.label(), "Online");
}

#[test]
fn every_core_vocabulary_crosses_as_its_generated_string() {
    let event = DiagnosticEvent {
        sequence: 7,
        elapsed_ms: 12,
        category: DiagnosticCategory::Repository,
        operation: "save_profile".into(),
        outcome: DiagnosticOutcome::Succeeded,
        duration_ms: Some(3),
        changed_keys: vec![sample_core::app::DataKey::Profile],
    };
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        json!({
            "sequence": 7,
            "elapsedMs": 12,
            "category": "repository",
            "operation": "save_profile",
            "outcome": "succeeded",
            "durationMs": 3,
            "changedKeys": ["profile"]
        })
    );
}

#[test]
fn push_and_session_are_plain_core_facts() {
    let push = PushState {
        token: Some("token".into()),
        registration_error: None,
        last_press: Some(PushNotification {
            id: "n1".into(),
            thread_id: "t1".into(),
            payload: "{}".into(),
        }),
        last_notification: None,
    };
    assert_eq!(
        serde_json::to_value(&push).unwrap(),
        json!({
            "token": "token",
            "registrationError": null,
            "lastPress": { "id": "n1", "threadId": "t1", "payload": "{}" },
            "lastNotification": null
        })
    );

    let session = Session {
        user_id: "u1".into(),
        display_name: "Amina".into(),
    };
    assert_eq!(
        serde_json::to_value(&session).unwrap(),
        json!({ "userId": "u1", "displayName": "Amina" })
    );
}

#[test]
fn ui_copy_is_core_owned_camel_case_copy() {
    let value = serde_json::to_value(UiCopy::default()).unwrap();
    assert_eq!(value["retryAction"], "Retry");
    assert_eq!(value["signInTitle"], "Sign in");
    assert_eq!(value["millisecondsUnit"], "ms");
    assert_eq!(value["tabPerformance"], "Performance");
}

#[test]
fn bookmark_is_its_own_flat_wire_type() {
    assert_eq!(
        serde_json::to_value(Bookmark {
            lesson_id: "l1".into()
        })
        .unwrap(),
        json!({ "lessonId": "l1" })
    );
}
