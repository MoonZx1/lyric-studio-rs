use crate::types::{MediaAction, TrackInfo};
use async_trait::async_trait;
use url::Url;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[async_trait]
pub trait MediaProvider: Send + Sync {
    async fn get_playback(&self) -> Option<TrackInfo>;
    async fn control(&self, action: MediaAction) -> anyhow::Result<()>;
    fn needs_permission_hint(&self) -> Option<&'static str> {
        None
    }
}

pub fn create_provider() -> Box<dyn MediaProvider> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsMediaProvider::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsMediaProvider::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxMediaProvider::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Box::new(FallbackMediaProvider)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
struct FallbackMediaProvider;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[async_trait]
impl MediaProvider for FallbackMediaProvider {
    async fn get_playback(&self) -> Option<TrackInfo> {
        None
    }
    async fn control(&self, _action: MediaAction) -> anyhow::Result<()> {
        Ok(())
    }
}

#[allow(dead_code)]
pub fn extract_youtube_video_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if host.contains("youtube.com") {
        for (k, v) in parsed.query_pairs() {
            if k == "v" && !v.is_empty() {
                return Some(v.into_owned());
            }
        }
    } else if host == "youtu.be" {
        let seg = parsed.path().trim_matches('/');
        if !seg.is_empty() {
            return Some(seg.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_youtube_video_id() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://music.youtube.com/watch?v=abc123XYZ"),
            Some("abc123XYZ".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/xyz987"),
            Some("xyz987".to_string())
        );
        assert_eq!(extract_youtube_video_id("https://open.spotify.com/track/123"), None);
    }
}
