use super::*;
use std::collections::BTreeMap;

fn scope() -> RecordScope {
    RecordScope::namespace("tenant-a", 1)
}

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn record(fc: &str, class: ConflictClass, mode: ApplyMode) -> AuthorityRecord {
    AuthorityRecord {
        fact_class: fc.to_string(),
        origination: AuthorityKind::Client,
        acceptance: AuthorityKind::Server,
        versioning: AuthorityKind::Server,
        conflict_class: class,
        deletion_allowed: class != ConflictClass::AppendOnlyUnion,
        apply_mode: mode,
        art_eligible: false,
        ua_guarantee: UaGuarantee::Strong,
    }
}

fn server_with(rec: AuthorityRecord, validator: Option<Validator>) -> ServerTruth {
    let srv = ServerTruth::new("test/server");
    srv.register_class(rec, validator).unwrap();
    srv
}

fn intent(op: &str, payload: &str) -> DeliveryIntent {
    DeliveryIntent {
        operation_id: op.to_string(),
        command: "save".to_string(),
        payload: payload.to_string(),
        created_at_ms: 1,
        scope: scope(),
        ordering_lane: None,
        started_reclaim: Default::default(),
    }
}

fn env(op: &str, fc: &str, entity: &str, base: Option<u64>, kind: MutationKind) -> Envelope {
    Envelope {
        scope: scope(),
        operation_id: op.to_string(),
        fact_class: fc.to_string(),
        entity_id: entity.to_string(),
        base_version: base,
        client_seq: None,
        contract: SERVER_CONTRACT,
        kind,
    }
}

fn put(op: &str, fc: &str, entity: &str, base: Option<u64>, f: &[(&str, &str)]) -> Envelope {
    env(
        op,
        fc,
        entity,
        base,
        MutationKind::Put { fields: fields(f) },
    )
}

#[test]
fn sync_apply_and_duplicate_dedupes() {
    let srv = server_with(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        None,
    );
    let e = put("op1", "doc", "d1", None, &[("t", "a")]);
    let it = intent("op1", "p1");
    let out = srv.receive(&it, &e);
    assert!(
        matches!(
            out,
            ReceiveOutcome::Applied {
                revision: 1,
                duplicate: false,
                ..
            }
        ),
        "{out:?}"
    );
    let dup = srv.receive(&it, &e);
    assert!(
        matches!(
            dup,
            ReceiveOutcome::Applied {
                revision: 1,
                duplicate: true,
                ..
            }
        ),
        "{dup:?}"
    );
    let st = srv.entity(&scope(), "doc", "d1").unwrap();
    assert_eq!(st.version, 1);
    assert_eq!(st.fields.get("t").map(|s| s.as_str()), Some("a"));
}

#[test]
fn fingerprint_mismatch_is_presentation_terminal_canonical_untouched() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e1 = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e1);
    // Same id, different payload -> mismatch presentation, definitive.
    let it2 = intent("op1", "p2");
    let out = srv.receive(&it2, &e1);
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "fingerprint_mismatch".into(),
            definitive: true
        }
    );
    // Canonical still Applied; status axis re-derives the presentation outcome.
    let fp2 = e1.fingerprint("save", "p2");
    assert!(matches!(
        srv.status(&scope(), "op1", &fp2),
        StatusOutcome::Presentation {
            definitive: true,
            ..
        }
    ));
    let fp1 = e1.fingerprint("save", "p1");
    assert!(matches!(
        srv.status(&scope(), "op1", &fp1),
        StatusOutcome::Applied { .. }
    ));
}

#[test]
fn reject_on_conflict_stale_base_terminal_and_fresh_base_applies() {
    let srv = server_with(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        None,
    );
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    // Stale base (None again) against version 1 -> definitive terminal.
    let out = srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d1", None, &[("t", "b")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "conflict_rejected".into(),
            definitive: true
        }
    );
    // Correct base applies.
    let out = srv.receive(
        &intent("op3", "p3"),
        &put("op3", "doc", "d1", Some(1), &[("t", "c")]),
    );
    assert!(matches!(out, ReceiveOutcome::Applied { .. }), "{out:?}");
    assert_eq!(srv.entity(&scope(), "doc", "d1").unwrap().fields["t"], "c");
}

#[test]
fn client_sequence_ordered_stale_seq_rejected_newer_applies() {
    let srv = server_with(
        record(
            "doc",
            ConflictClass::ClientSequenceOrdered,
            ApplyMode::SyncApply,
        ),
        None,
    );
    let mut e1 = put("op1", "doc", "d1", None, &[("t", "a")]);
    e1.client_seq = Some(5);
    srv.receive(&intent("op1", "p1"), &e1);
    let mut e2 = put("op2", "doc", "d1", None, &[("t", "b")]);
    e2.client_seq = Some(4);
    let out = srv.receive(&intent("op2", "p2"), &e2);
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "conflict_rejected".into(),
            definitive: true
        }
    );
    let mut e3 = put("op3", "doc", "d1", None, &[("t", "c")]);
    e3.client_seq = Some(6);
    assert!(matches!(
        srv.receive(&intent("op3", "p3"), &e3),
        ReceiveOutcome::Applied { .. }
    ));
}

