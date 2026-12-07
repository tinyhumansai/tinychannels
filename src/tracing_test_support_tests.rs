use super::*;

#[test]
fn events_inside_spans_are_captured_with_their_fields() {
    let (logs, _guard) = capture_logs();
    let parent = tracing::info_span!("parent");
    let span = tracing::info_span!("turn", chat = tracing::field::Empty);
    span.record("chat", "c1");
    span.follows_from(&parent);

    span.in_scope(|| tracing::warn!(chat = "c1", "edit failed"));

    assert_eq!(logs.lines(), vec![r#"WARN edit failed chat="c1""#]);
    assert_eq!(logs.line_with("edit failed"), logs.lines()[0]);
    assert!(logs.find(&["edit failed", "chat=\"c2\""]).is_none());
}

#[test]
#[should_panic(expected = "no event containing \"sent\" in [\"INFO queued\"]")]
fn a_missing_line_names_every_captured_event() {
    let (logs, _guard) = capture_logs();
    tracing::info!("queued");

    logs.line_with("sent");
}
