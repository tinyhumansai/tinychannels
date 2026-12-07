//! Failure and recovery paths of the draft, thinking, filler and finalize
//! steps, with the diagnostics each one logs.

use super::*;
use crate::delivery::progressive::bubbles::{
    flush_thinking_message, send_filler_message, send_typing_indicator,
};
use crate::delivery::progressive::draft::flush_streaming_edit;
use crate::delivery::progressive::finalize::{
    abort_channel_reply, delete_channel_message, delete_ephemeral_messages, finalize_channel_reply,
    send_channel_reply,
};
use crate::tracing_test_support::capture_logs;

fn partial_without_primary() -> ProgressiveSendError {
    ProgressiveSendError::PartialOutcome(Box::new(ChannelSendOutcome {
        receipt: MessageReceipt {
            platform_message_ids: vec!["p1".into(), "p2".into()],
            ..Default::default()
        },
        ..Default::default()
    }))
}

fn empty_partial() -> ProgressiveSendError {
    ProgressiveSendError::PartialOutcome(Box::default())
}

fn unsupported_content() -> ProgressiveSendError {
    ProgressiveSendError::UnsupportedContent
}

fn drafted(id: &str) -> StreamingState {
    StreamingState {
        content: "draft text".into(),
        message_id: Some(id.into()),
        ..Default::default()
    }
}

fn thinking(id: &str) -> StreamingState {
    StreamingState {
        thinking_accumulator: "weighing options".into(),
        thinking_message_id: Some(id.into()),
        ..Default::default()
    }
}

// ── typing indicator ───────────────────────────────────────────────────────

#[tokio::test]
async fn typing_failures_are_counted_reset_on_recovery_and_latched_when_repeated() {
    let sender = FakeSender::default();
    for outcome in [
        Outcome::Err(unavailable),
        Outcome::Err(other),
        Outcome::Ok(Value::Null),
        Outcome::Err(other),
        Outcome::Err(other),
    ] {
        FakeSender::script(&sender.typings, outcome);
    }
    let mut state = TypingState::default();
    let (logs, _guard) = capture_logs();

    send_typing_indicator(&sender, "typing-chan", &mut state).await;
    assert_eq!(state.failures, 0, "an unavailable sender is not a failure");
    send_typing_indicator(&sender, "typing-chan", &mut state).await;
    assert_eq!(state.failures, 1);
    send_typing_indicator(&sender, "typing-chan", &mut state).await;
    assert_eq!(state.failures, 0);
    send_typing_indicator(&sender, "typing-chan", &mut state).await;
    send_typing_indicator(&sender, "typing-chan", &mut state).await;
    assert!(state.disabled);
    send_typing_indicator(&sender, "typing-chan", &mut state).await;

    assert_eq!(
        sender.calls().len(),
        5,
        "a disabled indicator stops calling"
    );
    assert!(
        logs.find(&["recovered channel='typing-chan' after 1 failure(s)"])
            .is_some()
    );
    assert!(logs.find(&["indicator failed", "(failures=2/2)"]).is_some());
    assert!(
        logs.find(&[
            "INFO",
            "disabling typing indicator for channel='typing-chan'"
        ])
        .is_some()
    );
}

// ── thinking bubble ────────────────────────────────────────────────────────

#[test]
fn thinking_text_is_cut_on_a_char_boundary_below_the_display_cap() {
    let accumulator = format!("{}é", "a".repeat(MAX_THINKING_DISPLAY_CHARS - 1));
    let text = thinking_bubble_text(&accumulator).unwrap();
    assert_eq!(
        text,
        format!(
            "💭 Thinking:\n_{}…_",
            "a".repeat(MAX_THINKING_DISPLAY_CHARS - 1)
        )
    );
}

#[tokio::test]
async fn thinking_edits_skip_a_latched_provider_without_calling_the_backend() {
    let sender = FakeSender::default();
    mark_channel_edits_unsupported("thinkinglatch:1");
    let mut state = thinking("t1");
    let (logs, _guard) = capture_logs();

    flush_thinking_message(&sender, "thinkinglatch:1", &mut state, true).await;

    assert!(sender.calls().is_empty());
    assert!(state.thinking_edit_disabled);
    assert_eq!(state.thinking_message_id.as_deref(), Some("t1"));
    assert!(
        logs.find(&["skipping edit channel='thinkinglatch:1' msg_id=t1"])
            .is_some()
    );
}