#[test]
fn append_only_facts_accumulate_and_delete_rejected() {
    fn val(kind: &MutationKind, _p: &str) -> Validation {
        if let MutationKind::Append { fact } = kind {
            if fact == "bad" {
                return Validation::Invalid("integrity");
            }
        }
        Validation::Ok
    }
    let srv = server_with(
        record(
            "facts",
            ConflictClass::AppendOnlyUnion,
            ApplyMode::SyncApply,
        ),
        Some(val),
    );
    let a = |op: &str, fact: &str| {
        env(
            op,
            "facts",
            "e1",
            None,
            MutationKind::Append { fact: fact.into() },
        )
    };
    srv.receive(&intent("op1", "p"), &a("op1", "f1"));
    let dup = srv.receive(&intent("op1", "p"), &a("op1", "f1"));
    assert!(matches!(
        dup,
        ReceiveOutcome::Applied {
            duplicate: true,
            ..
        }
    ));
    srv.receive(&intent("op2", "p"), &a("op2", "f2"));
    let st = srv.entity(&scope(), "facts", "e1").unwrap();
    assert_eq!(st.facts, vec!["f1".to_string(), "f2".to_string()]);
    let bad = srv.receive(&intent("op3", "p"), &a("op3", "bad"));
    assert_eq!(
        bad,
        ReceiveOutcome::Terminal {
            code: "integrity".into(),
            definitive: true
        }
    );
    let del = srv.receive(
        &intent("op4", "p"),
        &env("op4", "facts", "e1", None, MutationKind::Delete),
    );
    assert_eq!(
        del,
        ReceiveOutcome::Terminal {
            code: "delete_not_supported".into(),
            definitive: true
        }
    );
}

#[test]
fn async_capture_execute_and_art_quarantine_on_revalidation_failure() {
    let mut rec = record(
        "doc",
        ConflictClass::RejectOnConflict,
        ApplyMode::AsyncCapture,
    );
    rec.art_eligible = true;
    // I1.5: ART for RejectOnConflict is barred at registration…
    let check = ServerTruth::new("test/server");
    assert!(check.register_class(rec.clone(), None).is_err());
    // …so simulate the non-conforming capture in-domain directly to
    // exercise the incident quarantine path.
    let srv = ServerTruth::new("test/server");
    srv.inner
        .lock()
        .unwrap()
        .classes
        .insert("doc".to_string(), (rec, None));
    // op1 applies sync-style via execute.
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(out, ReceiveOutcome::Accepted { art_issued: true });
    assert!(matches!(
        srv.execute(&scope(), "op1"),
        ExecuteOutcome::Applied { .. }
    ));
    // op2 captured against base version 1; a third op advances entity first.
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d1", Some(1), &[("t", "b")]),
    );
    srv.receive(
        &intent("op3", "p3"),
        &put("op3", "doc", "d1", Some(1), &[("t", "c")]),
    );
    srv.execute(&scope(), "op3");
    // op2 now stale at apply time: ART-issued -> quarantine, not terminal.
    assert_eq!(srv.execute(&scope(), "op2"), ExecuteOutcome::Quarantined);
    assert!(matches!(
        srv.status(&scope(), "op2", "x"),
        StatusOutcome::Quarantined
    ));
}

#[test]
fn ua_suspend_resume_and_abandon() {
    let srv = server_with(
        record(
            "doc",
            ConflictClass::RejectOnConflict,
            ApplyMode::AsyncCapture,
        ),
        None,
    );
    let e = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e);
    assert!(srv.suspend(&scope(), "op1", "need_input"));
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Suspended { .. }
    ));
    let challenge = srv.suspension_challenge(&scope(), "op1").unwrap();
    let bad = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: "wrong".into(),
    };
    assert_eq!(
        srv.resume(&scope(), "op1", &bad, false),
        Ok(ResumeOutcome::InvalidSignal)
    );
    let good = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: challenge,
    };
    assert_eq!(
        srv.resume(&scope(), "op1", &good, false),
        Ok(ResumeOutcome::Resumed)
    );
    // Replay of the same (now consumed) signal is rejected.
    assert_eq!(
        srv.resume(&scope(), "op1", &good, false),
        Ok(ResumeOutcome::InvalidSignal)
    );
    assert!(matches!(
        srv.execute(&scope(), "op1"),
        ExecuteOutcome::Applied { .. }
    ));
    // Abandon on a suspended op -> Terminal(UA_superseded).
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d2", None, &[("t", "x")]),
    );
    assert!(srv.suspend(&scope(), "op2", "fix_payload"));
    let ch2 = srv.suspension_challenge(&scope(), "op2").unwrap();
    let sig2 = Signal {
        principal: "user".into(),
        code: "fix_payload".into(),
        fence: 1,
        nonce: ch2,
    };
    assert!(srv.abandon(&scope(), "op2", &sig2));
    assert!(matches!(
        srv.status(&scope(), "op2", "x"),
        StatusOutcome::Terminal { code, .. } if code == "UA_superseded"
    ));
}

#[test]
fn ua_capture_via_validator_and_resume_collapsed() {
    fn val(kind: &MutationKind, payload: &str) -> Validation {
        let _ = kind;
        if payload == "needs-input" {
            // External remedy: first presentation needs remedy; after
            // the remedy signal the same bytes validate Ok.
            static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if SEEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
                Validation::Ok
            } else {
                Validation::NeedsRemedy("need_input")
            }
        } else {
            Validation::Ok
        }
    }
    let srv = server_with(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        Some(val),
    );
    let out = srv.receive(
        &intent("op1", "needs-input"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::UserActionable {
            code: "need_input".into()
        }
    );
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Suspended { .. }
    ));
    let ch = srv.suspension_challenge(&scope(), "op1").unwrap();
    let sig = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: ch,
    };
    let resumed = srv.resume(&scope(), "op1", &sig, true).unwrap();
    assert!(
        matches!(resumed, ResumeOutcome::Applied { .. }),
        "{resumed:?}"
    );
}

