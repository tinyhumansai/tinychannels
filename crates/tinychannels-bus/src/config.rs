//! Channel provider configuration for portable OpenHuman channel surfaces.

use crate::relay::{DEFAULT_UPGRADE_TTL_SECONDS, RelayReconnectPolicy, RelayTransportTimeouts};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ChannelsConfig {
    pub cli: bool,
    pub telegram: Option<TelegramConfig>,
    pub discord: Option<DiscordConfig>,
    pub slack: Option<SlackConfig>,
    pub mattermost: Option<MattermostConfig>,
    pub imessage: Option<IMessageConfig>,
    pub signal: Option<SignalConfig>,
    pub whatsapp: Option<WhatsAppConfig>,
    pub linq: Option<LinqConfig>,
    pub email: Option<EmailConfig>,
    pub irc: Option<IrcConfig>,
    pub lark: Option<LarkConfig>,
    pub dingtalk: Option<DingTalkConfig>,
    pub qq: Option<QQConfig>,
    pub yuanbao: Option<YuanbaoConfig>,
    #[serde(default)]
    pub relay: Option<RelayRuntimeConfig>,
    #[serde(default = "default_channel_message_timeout_secs")]
    pub message_timeout_secs: u64,
    /// The user's preferred *external* channel for proactive messages
    /// (morning briefings, welcome messages, cron output, etc.).
    ///
    /// Delivery is **web-first, then mirror**: the proactive message
    /// handler should deliver to the in-app web channel first, then send a
    /// copy to this external channel if it is set and connected. When `None`
    /// or `"web"`, only the web channel receives the message.
    ///
    /// Valid values: any channel name (`"telegram"`, `"discord"`,
    /// `"slack"`, etc.) or `None` for web-only delivery.
    #[serde(default)]
    pub active_channel: Option<String>,
}

fn default_channel_message_timeout_secs() -> u64 {
    300
}