#[tokio::test]
async fn each_thinking_edit_failure_maps_to_its_own_recovery() {
    let sender = FakeSender::default();
    for outcome in [
        Outcome::Err(unsupported),
        Outcome::Err(gone),
        Outcome::Err(other),
        Outcome::Err(empty_partial),
        Outcome::Err(unsupported_content),
    ] {
        FakeSender::script(&sender.edits, outcome);
    }
    let (logs, _guard) = capture_logs();

    let mut no_route = thinking("t-route");
    flush_thinking_message(&sender, "thinkingedit", &mut no_route, false).await;
    assert!(no_route.thinking_edit_disabled);
    assert_eq!(no_route.thinking_message_id.as_deref(), Some("t-route"));
    assert!(
        !channel_edits_unsupported("thinkingedit"),
        "a per-turn latch must not mark the process-wide one"
    );

    let mut gone_bubble = thinking("t-gone");
    flush_thinking_message(&sender, "thinkingedit", &mut gone_bubble, false).await;
    assert_eq!(gone_bubble.thinking_message_id, None);
    assert!(gone_bubble.thinking_edit_disabled);

    let mut transient = thinking("t-502");
    flush_thinking_message(&sender, "thinkingedit", &mut transient, false).await;
    assert_eq!(transient.thinking_message_id.as_deref(), Some("t-502"));
    assert!(!transient.thinking_edit_disabled);

    let mut uncertain = thinking("t-partial");
    flush_thinking_message(&sender, "thinkingedit", &mut uncertain, false).await;
    assert!(uncertain.thinking_edit_disabled);
    assert_eq!(uncertain.thinking_message_id.as_deref(), Some("t-partial"));

    let mut refused = thinking("t-content");
    flush_thinking_message(&sender, "thinkingedit", &mut refused, false).await;
    assert!(refused.thinking_edit_disabled);

    assert!(
        logs.find(&["INFO", "msg_id=t-route", "keeping id"])
            .is_some()
    );
    assert!(logs.find(&["INFO", "msg_id=t-gone", "(404)"]).is_some());
    assert!(logs.find(&["edit failed", "msg_id=t-502"]).is_some());
    assert!(
        logs.find(&["ERROR", "uncertain outcome", "msg_id=t-partial"])
            .is_some()
    );
}

#[tokio::test]
async fn a_failed_first_thinking_send_fences_further_thinking_flushes() {
    let sender = FakeSender::default();
    FakeSender::script(&sender.sends, Outcome::Err(other));
    let mut state = StreamingState {
        thinking_accumulator: "planning".into(),
        ..Default::default()
    };
    let (logs, _guard) = capture_logs();

    flush_thinking_message(&sender, "thinkingsend", &mut state, false).await;

    assert!(state.thinking_sent && state.thinking_delivery_uncertain);
    assert!(state.thinking_edit_disabled);
    assert_eq!(state.thinking_message_id, None);
    assert!(
        logs.find(&["WARN", "failed to send thinking msg channel='thinkingsend'"])
            .is_some()
    );
}

#[tokio::test]
async fn a_sent_thinking_bubble_records_its_id() {
    let sender = FakeSender::default();
    let mut state = StreamingState {
        thinking_accumulator: "planning".into(),
        ..Default::default()
    };
    let (logs, _guard) = capture_logs();

    flush_thinking_message(&sender, "thinkingok", &mut state, false).await;

    assert_eq!(state.thinking_message_id.as_deref(), Some("m1"));
    assert!(
        logs.find(&["thinking msg sent channel='thinkingok' msg_id=m1"])
            .is_some()
    );
}

