pub mod ipc;
pub mod user_client;

use crate::config::SyncMode;
use crate::discord::ipc::{DiscordIpcClient, RpcActivityPayload};
use crate::discord::user_client::{DiscordUserClient, GatewayActivity, UserDiscordError};
use crate::styling::safe_slice_chars;
use crate::types::{LogLevel, TrackInfo};
use reqwest::Client;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

pub struct DiscordController {
    app_id: String,
    ipc: Arc<Mutex<DiscordIpcClient>>,
    user: Option<DiscordUserClient>,
    last_status_text: String,
    last_update_time: Option<Instant>,
    last_presence_track: String,
    last_presence_asset: Option<String>,
    suspended_until: Option<Instant>,
    pub last_status: String,
}

impl DiscordController {
    pub fn new(http: Client, app_id: String, discord_token: Option<String>) -> Self {
        let user = discord_token.map(|tok| DiscordUserClient::start(http, tok, app_id.clone()));
        let ipc = Arc::new(Mutex::new(DiscordIpcClient::new(app_id.clone())));
        Self {
            app_id,
            ipc,
            user,
            last_status_text: String::new(),
            last_update_time: None,
            last_presence_track: String::new(),
            last_presence_asset: None,
            suspended_until: None,
            last_status: "READY".to_string(),
        }
    }

    pub fn user_client(&self) -> Option<DiscordUserClient> {
        self.user.clone()
    }

    pub fn is_gateway_ready(&self) -> bool {
        self.user.as_ref().is_some_and(|u| u.is_gateway_ready())
    }

    pub fn suspension_remaining_secs(&self) -> Option<u64> {
        let until = self.suspended_until?;
        let now = Instant::now();
        if now < until {
            Some((until - now).as_secs().max(1))
        } else {
            None
        }
    }

    pub fn clear_expired_suspension(&mut self) -> bool {
        if let Some(until) = self.suspended_until
            && Instant::now() >= until
        {
            self.suspended_until = None;
            return true;
        }
        false
    }

    pub async fn on_mode_switch(&mut self, old_mode: SyncMode, new_mode: SyncMode) {
        self.last_update_time = None;
        self.last_status_text.clear();
        self.last_presence_track.clear();
        self.last_presence_asset = None;

        if old_mode == SyncMode::Rpc && new_mode != SyncMode::Rpc {
            let ipc = Arc::clone(&self.ipc);
            let _ = tokio::task::spawn_blocking(move || {
                let mut guard = ipc.blocking_lock();
                let _ = guard.clear_activity();
                guard.disconnect();
            })
            .await;
        }

        if let Some(user) = &self.user {
            if new_mode == SyncMode::Stable || new_mode == SyncMode::Rpc {
                user.set_presence(None);
            }
            if new_mode == SyncMode::Direct || new_mode == SyncMode::Rpc {
                let _ = user.set_custom_status(None).await;
            }
        }
    }

    pub async fn sync_hybrid_card(
        &mut self,
        track: &TrackInfo,
        external_asset: Option<&str>,
        offset_ms: i64,
    ) {
        let Some(user) = &self.user else {
            return;
        };
        let track_id = track.track_id();
        let asset_owned = external_asset.map(str::to_string);
        if self.last_presence_track == track_id
            && (asset_owned.is_none() || self.last_presence_asset == asset_owned)
        {
            return;
        }
        self.last_presence_track = track_id;
        self.last_presence_asset = asset_owned.clone();

        let (start_ms, end_ms) = compute_timestamps_ms(track, offset_ms);
        let state = if track.artist.is_empty() {
            String::new()
        } else {
            safe_slice_chars(&format!("by {}", track.artist), 128)
        };
        let large_text = track
            .album
            .as_deref()
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| track.client_app_name());