#[test]
fn generation_rotation_dispositions_and_stale_rejection() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e1 = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e1);
    srv.rotate_generation("tenant-a", 2).unwrap();
    // Duplicate of pre-rotation Applied resolves by dedupe precedence.
    let dup = srv.receive(&intent("op1", "p1"), &e1);
    assert!(matches!(
        dup,
        ReceiveOutcome::Applied {
            duplicate: true,
            ..
        }
    ));
    // New op under old generation -> definitive stale terminal.
    let e2 = Envelope {
        scope: scope(),
        ..put("op2", "doc", "d1", None, &[("t", "b")])
    };
    let out = srv.receive(&intent("op2", "p2"), &e2);
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "generation_stale".into(),
            definitive: true
        }
    );
    // Future generation -> not recorded.
    let e3 = Envelope {
        scope: RecordScope::namespace("tenant-a", 9),
        ..put("op3", "doc", "d1", None, &[("t", "c")])
    };
    assert_eq!(
        srv.receive(&intent("op3", "p3"), &e3),
        ReceiveOutcome::FutureGeneration
    );
    assert!(matches!(
        srv.status(&e3.scope, "op3", "x"),
        StatusOutcome::Unknown
    ));
}

#[test]
fn purge_to_minimal_and_expiry_provenance() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e1 = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e1);
    let (_epoch, seq) = srv.watermark();
    srv.downgrade_before(seq + 1);
    // Reduced applied duplicate.
    let dup = srv.receive(&intent("op1", "p1"), &e1);
    assert_eq!(dup, ReceiveOutcome::ReducedApplied { revision: 1 });
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Applied { reduced: true, .. }
    ));
    // Expire minimal, rotate, redeliver same gen-1 op: plain (not definitive).
    srv.expire_minimal_before(seq + 1);
    srv.rotate_generation("tenant-a", 2).unwrap();
    let out = srv.receive(&intent("op1", "p1"), &e1);
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "generation_stale".into(),
            definitive: false
        }
    );
}

#[test]
fn catch_up_and_projection_hold_rebase_and_atomicity() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    srv.grant("cli", scope());
    assert_eq!(srv.snapshot("other", &scope()), Err(AccessError::Revoked));
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d2", None, &[("t", "b")]),
    );
    assert_eq!(
        srv.catch_up("cli", &scope(), 0),
        Err(AccessError::NeedsSnapshot)
    );
    let snap = srv.snapshot("cli", &scope()).unwrap();
    assert_eq!(snap.entities.len(), 2);
    let cu = srv.catch_up("cli", &scope(), snap.revision).unwrap();
    assert!(cu.entries.is_empty());

    // Projection: checkpoint with a gap is rejected atomically.
    let mut proj = ClientProjection::new();
    let e_next = LogEntry {
        revision: 10,
        scope: scope(),
        fact_class: "doc".into(),
        entity_id: "d1".into(),
        state: Some(EntityState {
            fields: fields(&[("t", "z")]),
            ..Default::default()
        }),
        deleted: false,
    };
    let cu2 = srv.catch_up("cli", &scope(), 0);
    assert!(cu2.is_err());
    // Hold: pending entity deferred, other entity applied, cursor advances.
    proj.mark_pending("doc", "d1");
    let entries = vec![
        LogEntry {
            revision: 1,
            scope: scope(),
            fact_class: "doc".into(),
            entity_id: "d1".into(),
            state: Some(EntityState {
                fields: fields(&[("t", "srv")]),
                version: 1,
                ..Default::default()
            }),
            deleted: false,
        },
        LogEntry {
            revision: 2,
            scope: scope(),
            fact_class: "doc".into(),
            entity_id: "d2".into(),
            state: Some(EntityState {
                fields: fields(&[("t", "b")]),
                version: 2,
                ..Default::default()
            }),
            deleted: false,
        },
    ];
    proj.apply_checkpoint(&entries, 2, true, &|_, e| e == "d1")
        .unwrap();
    assert_eq!(proj.cursor, 2);
    assert_eq!(proj.entity("doc", "d2").unwrap().fields["t"], "b");
    assert!(proj.entity("doc", "d1").is_none(), "held entity deferred");
    proj.resolve_pending("doc", "d1");
    assert_eq!(proj.entity("doc", "d1").unwrap().fields["t"], "srv");
    // Incomplete checkpoint rejected without mutation.
    let before = proj.cursor;
    assert!(
        proj.apply_checkpoint(&entries, 2, false, &|_, _| false)
            .is_err()
    );
    assert_eq!(proj.cursor, before);
    let _ = e_next;
}

#[test]
fn handshake_version_rules() {
    let srv = ServerTruth::new("test/server");
    assert!(srv.handshake(ContractVersion::new(1, 0)).is_ok());
    assert!(srv.handshake(ContractVersion::new(1, 1)).is_ok());
    assert_eq!(
        srv.handshake(ContractVersion::new(1, 2)),
        Err(HandshakeError::UnsupportedMinor {
            server: SERVER_CONTRACT,
            client: ContractVersion::new(1, 2)
        })
    );
    assert_eq!(
        srv.handshake(ContractVersion::new(2, 0)),
        Err(HandshakeError::MajorMismatch {
            server: SERVER_CONTRACT,
            client: ContractVersion::new(2, 0)
        })
    );
}

#[test]
fn presentation_bound_plain_beyond_limit() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e1 = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e1);
    for i in 0..PRESENTATION_BOUND {
        let out = srv.receive(&intent("op1", &format!("bad{i}")), &e1);
        assert_eq!(
            out,
            ReceiveOutcome::Terminal {
                code: "fingerprint_mismatch".into(),
                definitive: true
            },
            "presentation {i}"
        );
    }
    let out = srv.receive(&intent("op1", "one-too-many"), &e1);
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "fingerprint_mismatch".into(),
            definitive: false
        }
    );
}

#[test]
fn fingerprint_encoding_is_injective_over_separator_fields() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e1 = put("op1", "doc", "d1|None", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e1);
    // Crafted old-collision shapes: different fc/entity split.
    let mut e2 = put("op1", "doc|d1", "None", None, &[("t", "a")]);
    e2.fact_class = "doc|d1".into();
    let out = srv.receive(&intent("op1", "p1"), &e2);
    assert!(
        matches!(out, ReceiveOutcome::Terminal { code: ref c, .. } if c == "fingerprint_mismatch"),
        "{out:?}"
    );
}

