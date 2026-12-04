use super::*;

// ── IRC message parsing ──────────────────────────────────

#[test]
fn parse_privmsg_with_prefix() {
    let msg = IrcMessage::parse(":nick!user@host PRIVMSG #channel :Hello world").unwrap();
    assert_eq!(msg.prefix.as_deref(), Some("nick!user@host"));
    assert_eq!(msg.command, "PRIVMSG");
    assert_eq!(msg.params, vec!["#channel", "Hello world"]);
}

#[test]
fn parse_privmsg_dm() {
    let msg = IrcMessage::parse(":alice!a@host PRIVMSG botname :hi there").unwrap();
    assert_eq!(msg.command, "PRIVMSG");
    assert_eq!(msg.params, vec!["botname", "hi there"]);
    assert_eq!(msg.nick(), Some("alice"));
}

#[test]
fn parse_ping() {
    let msg = IrcMessage::parse("PING :server.example.com").unwrap();
    assert!(msg.prefix.is_none());
    assert_eq!(msg.command, "PING");
    assert_eq!(msg.params, vec!["server.example.com"]);
}

#[test]
fn parse_numeric_reply() {
    let msg = IrcMessage::parse(":server 001 botname :Welcome to the IRC network").unwrap();
    assert_eq!(msg.prefix.as_deref(), Some("server"));
    assert_eq!(msg.command, "001");
    assert_eq!(msg.params, vec!["botname", "Welcome to the IRC network"]);
}

#[test]
fn parse_no_trailing() {
    let msg = IrcMessage::parse(":server 433 * botname").unwrap();
    assert_eq!(msg.command, "433");
    assert_eq!(msg.params, vec!["*", "botname"]);
}

#[test]
fn parse_cap_ack() {
    let msg = IrcMessage::parse(":server CAP * ACK :sasl").unwrap();
    assert_eq!(msg.command, "CAP");
    assert_eq!(msg.params, vec!["*", "ACK", "sasl"]);
}

#[test]
fn parse_empty_line_returns_none() {
    assert!(IrcMessage::parse("").is_none());
    assert!(IrcMessage::parse("\r\n").is_none());
}

#[test]
fn parse_strips_crlf() {
    let msg = IrcMessage::parse("PING :test\r\n").unwrap();
    assert_eq!(msg.params, vec!["test"]);
}

#[test]
fn parse_command_uppercase() {
    let msg = IrcMessage::parse("ping :test").unwrap();
    assert_eq!(msg.command, "PING");
}

#[test]
fn nick_extraction_full_prefix() {
    let msg = IrcMessage::parse(":nick!user@host PRIVMSG #ch :msg").unwrap();
    assert_eq!(msg.nick(), Some("nick"));
}

#[test]
fn nick_extraction_nick_only() {
    let msg = IrcMessage::parse(":server 001 bot :Welcome").unwrap();
    assert_eq!(msg.nick(), Some("server"));
}

#[test]
fn nick_extraction_no_prefix() {
    let msg = IrcMessage::parse("PING :token").unwrap();
    assert_eq!(msg.nick(), None);
}

#[test]
fn parse_authenticate_plus() {
    let msg = IrcMessage::parse("AUTHENTICATE +").unwrap();
    assert_eq!(msg.command, "AUTHENTICATE");
    assert_eq!(msg.params, vec!["+"]);
}

// ── SASL PLAIN encoding ─────────────────────────────────

#[test]
fn sasl_plain_encode() {
    let encoded = encode_sasl_plain("jilles", "sesame");
    // \0jilles\0sesame → base64
    assert_eq!(encoded, "AGppbGxlcwBzZXNhbWU=");
}

#[test]
fn sasl_plain_empty_password() {
    let encoded = encode_sasl_plain("nick", "");
    // \0nick\0 → base64
    assert_eq!(encoded, "AG5pY2sA");
}

// ── Message splitting ───────────────────────────────────

#[test]
fn split_short_message() {
    let chunks = split_message("hello", 400);
    assert_eq!(chunks, vec!["hello"]);
}

#[test]
fn split_long_message() {
    let msg = "a".repeat(800);
    let chunks = split_message(&msg, 400);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].len(), 400);
    assert_eq!(chunks[1].len(), 400);
}

#[test]
fn split_exact_boundary() {
    let msg = "a".repeat(400);
    let chunks = split_message(&msg, 400);
    assert_eq!(chunks.len(), 1);
}

#[test]
fn split_unicode_safe() {
    // 'é' is 2 bytes in UTF-8; splitting at byte 3 would split mid-char
    let msg = "ééé"; // 6 bytes
    let chunks = split_message(msg, 3);
    // Should split at char boundary (2 bytes), not mid-char
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0], "é");
    assert_eq!(chunks[1], "é");
    assert_eq!(chunks[2], "é");
}