// ── fillers ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn filler_outcomes_record_cleanup_ids_or_fence_further_fillers() {
    let sender = FakeSender::default();
    let (logs, _guard) = capture_logs();

    let mut sent = StreamingState::default();
    send_filler_message(&sender, "fillerchan", &mut sent).await;
    assert_eq!(sent.filler_message_ids, ["m1"]);
    assert!(!sent.filler_disabled);
    assert!(
        logs.find(&["[filler] sent channel='fillerchan'", "msg_id=m1"])
            .is_some()
    );

    FakeSender::script(&sender.sends, Outcome::Err(empty_partial));
    let mut uncertain = StreamingState::default();
    send_filler_message(&sender, "fillerchan", &mut uncertain).await;
    assert!(uncertain.filler_message_ids.is_empty());
    assert!(uncertain.filler_message_receipts.is_empty());
    assert!(uncertain.filler_delivery_uncertain && uncertain.filler_disabled);

    FakeSender::script(&sender.sends, Outcome::Err(other));
    let mut failed = StreamingState::default();
    send_filler_message(&sender, "fillerchan", &mut failed).await;
    assert!(failed.filler_delivery_uncertain && failed.filler_disabled);
    assert!(
        logs.find(&["WARN", "disabling future fillers channel='fillerchan'"])
            .is_some()
    );
}

// ── draft ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn draft_edits_skip_a_latched_provider_without_calling_the_backend() {
    let sender = FakeSender::default();
    mark_channel_edits_unsupported("draftlatch:1");
    let mut state = drafted("d1");
    let (logs, _guard) = capture_logs();

    flush_streaming_edit(&sender, "draftlatch:1", &mut state, true).await;

    assert!(sender.calls().is_empty());
    assert!(state.edit_disabled);
    assert_eq!(state.message_id.as_deref(), Some("d1"));
    assert!(
        logs.find(&["skipping edit channel='draftlatch:1' msg_id=d1"])
            .is_some()
    );
}

#[tokio::test]
async fn each_draft_edit_failure_maps_to_its_own_recovery() {
    let sender = FakeSender::default();
    for outcome in [
        Outcome::Err(unsupported),
        Outcome::Err(gone),
        Outcome::Err(other),
        Outcome::Err(other),
        Outcome::Err(empty_partial),
    ] {
        FakeSender::script(&sender.edits, outcome);
    }
    let (logs, _guard) = capture_logs();

    let mut no_route = drafted("d-route");
    flush_streaming_edit(&sender, "draftedit", &mut no_route, false).await;
    assert!(no_route.edit_disabled);
    assert_eq!(no_route.message_id.as_deref(), Some("d-route"));
    assert!(!channel_edits_unsupported("draftedit"));

    let mut gone_draft = drafted("d-gone");
    flush_streaming_edit(&sender, "draftedit", &mut gone_draft, false).await;
    assert_eq!(gone_draft.message_id, None);

    let mut flaky = drafted("d-502");
    flush_streaming_edit(&sender, "draftedit", &mut flaky, false).await;
    assert_eq!(flaky.edit_failures, 1);
    assert!(!flaky.edit_disabled);
    flaky.dirty = true;
    flush_streaming_edit(&sender, "draftedit", &mut flaky, false).await;
    assert_eq!(flaky.edit_failures, MAX_EDIT_FAILURES);
    assert!(flaky.edit_disabled);

    let mut uncertain = drafted("d-partial");
    flush_streaming_edit(&sender, "draftedit", &mut uncertain, false).await;
    assert!(uncertain.edit_disabled);
    assert_eq!(uncertain.message_id.as_deref(), Some("d-partial"));

    assert!(
        logs.find(&["INFO", "msg_id=d-route", "keeping id for finalize"])
            .is_some()
    );
    assert!(logs.find(&["INFO", "msg_id=d-gone", "(404)"]).is_some());
    assert!(
        logs.find(&["WARN", "msg_id=d-502", "(failures=2/2)"])
            .is_some()
    );
    assert!(
        logs.find(&["giving up on progressive edits for channel='draftedit'"])
            .is_some()
    );
    assert!(
        logs.find(&["ERROR", "uncertain outcome", "msg_id=d-partial"])
            .is_some()
    );
}

#[tokio::test]
async fn a_draft_sent_as_several_messages_is_not_edited() {
    let sender = FakeSender::default();
    FakeSender::script(
        &sender.sends,
        Outcome::Ok(json!({ "platformMessageIds": ["a", "b"] })),
    );
    let mut state = StreamingState {
        content: "long draft".into(),
        ..Default::default()
    };

    flush_streaming_edit(&sender, "draftmulti", &mut state, false).await;

    assert_eq!(state.message_id.as_deref(), Some("a"));
    assert_eq!(state.message_ids, ["a", "b"]);
    assert!(state.edit_disabled);
}