#[test]
fn rotation_quarantined_art_blocks_and_counter_is_cumulative_per_old_generation() {
    let srv = ServerTruth::new("test/server");
    let mut rec = record(
        "doc",
        ConflictClass::RejectOnConflict,
        ApplyMode::AsyncCapture,
    );
    rec.art_eligible = true;
    // Non-conforming registration simulated in-domain (see ART test).
    srv.inner
        .lock()
        .unwrap()
        .classes
        .insert("doc".to_string(), (rec, None));
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    srv.execute(&scope(), "op1");
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d1", Some(1), &[("t", "b")]),
    );
    srv.receive(
        &intent("op3", "p3"),
        &put("op3", "doc", "d1", Some(1), &[("t", "c")]),
    );
    srv.execute(&scope(), "op3");
    assert_eq!(srv.execute(&scope(), "op2"), ExecuteOutcome::Quarantined);
    // Varying targets must still accumulate against old generation 1.
    assert!(srv.rotate_generation("tenant-a", 2).is_err());
    assert!(srv.rotate_generation("tenant-a", 3).is_err());
    assert!(!srv.rotation_unavailable("tenant-a"));
    assert!(srv.rotate_generation("tenant-a", 4).is_err());
    assert!(srv.rotation_unavailable("tenant-a"));
}

#[test]
fn rebirth_allocates_fresh_incarnation_and_envelope() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    let (_e1, seq) = srv.watermark();
    srv.downgrade_before(seq + 1);
    let inc1 = srv.minimal_tombstone_info(&scope(), "op1").unwrap().0;
    srv.expire_minimal_before(seq + 1);
    // Rebirth under a new entity: fresh incarnation, correct envelope.
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d2", None, &[("t", "b")]),
    );
    let inc2 = srv
        .inner
        .lock()
        .unwrap()
        .incarnation_of
        .get(&(scope_key(&scope()), "op1".into()))
        .copied();
    assert_ne!(Some(inc1), inc2);
    assert!(srv.entity(&scope(), "doc", "d2").is_some());
    assert!(
        srv.entity(&scope(), "doc", "d1").is_some(),
        "old entity state remains from first apply"
    );
}

#[test]
fn resume_still_needing_remedy_stays_suspended() {
    fn always_remedy(_k: &MutationKind, _p: &str) -> Validation {
        Validation::NeedsRemedy("need_input")
    }
    let srv = server_with(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        Some(always_remedy),
    );
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::UserActionable {
            code: "need_input".into()
        }
    );
    let ch = srv.suspension_challenge(&scope(), "op1").unwrap();
    let sig = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: ch,
    };
    assert_eq!(
        srv.resume(&scope(), "op1", &sig, true).unwrap(),
        ResumeOutcome::StillSuspended {
            code: "need_input".into()
        }
    );
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Suspended { .. }
    ));
}

#[test]
fn validator_panic_is_contained_and_server_survives() {
    fn panicky(_k: &MutationKind, p: &str) -> Validation {
        if p == "boom" {
            panic!("validator boom");
        }
        Validation::Ok
    }
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        Some(panicky),
    );
    let out = srv.receive(
        &intent("op1", "boom"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "validator_panic".into(),
            definitive: true
        }
    );
    // Server not poisoned: next call works.
    let out2 = srv.receive(
        &intent("op2", "fine"),
        &put("op2", "doc", "d1", None, &[("t", "b")]),
    );
    assert!(matches!(out2, ReceiveOutcome::Applied { .. }), "{out2:?}");
}

#[test]
fn watermark_advances_on_deployment_acts() {
    let srv = ServerTruth::new("test/server");
    let w0 = srv.watermark();
    srv.register_class(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    )
    .unwrap();
    srv.seed_generation_head("tenant-a", 1);
    srv.set_art_enabled("doc", false);
    srv.set_eligibility_enabled("doc", false);
    let w1 = srv.watermark();
    assert!(
        w1.1 >= w0.1 + 4,
        "register+seed+2 flag flips advance commit seq: {w0:?} -> {w1:?}"
    );
    // Seeding never lowers the head.
    srv.seed_generation_head("tenant-a", 0);
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert!(matches!(out, ReceiveOutcome::Applied { .. }), "{out:?}");
}

#[test]
fn n1_art_needs_remedy_at_execute_quarantines_never_suspends() {
    fn flip_val(_k: &MutationKind, _p: &str) -> Validation {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // Calls 0,1 = capture validation + capture probe (Ok);
        // call 2+ (execute revalidation) = still needs remedy.
        if n < 2 {
            Validation::Ok
        } else {
            Validation::NeedsRemedy("need_input")
        }
    }
    let mut rec = record("doc", ConflictClass::ServerOrdered, ApplyMode::AsyncCapture);
    rec.art_eligible = true;
    let srv = ServerTruth::new("test/server");
    srv.register_class(rec, Some(flip_val)).unwrap();
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(out, ReceiveOutcome::Accepted { art_issued: true });
    assert!(
        !srv.suspend(&scope(), "op1", "need_input"),
        "ART ops cannot be suspended"
    );
    // Execute-time remedy condition on an ART-issued record must
    // quarantine (I1.5 incident), never suspend (N1).
    assert_eq!(srv.execute(&scope(), "op1"), ExecuteOutcome::Quarantined);
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Quarantined
    ));
    // ART issuance for the class is now off (incident flag flip).
    let flag = srv
        .inner
        .lock()
        .unwrap()
        .art_enabled
        .get("doc")
        .copied()
        .unwrap_or(true);
    assert!(!flag, "incident flipped ART-enabled flag off");
}

