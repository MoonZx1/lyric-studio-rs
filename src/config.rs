use clap::{Parser, ValueEnum};
use serde::{Deserialize, Serialize};
use std::env;

pub const DEFAULT_DISCORD_APP_ID: &str = "1584533572256268310";
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SyncMode {
    /// Custom Status via Discord User Token
    #[value(alias = "status")]
    Stable,
    /// Rich Presence via Discord Gateway (User Token)
    #[value(alias = "extreme")]
    Direct,
    /// Rich Presence Card + Custom Status Lyrics (User Token)
    Hybrid,
    /// Official Local Discord IPC Rich Presence (No Token Required)
    Rpc,
}

impl SyncMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            SyncMode::Stable => "STATUS",
            SyncMode::Direct => "DIRECT",
            SyncMode::Hybrid => "HYBRID",
            SyncMode::Rpc => "RPC",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            SyncMode::Stable => "STABLE",
            SyncMode::Direct => "EXTREME",
            SyncMode::Hybrid => "HYBRID",
            SyncMode::Rpc => "LOCAL RPC",
        }
    }

    pub fn requires_token(&self) -> bool {
        matches!(self, SyncMode::Stable | SyncMode::Direct | SyncMode::Hybrid)
    }

    pub fn next(&self, has_token: bool) -> Self {
        if !has_token {
            return SyncMode::Rpc;
        }
        match self {
            SyncMode::Stable => SyncMode::Direct,
            SyncMode::Direct => SyncMode::Hybrid,
            SyncMode::Hybrid => SyncMode::Rpc,
            SyncMode::Rpc => SyncMode::Stable,
        }
    }
}

#[derive(Parser, Debug, Clone)]
#[command(name = "lyric-studio-rs", version, about = "Cross-platform real-time lyric sync for Discord & Web Dashboard")]
pub struct CliArgs {
    /// Sync mode to start directly without interactive picker
    #[arg(short, long, value_enum)]
    pub mode: Option<SyncMode>,

    /// Web Dashboard HTTP/WebSocket port
    #[arg(short, long)]
    pub port: Option<u16>,

    /// Initial lyric timing offset in milliseconds
    #[arg(short, long, allow_hyphen_values = true)]
    pub offset: Option<i64>,

    /// Run without Ratatui TUI (plain console logs only)
    #[arg(long, default_value_t = false)]
    pub headless: bool,

    /// Disable desktop track-change notifications
    #[arg(long, default_value_t = false)]
    pub no_notify: bool,
}

#[derive(Clone)]
pub struct AppConfig {
    pub discord_token: Option<String>,
    pub discord_app_id: String,
    pub genius_access_token: Option<String>,
    pub initial_offset: i64,
    pub web_port: u16,
    pub initial_mode: Option<SyncMode>,
    pub headless: bool,
    pub notify_enabled: bool,
}

impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field(
                "discord_token",
                &self.discord_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("discord_app_id", &self.discord_app_id)
            .field(
                "genius_access_token",
                &self.genius_access_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("initial_offset", &self.initial_offset)
            .field("web_port", &self.web_port)
            .field("initial_mode", &self.initial_mode)
            .field("headless", &self.headless)
            .field("notify_enabled", &self.notify_enabled)
            .finish()
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let _ = dotenvy::dotenv();
        let args = CliArgs::parse();

        let non_empty_env = |key: &str| -> Option<String> {
            env::var(key).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        };

        let discord_token = non_empty_env("DISCORD_TOKEN");
        let discord_app_id = non_empty_env("DISCORD_APP_ID")
            .unwrap_or_else(|| DEFAULT_DISCORD_APP_ID.to_string());
        let genius_access_token = non_empty_env("GENIUS_ACCESS_TOKEN");

        let env_offset = env::var("LYRIC_OFFSET")
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let initial_offset = args.offset.unwrap_or(env_offset);

        let env_port = env::var("WEB_PORT")
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(3000);
        let web_port = args.port.unwrap_or(env_port);

        Self {
            discord_token,
            discord_app_id,
            genius_access_token,
            initial_offset,
            web_port,
            initial_mode: args.mode,
            headless: args.headless,
            notify_enabled: !args.no_notify,
        }
    }

    pub fn has_token(&self) -> bool {
        self.discord_token.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebSettings {
    #[serde(default)]
    pub auto_trans: bool,
    #[serde(default)]
    pub romaji: bool,
    #[serde(default)]
    pub dual_line: bool,
    #[serde(default = "default_font_style")]
    pub font_style: String,
    #[serde(default = "default_break_style")]
    pub break_style: String,
    #[serde(default = "default_discord_trans_mode")]
    pub discord_trans_mode: String,
}

fn default_font_style() -> String {
    "soft_italic".to_string()
}

fn default_break_style() -> String {
    "auto".to_string()
}

fn default_discord_trans_mode() -> String {
    "trans".to_string()
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            auto_trans: false,
            romaji: false,
            dual_line: false,
            font_style: default_font_style(),
            break_style: default_break_style(),
            discord_trans_mode: default_discord_trans_mode(),
        }
    }
}

impl WebSettings {
    pub fn sanitize(&mut self) {
        const VALID_BREAKS: &[&str] = &["auto", "cat", "wave", "dark", "vinyl"];
        if !VALID_BREAKS.contains(&self.break_style.as_str()) {
            self.break_style = "auto".to_string();
        }
        if self.discord_trans_mode != "both" {
            self.discord_trans_mode = "trans".to_string();
        }
        if self.font_style.is_empty() {
            self.font_style = "normal".to_string();
        }
    }
}