#[tokio::test]
async fn a_partial_first_draft_uses_its_first_part_when_no_primary_id_is_named() {
    let sender = FakeSender::default();
    FakeSender::script(&sender.sends, Outcome::Err(partial_without_primary));
    let mut state = StreamingState {
        content: "draft".into(),
        ..Default::default()
    };

    flush_streaming_edit(&sender, "draftpartial", &mut state, false).await;

    assert_eq!(state.message_id.as_deref(), Some("p1"));
    assert_eq!(state.message_ids, ["p1", "p2"]);
    assert!(state.draft_sent && state.delivery_uncertain && state.edit_disabled);
}

#[tokio::test]
async fn a_failed_first_draft_send_is_treated_as_uncertain() {
    let sender = FakeSender::default();
    FakeSender::script(&sender.sends, Outcome::Err(other));
    let mut state = StreamingState {
        content: "draft".into(),
        ..Default::default()
    };
    let (logs, _guard) = capture_logs();

    flush_streaming_edit(&sender, "draftfail", &mut state, false).await;

    assert!(state.draft_sent && state.delivery_uncertain && state.edit_disabled);
    assert!(
        logs.find(&[
            "WARN",
            "initial send outcome is uncertain channel='draftfail'"
        ])
        .is_some()
    );
}

// ── finalize ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn reply_and_delete_outcomes_are_logged_per_kind() {
    let sender = FakeSender::default();
    FakeSender::script(
        &sender.sends,
        Outcome::Ok(json!({ "id": "r1", "ok": true })),
    );
    FakeSender::script(&sender.sends, Outcome::Err(unavailable));
    FakeSender::script(&sender.sends, Outcome::Err(other));
    for outcome in [
        Outcome::Err(unavailable),
        Outcome::Err(gone),
        Outcome::Err(other),
    ] {
        FakeSender::script(&sender.deletes, outcome);
    }
    let (logs, _guard) = capture_logs();

    send_channel_reply(&sender, "finalchan", "one").await;
    send_channel_reply(&sender, "finalchan", "two").await;
    send_channel_reply(&sender, "finalchan", "three").await;
    delete_channel_message(&sender, "finalchan", "x-unavailable").await;
    delete_channel_message(&sender, "finalchan", "x-gone").await;
    delete_channel_message(&sender, "finalchan", "x-502").await;

    assert!(
        logs.find(&[
            "INFO",
            "reply sent to channel='finalchan' response_fields=2"
        ])
        .is_some()
    );
    assert!(
        logs.find(&["ERROR", "cannot reply to channel='finalchan'"])
            .is_some()
    );
    assert!(
        logs.find(&[
            "ERROR",
            "failed to send reply to channel='finalchan'",
            "502 Bad Gateway"
        ])
        .is_some()
    );
    assert!(
        logs.lines()
            .iter()
            .all(|line| !line.contains("x-unavailable")),
        "an unavailable sender deletes nothing and logs nothing"
    );
    assert!(
        logs.find(&["INFO", "msg_id=x-gone", "already gone"])
            .is_some()
    );
    assert!(
        logs.find(&["WARN", "failed to delete ephemeral msg", "msg_id=x-502"])
            .is_some()
    );
}

#[tokio::test]
async fn a_message_shared_by_two_receipts_is_deleted_once() {
    let sender = FakeSender::default();
    let receipt = |ids: &[&str]| MessageReceipt {
        platform_message_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        ..Default::default()
    };

    delete_ephemeral_messages(
        &sender,
        "finalchan",
        vec!["b".into(), "c".into()],
        vec![receipt(&["a", "b"]), receipt(&["b"])],
    )
    .await;

    assert_eq!(
        sender.calls(),
        vec![
            Call::Delete("a".into()),
            Call::Delete("b".into()),
            Call::Delete("c".into())
        ]
    );
}