#[test]
fn split_empty_message() {
    let chunks = split_message("", 400);
    assert_eq!(chunks, vec![""]);
}

#[test]
fn split_newlines_into_separate_lines() {
    let chunks = split_message("line one\nline two\nline three", 400);
    assert_eq!(chunks, vec!["line one", "line two", "line three"]);
}

#[test]
fn split_crlf_newlines() {
    let chunks = split_message("hello\r\nworld", 400);
    assert_eq!(chunks, vec!["hello", "world"]);
}

#[test]
fn split_skips_empty_lines() {
    let chunks = split_message("hello\n\n\nworld", 400);
    assert_eq!(chunks, vec!["hello", "world"]);
}

#[test]
fn split_trailing_newline() {
    let chunks = split_message("hello\n", 400);
    assert_eq!(chunks, vec!["hello"]);
}

#[test]
fn split_multiline_with_long_line() {
    let long = "a".repeat(800);
    let msg = format!("short\n{long}\nend");
    let chunks = split_message(&msg, 400);
    assert_eq!(chunks.len(), 4);
    assert_eq!(chunks[0], "short");
    assert_eq!(chunks[1].len(), 400);
    assert_eq!(chunks[2].len(), 400);
    assert_eq!(chunks[3], "end");
}

#[test]
fn split_only_newlines() {
    let chunks = split_message("\n\n\n", 400);
    assert_eq!(chunks, vec![""]);
}

// ── Allowlist ───────────────────────────────────────────

#[test]
fn wildcard_allows_anyone() {
    let ch = make_channel();
    // Default make_channel has wildcard
    assert!(ch.is_user_allowed(Some("anyone")));
    assert!(ch.is_user_allowed(Some("stranger")));
}

#[test]
fn specific_user_allowed() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.test".into(),
        port: 6697,
        nickname: "bot".into(),
        username: None,
        channels: vec![],
        allowed_users: vec!["alice".into(), "bob".into()],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    });
    assert!(ch.is_user_allowed(Some("alice")));
    assert!(ch.is_user_allowed(Some("bob")));
    assert!(!ch.is_user_allowed(Some("eve")));
}

#[test]
fn allowlist_case_insensitive() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.test".into(),
        port: 6697,
        nickname: "bot".into(),
        username: None,
        channels: vec![],
        allowed_users: vec!["Alice".into()],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    });
    assert!(ch.is_user_allowed(Some("alice")));
    assert!(ch.is_user_allowed(Some("ALICE")));
    assert!(ch.is_user_allowed(Some("Alice")));
}

#[test]
fn empty_allowlist_denies_all() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.test".into(),
        port: 6697,
        nickname: "bot".into(),
        username: None,
        channels: vec![],
        allowed_users: vec![],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    });
    assert!(!ch.is_user_allowed(Some("anyone")));
}

#[test]
fn senders_without_an_account_only_pass_a_wildcard() {
    assert!(make_channel().is_user_allowed(None));
    let ch = IrcChannel::new(IrcChannelConfig {
        allowed_users: vec!["alice".into()],
        ..make_channel_config()
    });
    assert!(!ch.is_user_allowed(None));
    assert!(ch.is_user_allowed(Some("alice")));
}

#[test]
fn parse_reads_the_account_tag_and_ignores_client_tags() {
    let msg = IrcMessage::parse(
        "@time=2024-01-01T00:00:00Z;account=al\\sice\\:x :nick!u@h PRIVMSG #c :hi",
    )
    .unwrap();
    assert_eq!(msg.account.as_deref(), Some("al ice;x"));
    assert_eq!(msg.nick(), Some("nick"));
    assert_eq!(msg.command, "PRIVMSG");
    assert_eq!(msg.params, vec!["#c", "hi"]);

    let client = IrcMessage::parse("@+account=alice :nick!u@h PRIVMSG #c :hi").unwrap();
    assert_eq!(client.account, None);
    let empty = IrcMessage::parse("@account= :nick!u@h PRIVMSG #c :hi").unwrap();
    assert_eq!(empty.account, None);
    assert!(IrcMessage::parse("@account=alice").is_none());
}

// ── Constructor ─────────────────────────────────────────

#[test]
fn new_defaults_username_to_nickname() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.test".into(),
        port: 6697,
        nickname: "mybot".into(),
        username: None,
        channels: vec![],
        allowed_users: vec![],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    });
    assert_eq!(ch.username, "mybot");
}

#[test]
fn new_uses_explicit_username() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.test".into(),
        port: 6697,
        nickname: "mybot".into(),
        username: Some("customuser".into()),
        channels: vec![],
        allowed_users: vec![],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    });
    assert_eq!(ch.username, "customuser");
    assert_eq!(ch.nickname, "mybot");
}