#[test]
fn n2_delete_clears_facts() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    // Seed facts directly (in-domain state a prior append class could leave).
    {
        let mut g = srv.inner.lock().unwrap();
        let key = (scope_key(&scope()), "doc".to_string(), "d1".to_string());
        g.entities.get_mut(&key).unwrap().facts = vec!["f1".into(), "f2".into()];
    }
    let del = env("op2", "doc", "d1", Some(1), MutationKind::Delete);
    srv.receive(&intent("op2", "p2"), &del);
    let st = srv.entity(&scope(), "doc", "d1").unwrap();
    assert!(st.tombstone);
    assert!(st.facts.is_empty(), "delete clears facts per I7.1");
    assert!(st.fields.is_empty());
}

#[test]
fn n3_async_capture_probe_remedy_captures_suspended_not_terminal() {
    fn flip_val(_k: &MutationKind, _p: &str) -> Validation {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            Validation::Ok
        } else {
            Validation::NeedsRemedy("need_input")
        }
    }
    let srv = server_with(
        record(
            "doc",
            ConflictClass::RejectOnConflict,
            ApplyMode::AsyncCapture,
        ),
        Some(flip_val),
    );
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::UserActionable {
            code: "need_input".into()
        }
    );
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Suspended { .. }
    ));
}

#[test]
fn dd1_syncapply_remedy_flip_captures_suspended_not_terminal() {
    fn flip_val(_k: &MutationKind, _p: &str) -> Validation {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            Validation::Ok
        } else {
            Validation::NeedsRemedy("need_input")
        }
    }
    let srv = server_with(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        Some(flip_val),
    );
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::UserActionable {
            code: "need_input".into()
        }
    );
    assert!(matches!(
        srv.status(&scope(), "op1", "x"),
        StatusOutcome::Suspended { .. }
    ));
}

#[test]
fn dd2_weak_probe_remedy_is_record_free() {
    fn flip_val(_k: &MutationKind, _p: &str) -> Validation {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            Validation::Ok
        } else {
            Validation::NeedsRemedy("need_input")
        }
    }
    let mut rec = record(
        "doc",
        ConflictClass::RejectOnConflict,
        ApplyMode::AsyncCapture,
    );
    rec.ua_guarantee = UaGuarantee::Weak;
    let srv = server_with(rec, Some(flip_val));
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::UserActionable {
            code: "need_input".into()
        }
    );
    assert!(
        matches!(srv.status(&scope(), "op1", "x"), StatusOutcome::Unknown),
        "weak UA creates no record"
    );
}

#[test]
fn n4_seed_blocked_by_quarantine_and_unavailable() {
    // Non-conforming ART registration simulated in-domain (barred at
    // register_class; see the quarantine unit test).
    let mut rec = record(
        "doc",
        ConflictClass::RejectOnConflict,
        ApplyMode::AsyncCapture,
    );
    rec.art_eligible = true;
    let srv = ServerTruth::new("test/server");
    srv.inner
        .lock()
        .unwrap()
        .classes
        .insert("doc".to_string(), (rec, None));
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    srv.execute(&scope(), "op1");
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d1", Some(1), &[("t", "b")]),
    );
    srv.receive(
        &intent("op3", "p3"),
        &put("op3", "doc", "d1", Some(1), &[("t", "c")]),
    );
    srv.execute(&scope(), "op3");
    assert_eq!(srv.execute(&scope(), "op2"), ExecuteOutcome::Quarantined);
    // Seed past the quarantined record's generation: blocked (head stays 1).
    srv.seed_generation_head("tenant-a", 9);
    let e9 = Envelope {
        scope: RecordScope::namespace("tenant-a", 9),
        ..put("op9", "doc", "d9", None, &[("t", "z")])
    };
    assert_eq!(
        srv.receive(&intent("op9", "p9"), &e9),
        ReceiveOutcome::FutureGeneration
    );
    // Drive rotation aborts (varying targets accumulate per old generation)
    // to unavailable, then seed is still blocked.
    assert!(srv.rotate_generation("tenant-a", 2).is_err());
    assert!(srv.rotate_generation("tenant-a", 3).is_err());
    assert!(srv.rotate_generation("tenant-a", 4).is_err());
    assert!(srv.rotation_unavailable("tenant-a"));
    srv.seed_generation_head("tenant-a", 7);
    assert!(srv.rotation_unavailable("tenant-a"));
    let e7 = Envelope {
        scope: RecordScope::namespace("tenant-a", 7),
        ..put("op7", "doc", "d7", None, &[("t", "y")])
    };
    assert_eq!(
        srv.receive(&intent("op7", "p7"), &e7),
        ReceiveOutcome::FutureGeneration
    );
}

#[test]
fn n5_intern_code_pointer_stable() {
    let a = super::intern_code("some_unknown_validator_code_xyz");
    let b = super::intern_code("some_unknown_validator_code_xyz");
    assert!(std::ptr::eq(a, b));
}

