use serde::{Deserialize, Serialize};

pub const DEFAULT_ALBUM_ART: &str =
    "https://images.unsplash.com/photo-1614613535308-eb5fbd3d2c17?auto=format&fit=crop&q=80&w=500";

#[derive(Debug, Clone, PartialEq)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Current playback position in milliseconds
    pub position_ms: f64,
    /// Track duration in milliseconds
    pub duration_ms: f64,
    /// Display source label (e.g. SPOTIFY, APPLE_MUSIC, YT MUSIC APP, WEB-YT, WIN-MEDIA, LINUX-MPRIS, MAC-NATIVE)
    pub source: String,
    /// Optional YouTube Video ID for dashboard background embed
    pub video_id: Option<String>,
    /// Optional native album art URL (e.g. from Linux MPRIS mpris:artUrl)
    pub art_url: Option<String>,
}

impl TrackInfo {
    pub fn track_id(&self) -> String {
        format!("{}|||{}", self.title, self.artist)
    }

    pub fn client_app_name(&self) -> &'static str {
        match self.source.as_str() {
            "APPLE_MUSIC" => "Apple Music",
            "YT MUSIC APP" | "WEB-YT" => "YouTube Music",
            _ => "Spotify",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThemeColors {
    pub primary: String,
    pub secondary: String,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            primary: "#f472b6".to_string(),
            secondary: "#38bdf8".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackBroadcast {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub position: f64,
    pub duration: f64,
    pub prev_lyric: String,
    pub current_lyric: String,
    pub next_lyric: String,
    pub next_next_lyric: String,
    pub translated_lyric: String,
    pub romaji_lyric: String,
    pub status_preview: String,
    pub sync_mode: String,
    pub album_art: String,
    pub video_id: Option<String>,
    pub colors: ThemeColors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub time: String,
    pub message: String,
    pub level: LogLevel,
}

pub fn format_time(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0).floor() as u64;
    let m = s / 60;
    format!("{m}:{:02}", s % 60)
}
