use crate::media::MediaProvider;
use crate::types::{MediaAction, TrackInfo};
use async_trait::async_trait;
use std::ffi::c_void;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Mutex;

const BROWSER_JS: &str = r#"(function() {
    var v = document.querySelector('video');
    if (!v || v.paused || isNaN(v.duration)) return 'IDLE';
    var title = document.title
        .replace(' - YouTube Music', '')
        .replace(' - YouTube', '')
        .replace(/^\(\d+\)\s*/, '');
    var artist = 'YouTube';
    var channel = document.querySelector('ytmusic-player-bar .byline a')
        || document.querySelector('ytmusic-player-bar .byline')
        || document.querySelector('.ytp-title-expanded-title .ytp-title-channel-name')
        || document.querySelector('#upload-info #text a')
        || document.querySelector('ytd-channel-name a');
    if (channel && channel.innerText && channel.innerText.trim()) {
        artist = channel.innerText.trim().split('\n')[0];
    }
    var vid = '';
    try {
        var u = new URL(window.location.href);
        if (u.searchParams.has('v')) vid = u.searchParams.get('v');
    } catch (e) {}
    return title + '|||' + artist + '|||' + v.currentTime + '|||' + v.duration + '|||' + vid;
})();"#;

fn browser_control_js(action: MediaAction) -> &'static str {
    match action {
        MediaAction::PlayPause => {
            "(function(){var v=document.querySelector('video');if(!v)return;if(v.paused)v.play();else v.pause();})();"
        }
        MediaAction::Next => {
            "(function(){var b=document.querySelector('.ytp-next-button')||document.querySelector('.next-button')||document.querySelector('ytmusic-player-bar .next-button');if(b)b.click();})();"
        }
        MediaAction::Prev => {
            "(function(){var v=document.querySelector('video');var b=document.querySelector('.ytp-prev-button')||document.querySelector('.previous-button')||document.querySelector('ytmusic-player-bar .previous-button');if(b)b.click();else if(v)v.currentTime=0;})();"
        }
    }
}

/// Escape a JS snippet so it can be safely embedded inside an AppleScript `"..."` string literal.
fn escape_applescript_string(js: &str) -> String {
    let single_line = js
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    single_line.replace('\\', "\\\\").replace('"', "\\\"")
}

struct ProcessCache {
    apps_ps: String,
    apps_osa: String,
    checked_at: Option<Instant>,
}

impl ProcessCache {
    fn is_running(&self, app_name: &str) -> bool {
        let bundle_marker = format!("/{app_name}.app/");
        if !self.apps_ps.is_empty() {
            return self.apps_ps.contains(&bundle_marker);
        }
        if !self.apps_osa.is_empty() {
            return self.apps_osa.contains(app_name);
        }
        // If process listing failed completely, don't block detection
        true
    }
}

pub struct MacOsMediaProvider {
    cache: Mutex<ProcessCache>,
    needs_safari_permission: AtomicBool,
}

impl MacOsMediaProvider {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(ProcessCache {
                apps_ps: String::new(),
                apps_osa: String::new(),
                checked_at: None,
            }),
            needs_safari_permission: AtomicBool::new(false),
        }
    }

    async fn run_osa(script: &str) -> Option<String> {
        let mut child = Command::new("osascript")
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(script.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }

        let output = tokio::time::timeout(Duration::from_secs(3), child.wait_with_output())
            .await
            .ok()?
            .ok()?;

        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            None
        }
    }

    async fn run_ps() -> Option<String> {
        let output = tokio::time::timeout(
            Duration::from_secs(2),
            Command::new("ps").args(["-axo", "comm"]).output(),
        )
        .await
        .ok()?
        .ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            None
        }
    }

    async fn refresh_running_apps(&self) -> (String, String) {
        let mut guard = self.cache.lock().await;
        let should_refresh = guard
            .checked_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(4));
        if should_refresh {
            if let Some(ps_out) = Self::run_ps().await {
                guard.apps_ps = ps_out;
                guard.checked_at = Some(Instant::now());
            } else if let Some(osa_out) =
                Self::run_osa(r#"tell application "System Events" to return name of processes"#)
                    .await
            {
                guard.apps_osa = osa_out;
                guard.checked_at = Some(Instant::now());
            }
        }
        (guard.apps_ps.clone(), guard.apps_osa.clone())
    }

    async fn get_browser_playback(&self, cache_snap: &ProcessCache) -> Option<TrackInfo> {
        let escaped_js = escape_applescript_string(BROWSER_JS);
        let chromium_browsers = [
            "Google Chrome",
            "Brave Browser",
            "Microsoft Edge",
            "Arc",
        ];

        for browser in chromium_browsers {
            if !cache_snap.is_running(browser) {
                continue;
            }
            let script = format!(
                r#"tell application "{browser}"
    repeat with w in windows
        repeat with t in tabs of w
            if URL of t contains "youtube.com" then
                try
                    set tabRes to execute t javascript "{escaped_js}"
                    if tabRes is not "IDLE" then return tabRes
                end try
            end if
        end repeat
    end repeat
end tell
return "IDLE""#
            );
            if let Some(res) = Self::run_osa(&script).await
                && let Some(track) = parse_browser_result(&res)
            {
                self.needs_safari_permission.store(false, Ordering::Relaxed);
                return Some(track);
            }
        }

        if cache_snap.is_running("Safari") {
            let script = format!(
                r#"tell application "Safari"
    repeat with w in windows
        repeat with t in tabs of w
            if URL of t contains "youtube.com" then
                try
                    set tabRes to do JavaScript "{escaped_js}" in t
                    if tabRes is not "IDLE" then return tabRes
                on error e
                    return "ERR_PERMISSION"
                end try
            end if
        end repeat
    end repeat
end tell
return "IDLE""#
            );
            if let Some(res) = Self::run_osa(&script).await {
                if res == "ERR_PERMISSION" {
                    self.needs_safari_permission.store(true, Ordering::Relaxed);
                    return None;
                }
                self.needs_safari_permission.store(false, Ordering::Relaxed);
                if let Some(track) = parse_browser_result(&res) {
                    return Some(track);
                }
            }
        }

        None
    }

    fn send_mediaremote_command(action: MediaAction) -> bool {
        let cmd: u32 = match action {
            MediaAction::PlayPause => 2,
            MediaAction::Next => 4,
            MediaAction::Prev => 5,
        };
        unsafe {
            let Ok(lib) = libloading::Library::new(
                "/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote",
            ) else {
                return false;
            };
            let Ok(func) = lib.get::<unsafe extern "C" fn(u32, *const c_void) -> bool>(
                b"MRMediaRemoteSendCommand\0",
            ) else {
                return false;
            };
            func(cmd, std::ptr::null())
        }
    }
}