        user.set_presence(Some(GatewayActivity {
            application_id: self.app_id.clone(),
            name: track.client_app_name().to_string(),
            details: safe_slice_chars(&track.title, 128),
            state,
            large_image: asset_owned,
            large_text: Some(safe_slice_chars(large_text, 128)),
            start_ms,
            end_ms,
        }));
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_lyric<F>(
        &mut self,
        mode: SyncMode,
        track: &TrackInfo,
        status_text: &str,
        album_art_url: &str,
        external_asset: Option<&str>,
        offset_ms: i64,
        mut log: F,
    ) where
        F: FnMut(String, LogLevel),
    {
        if status_text == self.last_status_text {
            return;
        }

        let min_interval = match mode {
            SyncMode::Direct | SyncMode::Rpc => Duration::from_millis(1000),
            SyncMode::Stable | SyncMode::Hybrid => Duration::from_millis(3000),
        };

        if let Some(last) = self.last_update_time
            && last.elapsed() < min_interval
        {
            return;
        }

        self.last_status_text = status_text.to_string();
        self.last_update_time = Some(Instant::now());

        let sliced_status = safe_slice_chars(status_text, 128);

        match mode {
            SyncMode::Stable | SyncMode::Hybrid => {
                let Some(user) = &self.user else {
                    self.last_status = "NO TOKEN".to_string();
                    return;
                };
                match user.set_custom_status(Some(&sliced_status)).await {
                    Ok(()) => self.last_status = "OK".to_string(),
                    Err(UserDiscordError::RateLimited(secs)) => {
                        self.last_status = "ERR".to_string();
                        self.suspended_until = Some(Instant::now() + Duration::from_secs(secs.max(60)));
                        log("429: Blocked! Auto-cooldown".to_string(), LogLevel::Error);
                    }
                    Err(UserDiscordError::Other(msg)) => {
                        self.last_status = "ERR".to_string();
                        log(
                            format!("Err: {}", safe_slice_chars(&msg, 22)),
                            LogLevel::Error,
                        );
                    }
                }
            }
            SyncMode::Direct => {
                let Some(user) = &self.user else {
                    self.last_status = "NO TOKEN".to_string();
                    return;
                };
                let (start_ms, end_ms) = compute_timestamps_ms(track, offset_ms);
                user.set_presence(Some(GatewayActivity {
                    application_id: self.app_id.clone(),
                    name: track.client_app_name().to_string(),
                    details: safe_slice_chars(&track.title, 128),
                    state: sliced_status,
                    large_image: external_asset.map(str::to_string),
                    large_text: if track.artist.is_empty() {
                        None
                    } else {
                        Some(safe_slice_chars(&track.artist, 128))
                    },
                    start_ms,
                    end_ms,
                }));
                self.last_status = if user.is_gateway_ready() {
                    "OK".to_string()
                } else {
                    "CONN...".to_string()
                };
            }
            SyncMode::Rpc => {
                let (start_ms, end_ms) = compute_timestamps_ms(track, offset_ms);
                let payload = RpcActivityPayload {
                    details: safe_slice_chars(&track.title, 128),
                    state: sliced_status,
                    large_image: if album_art_url.is_empty() {
                        None
                    } else {
                        Some(album_art_url.to_string())
                    },
                    large_text: if track.artist.is_empty() {
                        Some(track.client_app_name().to_string())
                    } else {
                        Some(safe_slice_chars(&track.artist, 128))
                    },
                    start_timestamp: start_ms.map(|m| m / 1000),
                    end_timestamp: end_ms.map(|m| m / 1000),
                };

                let ipc = Arc::clone(&self.ipc);
                let res = tokio::task::spawn_blocking(move || {
                    let mut guard = ipc.blocking_lock();
                    guard.set_activity(&payload)
                })
                .await;

                match res {
                    Ok(Ok(())) => self.last_status = "OK".to_string(),
                    Ok(Err(e)) => {
                        self.last_status = "NO RPC".to_string();
                        log(
                            format!("RPC: {}", safe_slice_chars(&e.to_string(), 22)),
                            LogLevel::Warn,
                        );
                    }
                    Err(_) => self.last_status = "ERR".to_string(),
                }
            }
        }
    }

    pub async fn clear_idle(&mut self, mode: SyncMode) {
        if self.last_status_text == "💤 Idle" {
            return;
        }
        self.last_status_text = "💤 Idle".to_string();
        self.last_presence_track.clear();
        self.last_presence_asset = None;

        match mode {
            SyncMode::Stable => {
                if let Some(user) = &self.user {
                    let _ = user.set_custom_status(None).await;
                }
            }
            SyncMode::Direct => {
                if let Some(user) = &self.user {
                    user.set_presence(None);
                }
            }
            SyncMode::Hybrid => {
                if let Some(user) = &self.user {
                    let _ = user.set_custom_status(None).await;
                    user.set_presence(None);
                }
            }
            SyncMode::Rpc => {
                let ipc = Arc::clone(&self.ipc);
                let _ = tokio::task::spawn_blocking(move || {
                    let mut guard = ipc.blocking_lock();
                    let _ = guard.clear_activity();
                })
                .await;
            }
        }
    }
}

fn compute_timestamps_ms(track: &TrackInfo, offset_ms: i64) -> (Option<i64>, Option<i64>) {
    if track.duration_ms <= 0.0 {
        return (None, None);
    }
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let pos = (track.position_ms + offset_ms as f64).max(0.0) as i64;
    let dur = track.duration_ms.max(0.0) as i64;
    let start = now_ms - pos;
    let end = now_ms + (dur - pos).max(0);
    (Some(start), Some(end))
}