#[test]
fn name_returns_irc() {
    let ch = make_channel();
    assert_eq!(crate::channel::ChannelAdapter::descriptor(&ch).id, "irc");
}

#[test]
fn new_stores_all_fields() {
    let ch = IrcChannel::new(IrcChannelConfig {
        server: "irc.example.com".into(),
        port: 6697,
        nickname: "zcbot".into(),
        username: Some("openhuman".into()),
        channels: vec!["#test".into()],
        allowed_users: vec!["alice".into()],
        server_password: Some("serverpass".into()),
        nickserv_password: Some("nspass".into()),
        sasl_password: Some("saslpass".into()),
        verify_tls: false,
    });
    assert_eq!(ch.server, "irc.example.com");
    assert_eq!(ch.port, 6697);
    assert_eq!(ch.nickname, "zcbot");
    assert_eq!(ch.username, "openhuman");
    assert_eq!(ch.channels, vec!["#test"]);
    assert_eq!(ch.allowed_users, vec!["alice"]);
    assert_eq!(ch.server_password.as_deref(), Some("serverpass"));
    assert_eq!(ch.nickserv_password.as_deref(), Some("nspass"));
    assert_eq!(ch.sasl_password.as_deref(), Some("saslpass"));
    assert!(!ch.verify_tls);
}

// ── Config serde ────────────────────────────────────────

#[test]
fn irc_config_serde_roundtrip() {
    use crate::config::IrcConfig;

    let config = IrcConfig {
        server: "irc.example.com".into(),
        port: 6697,
        nickname: "zcbot".into(),
        username: Some("openhuman".into()),
        channels: vec!["#test".into(), "#dev".into()],
        allowed_users: vec!["alice".into()],
        server_password: None,
        nickserv_password: Some("secret".into()),
        sasl_password: None,
        verify_tls: Some(true),
    };

    let toml_str = toml::to_string(&config).unwrap();
    let parsed: IrcConfig = toml::from_str(&toml_str).unwrap();
    assert_eq!(parsed.server, "irc.example.com");
    assert_eq!(parsed.port, 6697);
    assert_eq!(parsed.nickname, "zcbot");
    assert_eq!(parsed.username.as_deref(), Some("openhuman"));
    assert_eq!(parsed.channels, vec!["#test", "#dev"]);
    assert_eq!(parsed.allowed_users, vec!["alice"]);
    assert!(parsed.server_password.is_none());
    assert_eq!(parsed.nickserv_password.as_deref(), Some("secret"));
    assert!(parsed.sasl_password.is_none());
    assert_eq!(parsed.verify_tls, Some(true));
}

#[test]
fn irc_config_minimal_toml() {
    use crate::config::IrcConfig;

    let toml_str = r#"
server = "irc.example.com"
nickname = "bot"
"#;
    let parsed: IrcConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(parsed.server, "irc.example.com");
    assert_eq!(parsed.port, 6697); // default
    assert_eq!(parsed.nickname, "bot");
    assert!(parsed.username.is_none());
    assert!(parsed.channels.is_empty());
    assert!(parsed.allowed_users.is_empty());
    assert!(parsed.server_password.is_none());
    assert!(parsed.nickserv_password.is_none());
    assert!(parsed.sasl_password.is_none());
    assert!(parsed.verify_tls.is_none());
}

#[test]
fn irc_config_default_port() {
    use crate::config::IrcConfig;

    let json = r#"{"server":"irc.test","nickname":"bot"}"#;
    let parsed: IrcConfig = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.port, 6697);
}

// ── Helpers ─────────────────────────────────────────────

fn make_channel() -> IrcChannel {
    IrcChannel::new(make_channel_config())
}

fn make_channel_config() -> IrcChannelConfig {
    IrcChannelConfig {
        server: "irc.example.com".into(),
        port: 6697,
        nickname: "zcbot".into(),
        username: None,
        channels: vec!["#openhuman".into()],
        allowed_users: vec!["*".into()],
        server_password: None,
        nickserv_password: None,
        sasl_password: None,
        verify_tls: true,
    }
}

#[tokio::test]
async fn typed_send_without_connection_is_retryable_before_dispatch() {
    use tinychannels_bus::{ChannelOutboundIntent, OutboundPayload};

    let channel = make_channel();
    let intent = ChannelOutboundIntent {
        channel_id: "irc".into(),
        conversation_id: "#openhuman".into(),
        idempotency_key: "offline-send".into(),
        payload: OutboundPayload::Text {
            text: "hello".into(),
        },
        ..Default::default()
    };

    let error = crate::providers::long_tail::LongTail::send_typed_message(
        &channel,
        &tinychannels_bus::ChannelOutboundMessage::from_intent(&intent),
    )
    .await
    .unwrap_err();

    assert_eq!(
        error.kind,
        tinychannels_bus::channel::SendErrorKind::Transient
    );
    assert!(error.retryable);
    assert!(!error.sent_before_error);
    assert_eq!(error.message, "IRC is not connected");
}