fn parse_browser_result(res: &str) -> Option<TrackInfo> {
    if res == "IDLE" || res.is_empty() || !res.contains("|||") {
        return None;
    }
    let parts: Vec<&str> = res.split("|||").collect();
    if parts.len() < 4 {
        return None;
    }
    let title = parts[0].trim().to_string();
    let artist = parts[1].trim().to_string();
    let pos_sec: f64 = parts[2].trim().parse().unwrap_or(0.0);
    let dur_sec: f64 = parts[3].trim().parse().unwrap_or(0.0);
    let vid = parts
        .get(4)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if title.is_empty() {
        return None;
    }

    Some(TrackInfo {
        title,
        artist,
        album: None,
        position_ms: pos_sec * 1000.0,
        duration_ms: dur_sec * 1000.0,
        source: "WEB-YT".to_string(),
        video_id: vid,
        art_url: None,
    })
}

#[async_trait]
impl MediaProvider for MacOsMediaProvider {
    async fn get_playback(&self) -> Option<TrackInfo> {
        let (apps_ps, apps_osa) = self.refresh_running_apps().await;
        let cache_snap = ProcessCache {
            apps_ps,
            apps_osa,
            checked_at: None,
        };

        // 1. Apple Music (Music.app)
        if cache_snap.is_running("Music") {
            let script = r#"if application "Music" is running then
    tell application "Music"
        if player state is playing then
            return name of current track & "|||" & artist of current track & "|||" & player position & "|||" & duration of current track & "|||" & album of current track
        end if
    end tell
end if
return "IDLE""#;
            if let Some(res) = Self::run_osa(script).await
                && res != "IDLE"
                && res.contains("|||")
            {
                let parts: Vec<&str> = res.split("|||").collect();
                if parts.len() >= 4 {
                    self.needs_safari_permission.store(false, Ordering::Relaxed);
                    return Some(TrackInfo {
                        title: parts[0].trim().to_string(),
                        artist: parts[1].trim().to_string(),
                        album: parts
                            .get(4)
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty()),
                        position_ms: parts[2].trim().parse::<f64>().unwrap_or(0.0) * 1000.0,
                        duration_ms: parts[3].trim().parse::<f64>().unwrap_or(0.0) * 1000.0,
                        source: "APPLE_MUSIC".to_string(),
                        video_id: None,
                        art_url: None,
                    });
                }
            }
        }