#[tokio::test]
async fn a_latched_provider_finalizes_by_replacing_the_draft() {
    let sender = FakeSender::default();
    mark_channel_edits_unsupported("finallatch:1");
    let mut state = drafted("d1");
    let (logs, _guard) = capture_logs();

    finalize_channel_reply(&sender, "finallatch:1", &mut state, "final", true).await;

    assert_eq!(
        sender.calls(),
        vec![Call::Delete("d1".into()), Call::Send("final".into())]
    );
    assert!(
        logs.find(&["final edit skipped channel='finallatch:1' msg_id=d1"])
            .is_some()
    );
}

#[tokio::test]
async fn each_final_edit_outcome_keeps_exactly_one_visible_reply() {
    type Expect = fn(&[Call]) -> bool;
    type Case = (fn() -> ProgressiveSendError, &'static str, Expect);
    let cases: [Case; 5] = [
        (gone, "(404), sending fresh", |calls| {
            calls[1..] == [Call::Send("final".into())]
        }),
        (unsupported, "no edit route, deleting the draft", |calls| {
            calls[1..] == [Call::Delete("d1".into()), Call::Send("final".into())]
        }),
        (other, "deleting orphan draft", |calls| {
            calls[1..] == [Call::Delete("d1".into()), Call::Send("final".into())]
        }),
        (empty_partial, "skipping replacement", |calls| {
            calls.len() == 1
        }),
        (unsupported_content, "retaining draft", |calls| {
            calls.len() == 1
        }),
    ];
    for (error, logged, expect) in cases {
        let sender = FakeSender::default();
        FakeSender::script(&sender.edits, Outcome::Err(error));
        let mut state = drafted("d1");
        let (logs, guard) = capture_logs();

        finalize_channel_reply(&sender, "finaledit", &mut state, "final", false).await;
        drop(guard);

        let calls = sender.calls();
        assert_eq!(calls[0], Call::Edit("d1".into(), "final".into()));
        assert!(expect(&calls), "{logged}: {calls:?}");
        assert!(
            logs.find(&["channel='finaledit' msg_id=d1", logged])
                .is_some(),
            "{logged}: {:?}",
            logs.lines()
        );
    }
    assert!(!channel_edits_unsupported("finaledit"));
}

#[tokio::test]
async fn a_successful_final_edit_is_logged_with_its_length() {
    let sender = FakeSender::default();
    let mut state = drafted("d1");
    let (logs, _guard) = capture_logs();

    finalize_channel_reply(&sender, "finalok", &mut state, "final", false).await;

    assert_eq!(
        sender.calls(),
        vec![Call::Edit("d1".into(), "final".into())]
    );
    assert!(
        logs.find(&["final edit ok channel='finalok' msg_id=d1 chars=5"])
            .is_some()
    );
}

#[tokio::test]
async fn an_id_less_draft_still_gets_the_final_reply() {
    let sender = FakeSender::default();
    let mut state = StreamingState {
        draft_sent: true,
        ..Default::default()
    };
    let (logs, _guard) = capture_logs();

    finalize_channel_reply(&sender, "finalidless", &mut state, "final", false).await;

    assert_eq!(sender.calls(), vec![Call::Send("final".into())]);
    assert!(
        logs.find(&["WARN", "id-less draft exists", "channel='finalidless'"])
            .is_some()
    );
}

#[tokio::test]
async fn cleanup_deletes_a_thinking_bubble_known_only_by_its_primary_id() {
    let sender = FakeSender::default();
    let mut state = StreamingState {
        thinking_message_id: Some("t1".into()),
        thinking_message_ids: vec!["t0".into()],
        ..Default::default()
    };

    finalize_channel_reply(&sender, "finalthink", &mut state, "final", false).await;

    assert_eq!(
        sender.calls(),
        vec![
            Call::Send("final".into()),
            Call::Delete("t0".into()),
            Call::Delete("t1".into())
        ]
    );
    assert_eq!(state.thinking_message_id, None);
}

#[tokio::test]
async fn aborting_deletes_a_draft_known_only_by_its_primary_id() {
    let sender = FakeSender::default();
    let mut state = drafted("d1");

    abort_channel_reply(&sender, "finalabort", &mut state).await;

    assert_eq!(sender.calls(), vec![Call::Delete("d1".into())]);
    assert_eq!(state.message_id, None);
}