#[tokio::test]
async fn typed_send_rejects_invalid_or_unimplemented_addresses_before_connecting() {
    use tinychannels_bus::channel::SendErrorKind;
    use tinychannels_bus::{ChannelOutboundIntent, OutboundPayload};

    let channel = make_channel();
    let empty_address = ChannelOutboundIntent {
        channel_id: "irc".into(),
        conversation_id: "  ".into(),
        payload: OutboundPayload::Text {
            text: "hello".into(),
        },
        ..Default::default()
    };
    let error = crate::providers::long_tail::LongTail::send_typed_message(
        &channel,
        &tinychannels_bus::ChannelOutboundMessage::from_intent(&empty_address),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(!error.unsupported);

    let reply = ChannelOutboundIntent {
        channel_id: "irc".into(),
        conversation_id: "#openhuman".into(),
        reply_to_id: Some("message-1".into()),
        payload: OutboundPayload::Text {
            text: "hello".into(),
        },
        ..Default::default()
    };
    let error = crate::providers::long_tail::LongTail::send_typed_message(
        &channel,
        &tinychannels_bus::ChannelOutboundMessage::from_intent(&reply),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.unsupported);
    assert!(error.message.contains("reply or thread addressing"));

    let media = ChannelOutboundIntent {
        channel_id: "irc".into(),
        conversation_id: "#openhuman".into(),
        payload: OutboundPayload::Media {
            text: None,
            media_urls: vec!["https://example.test/image.png".into()],
        },
        ..Default::default()
    };
    let error = crate::providers::long_tail::LongTail::send_typed_message(
        &channel,
        &tinychannels_bus::ChannelOutboundMessage::from_intent(&media),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.unsupported);
    assert!(error.message.contains("non-text content"));
}

#[test]
fn typed_write_failure_is_uncertain_after_dispatch_may_have_started() {
    let error = IrcChannel::typed_send_failure(anyhow::anyhow!("socket write failed"));

    assert_eq!(
        error.kind,
        tinychannels_bus::channel::SendErrorKind::Unknown
    );
    assert!(!error.retryable);
    assert!(error.sent_before_error);
    assert_eq!(error.message, "IRC send failed");
}

#[test]
fn parse_prefix_without_command_returns_none() {
    assert!(IrcMessage::parse(":server.example ").is_none());
    assert!(IrcMessage::parse(":server.example").is_none());
}

#[test]
fn sasl_plain_encode_pads_a_single_trailing_byte() {
    // \0a\0b is four bytes, so the last base64 group carries one byte.
    assert_eq!(encode_sasl_plain("a", "b"), "AGEAYg==");
}

#[test]
fn split_with_zero_budget_joins_lines_into_one_chunk() {
    assert_eq!(
        split_message("first\r\n\nsecond\nthird", 0),
        vec!["first second third"]
    );
    assert_eq!(split_message("\n\r\n", 0), vec![""]);
}

#[test]
fn split_budget_smaller_than_a_character_keeps_characters_whole() {
    // Each 'é' is two bytes; a one-byte budget cannot split it, so every
    // chunk advances forward to the next character boundary instead.
    assert_eq!(split_message("éé", 1), vec!["é", "é"]);
}

#[test]
fn split_treats_a_bare_carriage_return_as_a_line_break() {
    assert_eq!(
        split_message("hello\rQUIT :bye\r\nnext", 400),
        vec!["hello", "QUIT :bye", "next"]
    );
    assert_eq!(split_message("a\rb", 0), vec!["a b"]);
    assert!(
        split_message("one\r\rtwo\r", 400)
            .iter()
            .all(|chunk| !chunk.contains(['\r', '\n']))
    );
}

#[tokio::test]
async fn typed_send_refuses_targets_that_are_not_a_single_irc_word() {
    use tinychannels_bus::channel::SendErrorKind;
    use tinychannels_bus::{ChannelOutboundIntent, OutboundPayload};

    let channel = make_channel();
    for target in ["#ops\r\nQUIT", "#ops\rQUIT", "alice\nQUIT", "#ops extra"] {
        let intent = ChannelOutboundIntent {
            channel_id: "irc".into(),
            conversation_id: target.into(),
            payload: OutboundPayload::Text {
                text: "hello".into(),
            },
            ..Default::default()
        };
        let error = crate::providers::long_tail::LongTail::send_typed_message(
            &channel,
            &tinychannels_bus::ChannelOutboundMessage::from_intent(&intent),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, SendErrorKind::BadFormat, "{target:?}");
        assert!(!error.sent_before_error);
    }
}
