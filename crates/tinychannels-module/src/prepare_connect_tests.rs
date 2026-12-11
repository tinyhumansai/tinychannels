use super::*;
use serde_json::json;

fn error_of(result: anyhow::Result<Option<ChannelConfigUpdate>>) -> String {
    result
        .err()
        .expect("config update should be refused")
        .to_string()
}

#[test]
fn credentials_that_are_not_an_object_are_refused() {
    let error = error_of(config_update(
        &ChannelsConfig::default(),
        "telegram",
        ChannelAuthMode::BotToken,
        &json!("bot-token"),
    ));
    assert_eq!(error, "credentials must be a JSON object");
}

#[test]
fn bot_token_channels_require_a_non_blank_token() {
    for channel in ["telegram", "discord"] {
        let error = error_of(config_update(
            &ChannelsConfig::default(),
            channel,
            ChannelAuthMode::BotToken,
            &json!({ "bot_token": "   ", "chat_id": "42" }),
        ));
        assert_eq!(error, "missing required bot_token", "{channel}");
    }
}

#[test]
fn imessage_managed_dm_normalizes_allowed_contacts() {
    let update = config_update(
        &ChannelsConfig::default(),
        "imessage",
        ChannelAuthMode::ManagedDm,
        &json!({ "allowed_contacts": "+15550001111, @Alice ,+15550001111" }),
    )
    .unwrap();
    let Some(ChannelConfigUpdate::IMessage(config)) = update else {
        panic!("imessage credentials should produce an iMessage update");
    };
    assert_eq!(config.allowed_contacts, ["+15550001111", "alice"]);
}

#[test]
fn unsupported_channel_and_auth_mode_pairs_produce_no_update() {
    for (channel, mode) in [
        ("telegram", ChannelAuthMode::ApiKey),
        ("imessage", ChannelAuthMode::BotToken),
        ("slack", ChannelAuthMode::BotToken),
    ] {
        let update = config_update(
            &ChannelsConfig::default(),
            channel,
            mode,
            &json!({ "bot_token": "token" }),
        )
        .unwrap();
        assert!(update.is_none(), "{channel}");
    }
}
