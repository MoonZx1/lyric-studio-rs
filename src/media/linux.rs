use crate::media::{MediaProvider, extract_youtube_video_id};
use crate::types::{MediaAction, TrackInfo};
use async_trait::async_trait;
use std::collections::HashMap;
use tokio::sync::OnceCell;
use zbus::Connection;
use zbus::zvariant::{OwnedValue, Value};

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";

pub struct LinuxMediaProvider {
    conn: OnceCell<Connection>,
}

impl LinuxMediaProvider {
    pub fn new() -> Self {
        Self {
            conn: OnceCell::new(),
        }
    }

    async fn connection(&self) -> Option<&Connection> {
        self.conn
            .get_or_try_init(|| async { Connection::session().await })
            .await
            .ok()
    }

    async fn list_mpris_players(conn: &Connection) -> Vec<String> {
        let Ok(msg) = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "ListNames",
                &(),
            )
            .await
        else {
            return Vec::new();
        };

        let Ok(names) = msg.body().deserialize::<Vec<String>>() else {
            return Vec::new();
        };

        let mut players: Vec<String> = names
            .into_iter()
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .collect();

        // Sort preferred music players first
        players.sort_by_key(|name| {
            let lower = name.to_lowercase();
            if lower.contains("spotify") {
                0
            } else if lower.contains("cider") || lower.contains("apple") {
                1
            } else if lower.contains("youtube") {
                2
            } else if lower.contains("chromium") || lower.contains("chrome") || lower.contains("brave") || lower.contains("firefox") {
                3
            } else {
                4
            }
        });

        players
    }

    async fn get_property(
        conn: &Connection,
        bus_name: &str,
        prop: &str,
    ) -> Option<OwnedValue> {
        let msg = conn
            .call_method(
                Some(bus_name),
                MPRIS_PATH,
                Some(PROPS_IFACE),
                "Get",
                &(PLAYER_IFACE, prop),
            )
            .await
            .ok()?;
        msg.body().deserialize::<OwnedValue>().ok()
    }

    fn map_source(bus_name: &str, url: Option<&str>) -> String {
        let lower = bus_name.to_lowercase();
        if lower.contains("spotify") {
            "SPOTIFY".to_string()
        } else if lower.contains("cider") || lower.contains("apple") {
            "APPLE_MUSIC".to_string()
        } else if lower.contains("youtube") || url.is_some_and(|u| u.contains("youtube.com")) {
            "WEB-YT".to_string()
        } else {
            "LINUX-MPRIS".to_string()
        }
    }

    async fn read_player(conn: &Connection, bus_name: &str) -> Option<TrackInfo> {
        let status_val = Self::get_property(conn, bus_name, "PlaybackStatus").await?;
        let status: String = status_val.try_into().ok()?;
        if status != "Playing" {
            return None;
        }

        let meta_val = Self::get_property(conn, bus_name, "Metadata").await?;
        let meta: HashMap<String, OwnedValue> = meta_val.try_into().ok()?;

        let title = meta
            .get("xesam:title")
            .and_then(|v| match &**v {
                Value::Str(s) => Some(s.as_str().trim().to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty())?;

        let artist = meta
            .get("xesam:artist")
            .and_then(|v| match &**v {
                Value::Array(arr) => {
                    let names: Vec<String> = arr
                        .iter()
                        .filter_map(|item| match item {
                            Value::Str(s) => Some(s.as_str().trim().to_string()),
                            _ => None,
                        })
                        .filter(|s| !s.is_empty())
                        .collect();
                    Some(names.join(", "))
                }
                Value::Str(s) => Some(s.as_str().trim().to_string()),
                _ => None,
            })
            .unwrap_or_default();

        let album = meta
            .get("xesam:album")
            .and_then(|v| match &**v {
                Value::Str(s) => Some(s.as_str().trim().to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty());

        let duration_ms = meta
            .get("mpris:length")
            .and_then(|v| match &**v {
                Value::I64(n) => Some((*n as f64) / 1000.0),
                Value::U64(n) => Some((*n as f64) / 1000.0),
                Value::I32(n) => Some((*n as f64) / 1000.0),
                _ => None,
            })
            .unwrap_or(0.0)
            .max(0.0);

        let art_url = meta
            .get("mpris:artUrl")
            .and_then(|v| match &**v {
                Value::Str(s) => {
                    let s = s.as_str().trim();
                    if s.starts_with("http://") || s.starts_with("https://") {
                        Some(s.to_string())
                    } else {
                        None
                    }
                }
                _ => None,
            });

        let track_url = meta.get("xesam:url").and_then(|v| match &**v {
            Value::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        });
        let video_id = track_url.as_deref().and_then(extract_youtube_video_id);

        let position_ms = Self::get_property(conn, bus_name, "Position")
            .await
            .and_then(|v| match &*v {
                Value::I64(n) => Some((*n as f64) / 1000.0),
                Value::U64(n) => Some((*n as f64) / 1000.0),
                _ => None,
            })
            .unwrap_or(0.0)
            .max(0.0);

        let source = Self::map_source(bus_name, track_url.as_deref());

        Some(TrackInfo {
            title,
            artist,
            album,
            position_ms,
            duration_ms,
            source,
            video_id,
            art_url,
        })
    }
}

#[async_trait]
impl MediaProvider for LinuxMediaProvider {
    async fn get_playback(&self) -> Option<TrackInfo> {
        let conn = self.connection().await?;
        let players = Self::list_mpris_players(conn).await;
        for bus in players {
            if let Some(track) = Self::read_player(conn, &bus).await {
                return Some(track);
            }
        }
        None
    }

    async fn control(&self, action: MediaAction) -> anyhow::Result<()> {
        let conn = self
            .connection()
            .await
            .ok_or_else(|| anyhow::anyhow!("Cannot connect to Linux D-Bus session"))?;
        let players = Self::list_mpris_players(conn).await;
        let method = match action {
            MediaAction::PlayPause => "PlayPause",
            MediaAction::Next => "Next",
            MediaAction::Prev => "Previous",
        };

        // Prefer a currently playing player, otherwise fallback to the first available player
        let mut target = players.first().cloned();
        for bus in &players {
            if let Some(val) = Self::get_property(conn, bus, "PlaybackStatus").await {
                if let Ok(status) = TryInto::<String>::try_into(val) {
                    if status == "Playing" {
                        target = Some(bus.clone());
                        break;
                    }
                }
            }
        }

        if let Some(bus) = target {
            conn.call_method(Some(bus.as_str()), MPRIS_PATH, Some(PLAYER_IFACE), method, &())
                .await?;
        }
        Ok(())
    }
}