impl Default for ChannelsConfig {
    fn default() -> Self {
        Self {
            cli: true,
            telegram: None,
            discord: None,
            slack: None,
            mattermost: None,
            imessage: None,
            signal: None,
            whatsapp: None,
            linq: None,
            email: None,
            irc: None,
            lark: None,
            dingtalk: None,
            qq: None,
            yuanbao: None,
            relay: None,
            message_timeout_secs: default_channel_message_timeout_secs(),
            active_channel: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct RelayRuntimeConfig {
    pub url: String,
    pub gateway_id: Option<String>,
    pub upgrade_secret: Option<String>,
    #[serde(default = "default_relay_upgrade_ttl_seconds")]
    pub upgrade_ttl_seconds: i64,
    pub identities: Vec<RelayRuntimeIdentityConfig>,
    pub timeouts: RelayTransportTimeouts,
    pub reconnect: RelayReconnectPolicy,
}

impl Default for RelayRuntimeConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            gateway_id: None,
            upgrade_secret: None,
            upgrade_ttl_seconds: default_relay_upgrade_ttl_seconds(),
            identities: Vec::new(),
            timeouts: RelayTransportTimeouts::default(),
            reconnect: RelayReconnectPolicy::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RelayRuntimeIdentityConfig {
    pub platform: String,
    pub bot_id: String,
}

fn default_relay_upgrade_ttl_seconds() -> i64 {
    DEFAULT_UPGRADE_TTL_SECONDS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StreamMode {
    #[default]
    Off,
    Partial,
}

pub(crate) fn default_draft_update_interval_ms() -> u64 {
    1000
}

fn default_silent_streaming() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TelegramConfig {
    pub bot_token: String,
    /// Default chat for recipient-less *proactive* sends (morning briefings,
    /// cron output, etc.). Mirrors `DiscordConfig::channel_id`: `None` ⇒ proactive
    /// routing skips Telegram rather than POSTing to an empty `chat_id`.
    #[serde(default)]
    pub chat_id: Option<String>,
    pub allowed_users: Vec<String>,
    #[serde(default)]
    pub stream_mode: StreamMode,
    #[serde(default = "default_draft_update_interval_ms")]
    pub draft_update_interval_ms: u64,
    #[serde(default = "default_silent_streaming")]
    pub silent_streaming: bool,
    #[serde(default)]
    pub mention_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DiscordConfig {
    pub bot_token: String,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    #[serde(default)]
    pub listen_to_bots: bool,
    #[serde(default)]
    pub mention_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SlackConfig {
    pub bot_token: String,
    pub app_token: Option<String>,
    pub channel_id: Option<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MattermostConfig {
    pub url: String,
    pub bot_token: String,
    pub channel_id: Option<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    #[serde(default)]
    pub thread_replies: Option<bool>,
    #[serde(default)]
    pub mention_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IMessageConfig {
    pub allowed_contacts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SignalConfig {
    pub http_url: String,
    pub account: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub allowed_from: Vec<String>,
    #[serde(default)]
    pub ignore_attachments: bool,
    #[serde(default)]
    pub ignore_stories: bool,
}

/// Email channel configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ImapSecurity {
    #[default]
    Tls,
    StartTls,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EmailConfig {
    /// IMAP server hostname.
    pub imap_host: String,
    /// IMAP server port (default: 993 for TLS).
    #[serde(default = "default_imap_port")]
    pub imap_port: u16,
    /// IMAP transport security (default: implicit TLS).
    #[serde(default)]
    pub imap_security: ImapSecurity,
    /// Optional additional CA certificate bundle for IMAP.
    #[serde(default)]
    pub imap_ca_file: Option<PathBuf>,
    /// Optional pinned IMAP leaf certificate.
    #[serde(default)]
    pub imap_pinned_cert_file: Option<PathBuf>,
    /// Explicitly disable IMAP certificate validation (default: false).
    #[serde(default)]
    pub imap_accept_invalid_certs: bool,
    /// IMAP folder to poll (default: INBOX).
    #[serde(default = "default_imap_folder")]
    pub imap_folder: String,
    /// SMTP server hostname.
    pub smtp_host: String,
    /// SMTP server port (default: 465 for TLS).
    #[serde(default = "default_smtp_port")]
    pub smtp_port: u16,
    /// Use TLS for SMTP (default: true).
    #[serde(default = "default_true")]
    pub smtp_tls: bool,
    /// Email username for authentication.
    pub username: String,
    /// Email password for authentication.
    pub password: String,
    /// From address for outgoing emails.
    pub from_address: String,
    /// IDLE timeout in seconds before re-establishing connection.
    #[serde(default = "default_idle_timeout", alias = "poll_interval_secs")]
    pub idle_timeout_secs: u64,
    /// Allowed sender addresses/domains (empty = deny all, ["*"] = allow all).
    #[serde(default)]
    pub allowed_senders: Vec<String>,
    /// The authserv-id the receiving mail server stamps on its
    /// `Authentication-Results` header. A sender only matches a non-wildcard
    /// `allowed_senders` entry when that server reports DMARC, or aligned DKIM
    /// or SPF, as passing for the From domain; unset, such senders are refused.
    #[serde(default)]
    pub trusted_authserv_id: Option<String>,
}

fn default_imap_port() -> u16 {
    993
}

fn default_smtp_port() -> u16 {
    465
}

fn default_imap_folder() -> String {
    "INBOX".into()
}

fn default_idle_timeout() -> u64 {
    1740
}

fn default_true() -> bool {
    true
}

impl Default for EmailConfig {
    fn default() -> Self {
        Self {
            imap_host: String::new(),
            imap_port: default_imap_port(),
            imap_security: ImapSecurity::default(),
            imap_ca_file: None,
            imap_pinned_cert_file: None,
            imap_accept_invalid_certs: false,
            imap_folder: default_imap_folder(),
            smtp_host: String::new(),
            smtp_port: default_smtp_port(),
            smtp_tls: true,
            username: String::new(),
            password: String::new(),
            from_address: String::new(),
            idle_timeout_secs: default_idle_timeout(),
            allowed_senders: Vec::new(),
            trusted_authserv_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WhatsAppConfig {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub phone_number_id: Option<String>,
    #[serde(default)]
    pub verify_token: Option<String>,
    #[serde(default)]
    pub app_secret: Option<String>,
    #[serde(default)]
    pub session_path: Option<String>,
    #[serde(default)]
    pub pair_phone: Option<String>,
    #[serde(default)]
    pub pair_code: Option<String>,
    #[serde(default)]
    pub allowed_numbers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LinqConfig {
    pub api_token: String,
    pub from_phone: String,
    #[serde(default)]
    pub allowed_senders: Vec<String>,
    /// The secret Linq signs webhook deliveries with. Deliveries are refused
    /// until it is set.
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IrcConfig {
    pub server: String,
    #[serde(default = "default_irc_port")]
    pub port: u16,
    pub nickname: String,
    pub username: Option<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    pub server_password: Option<String>,
    pub nickserv_password: Option<String>,
    pub sasl_password: Option<String>,
    pub verify_tls: Option<bool>,
}

fn default_irc_port() -> u16 {
    6697
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LarkReceiveMode {
    #[default]
    Websocket,
    Webhook,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LarkConfig {
    pub app_id: String,
    pub app_secret: String,
    #[serde(default)]
    pub encrypt_key: Option<String>,
    #[serde(default)]
    pub verification_token: Option<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    #[serde(default)]
    pub use_feishu: bool,
    #[serde(default)]
    pub receive_mode: LarkReceiveMode,
    #[serde(default)]
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DingTalkConfig {
    pub client_id: String,
    pub client_secret: String,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QQConfig {
    pub app_id: String,
    pub app_secret: String,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

/// Yuanbao channel configuration.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct YuanbaoConfig {
    pub app_key: String,
    pub app_secret: String,
    #[serde(default)]
    pub bot_id: String,
    #[serde(default = "default_yuanbao_env")]
    pub env: String,
    #[serde(default)]
    pub api_domain: String,
    #[serde(default)]
    pub ws_domain: String,
    #[serde(default)]
    pub route_env: String,
    #[serde(default)]
    pub token: String,
    #[serde(default = "default_yuanbao_bot_version", alias = "plugin_version")]
    pub bot_version: String,
    #[serde(default)]
    pub bot_name: String,
    #[serde(default = "default_yuanbao_dm_policy")]
    pub dm_access: String,
    #[serde(default = "default_yuanbao_group_policy")]
    pub group_access: String,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    #[serde(default)]
    pub allowed_groups: Vec<String>,
    #[serde(default)]
    pub owner_id: String,
    #[serde(default = "default_true")]
    pub group_at_required: bool,
    #[serde(default)]
    pub heartbeat_interval_secs: u64,
    #[serde(default)]
    pub max_reconnect_attempts: u32,
    #[serde(default = "default_yuanbao_max_msg_len")]
    pub max_message_length: usize,
    #[serde(default = "default_yuanbao_max_media_mb")]
    pub max_media_mb: u32,
}

impl Default for YuanbaoConfig {
    fn default() -> Self {
        Self {
            app_key: String::new(),
            app_secret: String::new(),
            bot_id: String::new(),
            env: default_yuanbao_env(),
            api_domain: String::new(),
            ws_domain: String::new(),
            route_env: String::new(),
            token: String::new(),
            bot_version: default_yuanbao_bot_version(),
            bot_name: String::new(),
            dm_access: default_yuanbao_dm_policy(),
            group_access: default_yuanbao_group_policy(),
            allowed_users: Vec::new(),
            allowed_groups: Vec::new(),
            owner_id: String::new(),
            group_at_required: true,
            heartbeat_interval_secs: 0,
            max_reconnect_attempts: 0,
            max_message_length: default_yuanbao_max_msg_len(),
            max_media_mb: default_yuanbao_max_media_mb(),
        }
    }
}

fn default_yuanbao_env() -> String {
    "prod".into()
}

fn default_yuanbao_bot_version() -> String {
    "0.1.0".into()
}

fn default_yuanbao_dm_policy() -> String {
    "pairing".into()
}

fn default_yuanbao_group_policy() -> String {
    "allowlist".into()
}

fn default_yuanbao_max_msg_len() -> usize {
    4500
}

fn default_yuanbao_max_media_mb() -> u32 {
    50
}
