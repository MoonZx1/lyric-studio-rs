use crate::media::MediaProvider;
use crate::types::{MediaAction, TrackInfo};
use async_trait::async_trait;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

pub struct WindowsMediaProvider;

impl WindowsMediaProvider {
    pub fn new() -> Self {
        Self
    }

    fn map_source(app_id: &str) -> String {
        let lower = app_id.to_lowercase();
        if lower.contains("spotify") {
            "SPOTIFY".to_string()
        } else if lower.contains("applemusic") || lower.contains("apple.music") || lower.contains("itunes") {
            "APPLE_MUSIC".to_string()
        } else if lower.contains("youtubemusic") || lower.contains("ytmusic") {
            "YT MUSIC APP".to_string()
        } else if lower.contains("chrome")
            || lower.contains("msedge")
            || lower.contains("brave")
            || lower.contains("firefox")
            || lower.contains("opera")
            || lower.contains("vivaldi")
        {
            "WEB-YT".to_string()
        } else {
            "WIN-MEDIA".to_string()
        }
    }

    fn now_windows_filetime_ticks() -> i64 {
        const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let secs = dur.as_secs().saturating_add(EPOCH_DIFF_SECS);
        (secs as i64)
            .saturating_mul(10_000_000)
            .saturating_add((dur.subsec_nanos() / 100) as i64)
    }

    fn pick_playing_session(
        manager: &GlobalSystemMediaTransportControlsSessionManager,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        if let Ok(current) = manager.GetCurrentSession() {
            if let Ok(info) = current.GetPlaybackInfo() {
                if info.PlaybackStatus().ok()
                    == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                {
                    return Some(current);
                }
            }
        }

        if let Ok(sessions) = manager.GetSessions() {
            for i in 0..sessions.Size().unwrap_or(0) {
                if let Ok(s) = sessions.GetAt(i) {
                    if let Ok(info) = s.GetPlaybackInfo() {
                        if info.PlaybackStatus().ok()
                            == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                        {
                            return Some(s);
                        }
                    }
                }
            }
        }

        None
    }

    fn query_sync() -> Option<TrackInfo> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()?
            .get()
            .ok()?;

        let session = Self::pick_playing_session(&manager)?;
        let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;

        let raw_title = props.Title().ok()?.to_string_lossy();
        let title = raw_title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        let artist = props
            .Artist()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let album = props
            .AlbumTitle()
            .ok()
            .map(|s| s.to_string_lossy().trim().to_string())
            .filter(|s| !s.is_empty());

        let app_id = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let source = Self::map_source(&app_id);

        let (mut position_ms, duration_ms) = if let Ok(timeline) = session.GetTimelineProperties() {
            let pos_ticks = timeline.Position().map(|d| d.Duration).unwrap_or(0);
            let end_ticks = timeline.EndTime().map(|d| d.Duration).unwrap_or(0);
            let updated_ticks = timeline
                .LastUpdatedTime()
                .map(|t| t.UniversalTime)
                .unwrap_or(0);

            let mut pos = (pos_ticks as f64) / 10_000.0;
            let dur = (end_ticks as f64) / 10_000.0;

            // Smooth interpolation since SMTC only updates LastUpdatedTime periodically
            if updated_ticks > 0 {
                let now_ticks = Self::now_windows_filetime_ticks();
                let delta_ms = ((now_ticks - updated_ticks) as f64) / 10_000.0;
                if (0.0..=300_000.0).contains(&delta_ms) {
                    pos += delta_ms;
                }
            }
            if dur > 0.0 {
                pos = pos.clamp(0.0, dur);
            }
            (pos.max(0.0), dur.max(0.0))
        } else {
            (0.0, 0.0)
        };

        if !position_ms.is_finite() {
            position_ms = 0.0;
        }

        Some(TrackInfo {
            title,
            artist,
            album,
            position_ms,
            duration_ms,
            source,
            video_id: None,
            art_url: None,
        })
    }

    fn control_sync(action: MediaAction) -> anyhow::Result<()> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
        let session = Self::pick_playing_session(&manager)
            .or_else(|| manager.GetCurrentSession().ok())
            .ok_or_else(|| anyhow::anyhow!("No active Windows media session"))?;

        match action {
            MediaAction::PlayPause => {
                let _ = session.TryTogglePlayPauseAsync()?.get()?;
            }
            MediaAction::Next => {
                let _ = session.TrySkipNextAsync()?.get()?;
            }
            MediaAction::Prev => {
                let _ = session.TrySkipPreviousAsync()?.get()?;
            }
        }
        Ok(())
    }
}

#[async_trait]
impl MediaProvider for WindowsMediaProvider {
    async fn get_playback(&self) -> Option<TrackInfo> {
        tokio::task::spawn_blocking(Self::query_sync)
            .await
            .ok()
            .flatten()
    }

    async fn control(&self, action: MediaAction) -> anyhow::Result<()> {
        tokio::task::spawn_blocking(move || Self::control_sync(action)).await?
    }
}