#[test]
fn n6_challenge_absent_after_abandon_and_apply() {
    let srv = server_with(
        record(
            "doc",
            ConflictClass::RejectOnConflict,
            ApplyMode::AsyncCapture,
        ),
        None,
    );
    // Abandon exit.
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert!(srv.suspend(&scope(), "op1", "need_input"));
    let ch = srv.suspension_challenge(&scope(), "op1").unwrap();
    let sig = Signal {
        principal: "u".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: ch,
    };
    assert!(srv.abandon(&scope(), "op1", &sig));
    assert_eq!(srv.suspension_challenge(&scope(), "op1"), None);
    // Non-collapsed resume -> execute exit.
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d2", None, &[("t", "b")]),
    );
    assert!(srv.suspend(&scope(), "op2", "need_input"));
    let ch2 = srv.suspension_challenge(&scope(), "op2").unwrap();
    let sig2 = Signal {
        principal: "u".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: ch2,
    };
    assert_eq!(
        srv.resume(&scope(), "op2", &sig2, false),
        Ok(ResumeOutcome::Resumed)
    );
    assert_eq!(
        srv.suspension_challenge(&scope(), "op2"),
        None,
        "cleaned on resume"
    );
    assert!(matches!(
        srv.execute(&scope(), "op2"),
        ExecuteOutcome::Applied { .. }
    ));
    assert_eq!(
        srv.suspension_challenge(&scope(), "op2"),
        None,
        "cleaned on apply"
    );
    // Rotation-terminal exit for a suspended op.
    srv.receive(
        &intent("op3", "p3"),
        &put("op3", "doc", "d3", None, &[("t", "c")]),
    );
    assert!(srv.suspend(&scope(), "op3", "need_input"));
    assert!(srv.suspension_challenge(&scope(), "op3").is_some());
    srv.rotate_generation("tenant-a", 2).unwrap();
    assert_eq!(
        srv.suspension_challenge(&scope(), "op3"),
        None,
        "cleaned on rotation terminal"
    );
    assert!(matches!(
        srv.status(&scope(), "op3", "x"),
        StatusOutcome::Terminal { code, .. } if code == "rotation"
    ));
}

#[test]
fn n7_canonical_fingerprint_is_digest_form() {
    let srv = server_with(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
    );
    let e = put("op1", "doc", "d1", None, &[("t", "a")]);
    srv.receive(&intent("op1", "p1"), &e);
    let full = e.fingerprint("save", "p1");
    let got = srv.canonical_fingerprint(&scope(), "op1").unwrap();
    assert_eq!(got, fingerprint_digest(&full));
    assert_ne!(got, full);
}

// --- Module 9 Phase 11: server-truth diagnostic producer ---

use crate::diagnostics::{
    DiagnosticSink, DiagnosticsHandle, EvidenceDetail, EvidenceRecord, Level,
    Module as DiagnosticModule, Outcome as DiagnosticOutcome, ServerTruthEvidence, SessionConfig,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct CaptureSink {
    records: Mutex<Vec<EvidenceRecord>>,
}

impl CaptureSink {
    fn take(&self) -> Vec<EvidenceRecord> {
        self.records.lock().unwrap().clone()
    }
}

impl DiagnosticSink for CaptureSink {
    fn record(&self, record: EvidenceRecord) {
        self.records.lock().unwrap().push(record);
    }
}

struct PanicSink;

impl DiagnosticSink for PanicSink {
    fn record(&self, _record: EvidenceRecord) {
        panic!("sink exploded");
    }
}

fn diag_server(
    rec: AuthorityRecord,
    validator: Option<Validator>,
    sink: Arc<dyn DiagnosticSink>,
) -> ServerTruth {
    let srv = server_with(rec, validator);
    srv.set_diagnostics(DiagnosticsHandle::new(
        SessionConfig::test(Level::Light),
        sink,
    ));
    srv
}

fn server_detail(record: &EvidenceRecord) -> ServerTruthEvidence {
    match &record.detail {
        EvidenceDetail::ServerTruth(detail) => detail.clone(),
        other => panic!("expected server-truth detail, got {other:?}"),
    }
}

#[test]
fn receive_applied_duplicate_and_fingerprint_conflict_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let srv = diag_server(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        None,
        sink.clone(),
    );
    let e = put("op1", "doc", "d1", None, &[("t", "a")]);
    assert!(matches!(
        srv.receive(&intent("op1", "p1"), &e),
        ReceiveOutcome::Applied {
            duplicate: false,
            ..
        }
    ));
    assert!(matches!(
        srv.receive(&intent("op1", "p1"), &e),
        ReceiveOutcome::Applied {
            duplicate: true,
            ..
        }
    ));
    let conflict = srv.receive(&intent("op1", "p2"), &e);
    assert_eq!(
        conflict,
        ReceiveOutcome::Terminal {
            code: "fingerprint_mismatch".into(),
            definitive: true
        }
    );

    let records = sink.take();
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(reasons, vec!["applied", "duplicate", "terminal"]);
    assert!(
        records
            .iter()
            .all(|r| r.module == DiagnosticModule::ServerTruth)
    );
    assert_eq!(
        server_detail(&records[0]).conflict_class,
        Some(ConflictClass::RejectOnConflict)
    );
    assert_eq!(server_detail(&records[0]).revision, Some(1));
    assert!(!server_detail(&records[0]).duplicate);
    assert!(server_detail(&records[1]).duplicate);
    assert_eq!(
        server_detail(&records[2]).server_code.as_deref(),
        Some("fingerprint_mismatch")
    );
    assert_eq!(server_detail(&records[2]).definitive, Some(true));
    assert_eq!(records[2].outcome, Some(DiagnosticOutcome::Failed));
    assert_eq!(records[0].entity.operation_id.as_deref(), Some("op1"));
    assert_eq!(
        records[0].entity.scope.as_ref().unwrap().namespace,
        "tenant-a"
    );
    assert!(records.windows(2).all(|w| w[0].stamp.seq < w[1].stamp.seq));
}