        // 2. Spotify
        if cache_snap.is_running("Spotify") {
            let script = r#"if application "Spotify" is running then
    tell application "Spotify"
        if player state is playing then
            return name of current track & "|||" & artist of current track & "|||" & player position & "|||" & duration of current track & "|||" & album of current track
        end if
    end tell
end if
return "IDLE""#;
            if let Some(res) = Self::run_osa(script).await
                && res != "IDLE"
                && res.contains("|||")
            {
                let parts: Vec<&str> = res.split("|||").collect();
                if parts.len() >= 4 {
                    self.needs_safari_permission.store(false, Ordering::Relaxed);
                    return Some(TrackInfo {
                        title: parts[0].trim().to_string(),
                        artist: parts[1].trim().to_string(),
                        album: parts
                            .get(4)
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty()),
                        position_ms: parts[2].trim().parse::<f64>().unwrap_or(0.0) * 1000.0,
                        // Spotify AppleScript returns duration already in ms
                        duration_ms: parts[3].trim().parse::<f64>().unwrap_or(0.0),
                        source: "SPOTIFY".to_string(),
                        video_id: None,
                        art_url: None,
                    });
                }
            }
        }

        // 3. YouTube Music App
        if cache_snap.is_running("YouTube Music") {
            let script = r#"if application "YouTube Music" is running then
    try
        tell application "YouTube Music"
            if player state is playing or player state is "playing" then
                return name of current track & "|||" & artist of current track & "|||" & player position & "|||" & duration of current track
            end if
        end tell
    on error
        return "IDLE"
    end try
end if
return "IDLE""#;
            if let Some(res) = Self::run_osa(script).await
                && res != "IDLE"
                && res.contains("|||")
            {
                let parts: Vec<&str> = res.split("|||").collect();
                if parts.len() >= 4 {
                    self.needs_safari_permission.store(false, Ordering::Relaxed);
                    return Some(TrackInfo {
                        title: parts[0].trim().to_string(),
                        artist: parts[1].trim().to_string(),
                        album: None,
                        position_ms: parts[2].trim().parse::<f64>().unwrap_or(0.0) * 1000.0,
                        duration_ms: parts[3].trim().parse::<f64>().unwrap_or(0.0) * 1000.0,
                        source: "YT MUSIC APP".to_string(),
                        video_id: None,
                        art_url: None,
                    });
                }
            }
        }

        // 4. Browsers (Chrome / Brave / Edge / Arc / Safari — YouTube / YouTube Music tabs)
        if let Some(browser_track) = self.get_browser_playback(&cache_snap).await {
            return Some(browser_track);
        }

        None
    }

    async fn control(&self, action: MediaAction) -> anyhow::Result<()> {
        let (apps_ps, apps_osa) = self.refresh_running_apps().await;
        let cache_snap = ProcessCache {
            apps_ps,
            apps_osa,
            checked_at: None,
        };
        let osa_cmd = match action {
            MediaAction::PlayPause => "playpause",
            MediaAction::Next => "next track",
            MediaAction::Prev => "previous track",
        };

        if cache_snap.is_running("Music") {
            let script = format!(
                r#"if application "Music" is running then tell application "Music" to {osa_cmd}"#
            );
            if Self::run_osa(&script).await.is_some() {
                return Ok(());
            }
        }

        if cache_snap.is_running("Spotify") {
            let script = format!(
                r#"if application "Spotify" is running then tell application "Spotify" to {osa_cmd}"#
            );
            if Self::run_osa(&script).await.is_some() {
                return Ok(());
            }
        }

        // Control active YouTube tab in browsers (Chromium + Safari)
        let escaped_js = escape_applescript_string(browser_control_js(action));
        for browser in ["Google Chrome", "Brave Browser", "Microsoft Edge", "Arc"] {
            if cache_snap.is_running(browser) {
                let script = format!(
                    r#"tell application "{browser}"
    repeat with w in windows
        repeat with t in tabs of w
            if URL of t contains "youtube.com" then
                try
                    execute t javascript "{escaped_js}"
                    return "OK"
                end try
            end if
        end repeat
    end repeat
end tell"#
                );
                if Self::run_osa(&script).await.as_deref() == Some("OK") {
                    return Ok(());
                }
            }
        }

        if cache_snap.is_running("Safari") {
            let script = format!(
                r#"tell application "Safari"
    repeat with w in windows
        repeat with t in tabs of w
            if URL of t contains "youtube.com" then
                try
                    do JavaScript "{escaped_js}" in t
                    return "OK"
                end try
            end if
        end repeat
    end repeat
end tell"#
            );
            if Self::run_osa(&script).await.as_deref() == Some("OK") {
                return Ok(());
            }
        }

        // Fallback: native macOS MediaRemote system-wide command
        let _ = Self::send_mediaremote_command(action);
        Ok(())
    }

    fn needs_permission_hint(&self) -> Option<&'static str> {
        if self.needs_safari_permission.load(Ordering::Relaxed) {
            Some("Safari > Develop > Allow JavaScript from Apple Events")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_applescript_string_escapes_backslashes_and_quotes() {
        let escaped = escape_applescript_string(BROWSER_JS);
        assert!(!escaped.contains('\n'));
        assert!(escaped.contains(r"\\(\\d+\\)\\s*"));
        assert!(escaped.contains(r"\\n"));
    }

    #[test]
    fn test_process_cache_exact_bundle_match() {
        let cache = ProcessCache {
            apps_ps: "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app/Contents/MacOS/Safari\n/Applications/Visual Studio Code.app/Contents/Frameworks/Electron Framework.framework/Helpers/chrome_crashpad_handler\n".to_string(),
            apps_osa: String::new(),
            checked_at: None,
        };
        assert!(cache.is_running("Safari"));
        assert!(!cache.is_running("Google Chrome"));
        assert!(!cache.is_running("Music"));
    }
}