#[test]
fn async_accept_execute_suspend_resume_abandon_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let srv = diag_server(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::AsyncCapture),
        None,
        sink.clone(),
    );
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert!(srv.suspend(&scope(), "op1", "need_input"));
    let challenge = srv.suspension_challenge(&scope(), "op1").unwrap();
    let bad = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: "wrong".into(),
    };
    assert_eq!(
        srv.resume(&scope(), "op1", &bad, false),
        Ok(ResumeOutcome::InvalidSignal)
    );
    let good = Signal {
        principal: "user".into(),
        code: "need_input".into(),
        fence: 1,
        nonce: challenge,
    };
    assert_eq!(
        srv.resume(&scope(), "op1", &good, false),
        Ok(ResumeOutcome::Resumed)
    );
    assert!(matches!(
        srv.execute(&scope(), "op1"),
        ExecuteOutcome::Applied { .. }
    ));

    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d2", None, &[("t", "x")]),
    );
    assert!(srv.suspend(&scope(), "op2", "fix_payload"));
    let ch2 = srv.suspension_challenge(&scope(), "op2").unwrap();
    let sig2 = Signal {
        principal: "user".into(),
        code: "fix_payload".into(),
        fence: 1,
        nonce: ch2,
    };
    assert!(srv.abandon(&scope(), "op2", &sig2));

    let records = sink.take();
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert_eq!(
        reasons,
        vec![
            "accepted",
            "suspended",
            "invalid_signal",
            "resumed",
            "applied",
            "accepted",
            "suspended",
            "abandoned",
        ]
    );
    assert_eq!(
        records[0].outcome,
        Some(DiagnosticOutcome::Deferred),
        "capture acceptance is not application"
    );
    assert_eq!(
        records[4].outcome,
        Some(DiagnosticOutcome::Succeeded),
        "execute Applied is the authoritative completion"
    );
    assert_eq!(server_detail(&records[4]).revision, Some(1));
}

#[test]
fn validator_terminal_and_future_generation_evidence() {
    fn val(kind: &MutationKind, _payload: &str) -> Validation {
        let _ = kind;
        Validation::Invalid("bad_shape")
    }
    let sink = Arc::new(CaptureSink::default());
    let srv = diag_server(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        Some(val),
        sink.clone(),
    );
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        out,
        ReceiveOutcome::Terminal {
            code: "bad_shape".into(),
            definitive: true
        }
    );

    let sink2 = Arc::new(CaptureSink::default());
    let srv2 = diag_server(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
        sink2.clone(),
    );
    srv2.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    let future = Envelope {
        scope: RecordScope::namespace("tenant-a", 9),
        ..put("op2", "doc", "d1", None, &[("t", "c")])
    };
    assert_eq!(
        srv2.receive(&intent("op2", "p2"), &future),
        ReceiveOutcome::FutureGeneration
    );

    let records = sink.take();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].reason_code, "terminal");
    assert_eq!(
        server_detail(&records[0]).server_code.as_deref(),
        Some("bad_shape")
    );
    let records2 = sink2.take();
    assert_eq!(records2.len(), 2);
    assert_eq!(records2[1].reason_code, "future_generation");
    assert_eq!(records2[1].outcome, Some(DiagnosticOutcome::Rejected));
}

#[test]
fn catch_up_rotate_and_handshake_evidence() {
    let sink = Arc::new(CaptureSink::default());
    let srv = diag_server(
        record("doc", ConflictClass::ServerOrdered, ApplyMode::SyncApply),
        None,
        sink.clone(),
    );
    srv.grant("alice", scope());
    assert_eq!(
        srv.handshake(ContractVersion::new(2, 0)),
        Err(HandshakeError::MajorMismatch {
            server: SERVER_CONTRACT,
            client: ContractVersion::new(2, 0)
        })
    );
    assert_eq!(
        srv.handshake(ContractVersion::new(1, 1)),
        Ok(ContractVersion::new(1, 1))
    );
    srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("t", "a")]),
    );
    assert_eq!(
        srv.catch_up("alice", &scope(), 0),
        Err(AccessError::NeedsSnapshot)
    );
    let caught = srv.catch_up("alice", &scope(), 0);
    assert!(caught.is_err());
    let caught = srv.catch_up("alice", &scope(), 1).unwrap();
    assert!(caught.entries.is_empty());
    srv.receive(
        &intent("op2", "p2"),
        &put("op2", "doc", "d1", Some(1), &[("t", "b")]),
    );
    let caught = srv.catch_up("alice", &scope(), 1).unwrap();
    assert_eq!(caught.entries.len(), 1);
    assert!(srv.rotate_generation("tenant-a", 2).is_ok());
    assert!(srv.rotate_generation("tenant-a", 2).is_err());

    let records = sink.take();
    let reasons: Vec<&str> = records.iter().map(|r| r.reason_code).collect();
    assert!(reasons.contains(&"major_mismatch"));
    assert!(reasons.contains(&"handshake"));
    assert!(reasons.contains(&"needs_snapshot"));
    assert!(reasons.contains(&"catch_up"));
    assert!(reasons.contains(&"generation_rotated"));
    assert!(reasons.contains(&"rotation_failed"));
    let catch_up = records
        .iter()
        .find(|r| r.reason_code == "catch_up")
        .unwrap();
    assert_eq!(server_detail(catch_up).entry_count, 1);
    assert_eq!(server_detail(catch_up).revision, Some(2));
    let rotated = records
        .iter()
        .find(|r| r.reason_code == "generation_rotated")
        .unwrap();
    assert_eq!(server_detail(rotated).generation, Some(2));
}

#[test]
fn outcomes_identical_with_none_noop_feed_and_panic_sink() {
    fn run(mode: u8) -> (String, String) {
        let sink = Arc::new(CaptureSink::default());
        let srv = match mode {
            0 => server_with(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
            ),
            1 => {
                let s = server_with(
                    record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                    None,
                );
                s.set_diagnostics(DiagnosticsHandle::noop());
                s
            }
            2 => diag_server(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
                sink.clone(),
            ),
            _ => diag_server(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
                Arc::new(PanicSink),
            ),
        };
        let e = put("op1", "doc", "d1", None, &[("t", "a")]);
        let first = srv.receive(&intent("op1", "p1"), &e);
        let dup = srv.receive(&intent("op1", "p1"), &e);
        let state = srv.entity(&scope(), "doc", "d1").unwrap();
        let reasons = sink
            .take()
            .iter()
            .map(|r| r.reason_code.to_string())
            .collect::<Vec<_>>()
            .join(",");
        (format!("{first:?}|{dup:?}|{:?}", state.version), reasons)
    }
    let baseline = run(0);
    assert!(baseline.1.is_empty());
    for mode in [1, 3] {
        let got = run(mode);
        assert_eq!(got.0, baseline.0, "mode {mode} changed authority outcome");
        assert!(got.1.is_empty());
    }
    let fed = run(2);
    assert_eq!(fed.0, baseline.0);
    assert_eq!(fed.1, "applied,duplicate");
}

// --- Module 9 Phase 12e: server-truth redacted inspection ---

use crate::diagnostics::Consistency;

#[test]
fn inspect_operation_and_entity_are_grant_gated_and_redacted() {
    let sink = Arc::new(CaptureSink::default());
    let srv = diag_server(
        record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
        None,
        sink.clone(),
    );
    srv.grant("alice", scope());
    let out = srv.receive(
        &intent("op1", "p1"),
        &put("op1", "doc", "d1", None, &[("secret", "SECRET-VALUE")]),
    );
    assert!(matches!(out, ReceiveOutcome::Applied { .. }));

    let inspected = srv.inspect_operation("alice", &scope(), "op1").unwrap();
    assert_eq!(inspected.consistency, Consistency::PerModuleAtomic);
    assert_eq!(inspected.session_id(), Some("test-session"));
    assert_eq!(
        inspected.at_seq(),
        Some(1),
        "one receive stamped before capture"
    );
    let view = inspected.value.expect("operation exists");
    assert_eq!(view.state, ServerOpStateKind::Applied);
    assert_eq!(view.revision, Some(1));
    assert_eq!(view.definitive, Some(true));
    assert_eq!(view.conflict_class, Some(ConflictClass::RejectOnConflict));
    assert_eq!(view.fact_class.as_deref(), Some("doc"));
    assert!(
        !format!("{view:?}").contains("SECRET-VALUE"),
        "domain field values must never project: {view:?}"
    );

    // Missing operation is an empty success; ungranted is a typed error.
    let missing = srv.inspect_operation("alice", &scope(), "nope").unwrap();
    assert_eq!(missing.value, None);
    let denied = srv
        .inspect_operation("mallory", &scope(), "op1")
        .expect_err("ungranted read must fail typed");
    assert_eq!(denied.module, DiagnosticModule::ServerTruth);
    assert_eq!(denied.code, "revoked");

    let entity = srv.inspect_entity("alice", &scope(), "doc", "d1").unwrap();
    assert_eq!(entity.consistency, Consistency::PerModuleAtomic);
    let entity = entity.value.expect("entity exists");
    assert_eq!(entity.version, 1);
    assert!(!entity.tombstone);
    assert_eq!(entity.fact_class, "doc");
    assert_eq!(entity.entity_id, "d1");
    assert!(
        !format!("{entity:?}").contains("SECRET-VALUE"),
        "entity domain fields must never project"
    );
    let denied = srv
        .inspect_entity("mallory", &scope(), "doc", "d1")
        .expect_err("ungranted entity read must fail typed");
    assert_eq!(denied.code, "revoked");
    assert_eq!(
        srv.inspect_entity("alice", &scope(), "doc", "missing")
            .unwrap()
            .value,
        None
    );
}

#[test]
fn client_projection_is_local_state_not_server_projection() {
    // ClientProjection caches full server state locally by design;
    // that local cache is not a server diagnostic projection and
    // must not be conflated with one.
    let mut proj = ClientProjection::new();
    let entry = LogEntry {
        revision: 1,
        scope: scope(),
        fact_class: "doc".to_string(),
        entity_id: "d1".to_string(),
        state: Some(EntityState {
            fields: fields(&[("secret", "SECRET-VALUE")]),
            facts: vec![],
            tombstone: false,
            version: 1,
            last_seq: Some(1),
        }),
        deleted: false,
    };
    proj.apply_checkpoint(&[entry], 1, true, &|_, _| false)
        .unwrap();
    let local = proj
        .entity("doc", "d1")
        .expect("local cache holds full state");
    assert_eq!(
        local.fields.get("secret").map(|s| s.as_str()),
        Some("SECRET-VALUE"),
        "client-local cache retains domain fields by design"
    );
}

#[test]
fn inspect_outcomes_identical_with_none_noop_feed_and_panic_sink() {
    fn run(mode: u8) -> (String, Vec<String>) {
        let sink = Arc::new(CaptureSink::default());
        let srv = match mode {
            0 => server_with(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
            ),
            1 => {
                let s = server_with(
                    record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                    None,
                );
                s.set_diagnostics(DiagnosticsHandle::noop());
                s
            }
            2 => diag_server(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
                sink.clone(),
            ),
            _ => diag_server(
                record("doc", ConflictClass::RejectOnConflict, ApplyMode::SyncApply),
                None,
                Arc::new(PanicSink),
            ),
        };
        srv.grant("alice", scope());
        let first = srv.receive(
            &intent("op1", "p1"),
            &put("op1", "doc", "d1", None, &[("t", "a")]),
        );
        let inspected = srv.inspect_operation("alice", &scope(), "op1").unwrap();
        let reasons = sink
            .take()
            .iter()
            .map(|r| r.reason_code.to_string())
            .collect::<Vec<_>>();
        (format!("{first:?}|{:?}", inspected.value), reasons)
    }
    let baseline = run(0);
    assert!(baseline.1.is_empty());
    for mode in [1, 3] {
        let got = run(mode);
        assert_eq!(got.0, baseline.0, "mode {mode} changed authority outcome");
        assert!(got.1.is_empty());
    }
    let fed = run(2);
    assert_eq!(fed.0, baseline.0);
    assert_eq!(fed.1, vec!["applied".to_string()]);
}
