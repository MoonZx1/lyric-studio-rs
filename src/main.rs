mod artwork;
mod config;
mod discord;
mod lyrics;
mod media;
mod notify;
mod styling;
mod translator;
mod tui;
mod types;
mod web;

use crate::config::{AppConfig, SyncMode, WebSettings};
use crate::discord::DiscordController;
use crate::lyrics::LyricsFetcher;
use crate::lyrics::cache::LyricsCache;
use crate::lyrics::parser::is_instrumental_text;
use crate::media::MediaProvider;
use crate::styling::{EmojiEngine, apply_font, get_break_display, safe_slice_chars};
use crate::translator::TranslatorService;
use crate::tui::anims::ALL_ANIMS;
use crate::tui::{TuiAction, TuiRunner, TuiState};
use crate::types::{
    DEFAULT_ALBUM_ART, LogEntry, LogLevel, LyricLine, PlaybackBroadcast, ThemeColors, TrackInfo,
    format_time,
};
use crate::web::{WebCommand, WebHub};
use chrono::Local;
use rand::Rng;
use reqwest::Client;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

enum BgEvent {
    Log(String, LogLevel),
    LyricsReady {
        track_id: String,
        lines: Option<Vec<LyricLine>>,
    },
    ArtworkReady {
        track_id: String,
        url: String,
        colors: Option<ThemeColors>,
        external_asset: Option<String>,
    },
}

struct SyncState {
    started: bool,
    mode: SyncMode,
    current_track: Option<TrackInfo>,
    last_track_id: String,
    synced_lyrics: Vec<LyricLine>,
    active_index: usize,
    prev_line: String,
    current_line: String,
    next_line: String,
    next_next_line: String,
    album_art: String,
    external_asset: Option<String>,
    status_preview: String,
    sub_lyric: String,
    emoji_engine: EmojiEngine,
    logs: VecDeque<LogEntry>,
    anim_index: usize,
    anim_frame: usize,
    headless: bool,
}

impl SyncState {
    fn new(mode: SyncMode, started: bool, headless: bool) -> Self {
        Self {
            started,
            mode,
            current_track: None,
            last_track_id: String::new(),
            synced_lyrics: Vec::new(),
            active_index: 0,
            prev_line: String::new(),
            current_line: "---".to_string(),
            next_line: String::new(),
            next_next_line: String::new(),
            album_art: DEFAULT_ALBUM_ART.to_string(),
            external_asset: None,
            status_preview: String::new(),
            sub_lyric: String::new(),
            emoji_engine: EmojiEngine::new(),
            logs: VecDeque::new(),
            anim_index: 0,
            anim_frame: 0,
            headless,
        }
    }

    fn log(&mut self, msg: impl Into<String>, level: LogLevel) {
        let message = msg.into();
        let time = Local::now().format("%H:%M:%S").to_string();
        if self.headless {
            let tag = match level {
                LogLevel::Error => "ERR",
                LogLevel::Warn => "WRN",
                LogLevel::Success => "OK ",
                LogLevel::Info => "INF",
            };
            println!("[{time}] [{tag}] {message}");
        }
        self.logs.push_front(LogEntry {
            time,
            message,
            level,
        });
        while self.logs.len() > 8 {
            self.logs.pop_back();
        }
    }

    fn snapshot(
        &self,
        has_token: bool,
        gateway_ready: bool,
        web_port: u16,
        offset_ms: i64,
        discord: &DiscordController,
        media: &dyn MediaProvider,
    ) -> TuiState {
        TuiState {
            started: self.started,
            mode: self.mode,
            has_token,
            gateway_ready,
            web_port,
            offset_ms,
            track: self.current_track.clone(),
            lyric_line: self.current_line.clone(),
            sub_lyric: self.sub_lyric.clone(),
            has_synced_lyrics: !self.synced_lyrics.is_empty(),
            status_preview: self.status_preview.clone(),
            discord_status: discord.last_status.clone(),
            suspension_secs: discord.suspension_remaining_secs(),
            permission_hint: media.needs_permission_hint().map(str::to_string),
            mood_badge: self.emoji_engine.mood_info().badge.to_string(),
            logs: self.logs.iter().cloned().collect(),
            anim_index: self.anim_index,
            anim_frame: self.anim_frame,
        }
    }
}

fn spawn_enrichment(
    translator: TranslatorService,
    lyrics: Vec<LyricLine>,
    start_index: usize,
    settings: WebSettings,
    bg_tx: mpsc::UnboundedSender<BgEvent>,
) {
    if lyrics.is_empty() {
        return;
    }
    let all_lines: Vec<String> = lyrics.into_iter().map(|l| l.text).collect();

    if settings.auto_trans {
        let tr = translator.clone();
        let lines = all_lines.clone();
        let tx = bg_tx.clone();
        tokio::spawn(async move {
            let count = tr.translate_bulk(&lines, "th", start_index).await;
            if count > 0 {
                let _ = tx.send(BgEvent::Log(
                    "Translation Cached".to_string(),
                    LogLevel::Success,
                ));
            }
        });
    }

    if settings.romaji {
        let tr = translator;
        let lines = all_lines;
        let tx = bg_tx;
        tokio::spawn(async move {
            let count = tr.romaji_bulk(&lines, start_index).await;
            if count > 0 {
                let _ = tx.send(BgEvent::Log("Romaji Cached".to_string(), LogLevel::Success));
            }
        });
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = AppConfig::load();
    let http = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;

    let cache = LyricsCache::open("lyrics_cache.db").ok().map(Arc::new);
    let lyrics_fetcher = Arc::new(LyricsFetcher::new(
        http.clone(),
        cache,
        config.genius_access_token.clone(),
    ));
    let translator = TranslatorService::new(http.clone());
    let media_provider: Arc<dyn MediaProvider> = Arc::from(media::create_provider());

    let (web_cmd_tx, mut web_cmd_rx) = mpsc::unbounded_channel::<WebCommand>();
    let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<BgEvent>();

    let web_hub = WebHub::new(config.initial_offset, web_cmd_tx);
    let (web_port, web_bind_err) = match web_hub.clone().start_server(config.web_port).await {
        Ok(bound) => (bound, None),
        Err(e) => (config.web_port, Some(e.to_string())),
    };

    let mut discord = DiscordController::new(
        http.clone(),
        config.discord_app_id.clone(),
        config.discord_token.clone(),
    );

    // Initialize embedded Lindera IPADIC dictionary in background
    {
        let tr = translator.clone();
        let tx = bg_tx.clone();
        tokio::spawn(async move {
            match tr.init_romaji().await {
                Ok(()) => {
                    let _ = tx.send(BgEvent::Log(
                        "Romaji (IPADIC) Ready".to_string(),
                        LogLevel::Success,
                    ));
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::Log(
                        format!("Romaji init err: {e}"),
                        LogLevel::Error,
                    ));
                }
            }
        });
    }

    // Determine initial startup mode
    let (initial_mode, auto_start) = match config.initial_mode {
        Some(m) => {
            if m.requires_token() && !config.has_token() {
                (SyncMode::Rpc, true)
            } else {
                (m, true)
            }
        }
        None if config.headless => {
            let m = if config.has_token() {
                SyncMode::Stable
            } else {
                SyncMode::Rpc
            };
            (m, true)
        }
        None => {
            let default_m = if config.has_token() {
                SyncMode::Stable
            } else {
                SyncMode::Rpc
            };
            (default_m, false)
        }
    };

    let mut state = SyncState::new(initial_mode, auto_start, config.headless);
    if let Some(err) = web_bind_err {
        state.log(format!("Web bind failed: {err}"), LogLevel::Error);
    } else if web_port != config.web_port {
        state.log(
            format!("Port {} busy -> http://localhost:{web_port}", config.web_port),
            LogLevel::Warn,
        );
    } else {
        state.log(
            format!("Web Dashboard: http://localhost:{web_port}"),
            LogLevel::Success,
        );
    }
    if !config.has_token() {
        state.log(
            "No DISCORD_TOKEN: Local RPC mode ready".to_string(),
            LogLevel::Info,
        );
    }

    let mut tui_runner = if !config.headless {
        match TuiRunner::enter() {
            Ok(runner) => Some(runner),
            Err(_) => {
                state.headless = true;
                state.started = true;
                None
            }
        }
    } else {
        None
    };

    let mut sync_tick = tokio::time::interval(Duration::from_millis(200));
    let mut ui_tick = tokio::time::interval(Duration::from_millis(50));

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                break;
            }
            Some(bg) = bg_rx.recv() => {
                match bg {
                    BgEvent::Log(msg, level) => state.log(msg, level),
                    BgEvent::LyricsReady { track_id, lines } => {
                        if state.last_track_id == track_id {
                            match lines {
                                Some(valid) if !valid.is_empty() => {
                                    let (title, artist) = state
                                        .current_track
                                        .as_ref()
                                        .map(|t| (t.title.clone(), t.artist.clone()))
                                        .unwrap_or_default();
                                    let mood = state.emoji_engine.analyze_song_mood(&valid, &title, &artist);
                                    state.log(format!("Vibe: {}", mood.badge), LogLevel::Info);
                                    state.synced_lyrics = valid.clone();
                                    let settings = web_hub.get_settings().await;
                                    spawn_enrichment(
                                        translator.clone(),
                                        valid,
                                        state.active_index,
                                        settings,
                                        bg_tx.clone(),
                                    );
                                }
                                _ => {
                                    state.synced_lyrics.clear();
                                    state.current_line = "NO LYRICS".to_string();
                                }
                            }
                        }
                    }
                    BgEvent::ArtworkReady { track_id, url, colors, external_asset } => {
                        if state.last_track_id == track_id {
                            state.album_art = url;
                            if let Some(c) = colors {
                                web_hub.set_colors(c).await;
                            }
                            if external_asset.is_some() {
                                state.external_asset = external_asset;
                            }
                        }
                    }
                }
            }
            Some(cmd) = web_cmd_rx.recv() => {
                match cmd {
                    WebCommand::SetOffset(val) => {
                        state.log(format!("Web Offset: {val}ms"), LogLevel::Info);
                    }
                    WebCommand::SetSettings(settings) => {
                        state.log("Web Settings updated".to_string(), LogLevel::Info);
                        if !state.synced_lyrics.is_empty() {
                            spawn_enrichment(
                                translator.clone(),
                                state.synced_lyrics.clone(),
                                state.active_index,
                                settings,
                                bg_tx.clone(),
                            );
                        }
                    }
                    WebCommand::MediaControl(action) => {
                        state.log(format!("Media Control: {action:?}"), LogLevel::Info);
                        let mp = Arc::clone(&media_provider);
                        tokio::spawn(async move {
                            let _ = mp.control(action).await;
                        });
                    }
                }
            }
            _ = ui_tick.tick(), if tui_runner.is_some() => {
                let action = tui_runner
                    .as_ref()
                    .map(|r| r.poll_action(state.started, config.has_token()))
                    .unwrap_or(TuiAction::None);

                match action {
                    TuiAction::Quit => break,
                    TuiAction::SelectMode(m) => {
                        state.mode = m;
                        state.started = true;
                        state.anim_index = rand::thread_rng().gen_range(0..ALL_ANIMS.len());
                        state.log(format!("Started in {} mode", m.display_name()), LogLevel::Success);
                    }
                    TuiAction::CycleMode => {
                        let old = state.mode;
                        let next = old.next(config.has_token());
                        if next != old {
                            state.mode = next;
                            discord.on_mode_switch(old, next).await;
                            state.log(format!("Mode: {}", next.display_name()), LogLevel::Info);
                        }
                    }
                    TuiAction::OffsetDelta(delta) => {
                        let cur = web_hub.get_offset().await;
                        let updated = (cur + delta).clamp(-5000, 5000);
                        web_hub.set_offset(updated).await;
                        state.log(format!("Offset: {updated}ms"), LogLevel::Info);
                    }
                    TuiAction::None => {}
                }

                if let Some(runner) = tui_runner.as_mut() {
                    let offset = web_hub.get_offset().await;
                    let snap = state.snapshot(
                        config.has_token(),
                        discord.is_gateway_ready(),
                        web_port,
                        offset,
                        &discord,
                        media_provider.as_ref(),
                    );
                    let _ = runner.draw(&snap);
                }
            }
            _ = sync_tick.tick(), if state.started => {
                state.anim_frame = state.anim_frame.wrapping_add(1);

                if discord.clear_expired_suspension() {
                    state.log("Cooldown Ended".to_string(), LogLevel::Success);
                }
                if discord.suspension_remaining_secs().is_some() {
                    continue;
                }

                let track = media_provider.get_playback().await;
                let offset_ms = web_hub.get_offset().await;
                let web_settings = web_hub.get_settings().await;

                if let Some(track) = track {
                    let track_id = track.track_id();
                    if track_id != state.last_track_id {
                        if !state.last_track_id.is_empty() && config.notify_enabled {
                            notify::send_track_notification(&track.title, &track.artist);
                        }

                        state.last_track_id = track_id.clone();
                        state.synced_lyrics.clear();
                        state.prev_line.clear();
                        state.current_line = "LOADING...".to_string();
                        state.next_line.clear();
                        state.next_next_line.clear();
                        state.sub_lyric.clear();
                        state.active_index = 0;
                        state.external_asset = None;
                        state.anim_index = rand::thread_rng().gen_range(0..ALL_ANIMS.len());

                        translator.clear_song_cache(&track_id).await;
                        state.emoji_engine.analyze_song_mood(&[], &track.title, &track.artist);
                        state.log(
                            format!("Track: {}", safe_slice_chars(&track.title, 26)),
                            LogLevel::Warn,
                        );

                        // Spawn artwork + color extraction + Discord external asset lookup
                        {
                            let http_c = http.clone();
                            let tx = bg_tx.clone();
                            let tid = track_id.clone();
                            let title = track.title.clone();
                            let artist = track.artist.clone();
                            let vid = track.video_id.clone();
                            let native_art = track.art_url.clone();
                            let user_client = discord.user_client();

                            tokio::spawn(async move {
                                let url = if let Some(v) = vid {
                                    format!("https://img.youtube.com/vi/{v}/maxresdefault.jpg")
                                } else if let Some(art) = native_art {
                                    art
                                } else {
                                    artwork::fetch_album_art(&http_c, &title, &artist).await
                                };
                                let colors = artwork::extract_colors_from_url(&http_c, &url).await;

                                // Resolve Discord external asset path (with in-memory cache) if user token is configured
                                let external_asset = match user_client {
                                    Some(uc) => uc.resolve_external_asset(&url).await,
                                    None => None,
                                };

                                let _ = tx.send(BgEvent::ArtworkReady {
                                    track_id: tid,
                                    url,
                                    colors,
                                    external_asset,
                                });
                            });
                        }

                        // Spawn lyrics fetcher
                        {
                            let fetcher = Arc::clone(&lyrics_fetcher);
                            let tx = bg_tx.clone();
                            let tid = track_id.clone();
                            let title = track.title.clone();
                            let artist = track.artist.clone();
                            let dur = track.duration_ms;

                            tokio::spawn(async move {
                                let log_tx = tx.clone();
                                let lines = fetcher
                                    .fetch(&title, &artist, dur, move |msg, lvl| {
                                        let _ = log_tx.send(BgEvent::Log(msg, lvl));
                                    })
                                    .await;
                                let _ = tx.send(BgEvent::LyricsReady {
                                    track_id: tid,
                                    lines,
                                });
                            });
                        }
                    }

                    state.current_track = Some(track.clone());

                    let mut current_translated = String::new();
                    let mut current_romaji = String::new();
                    let mut is_non_singing_break = false;
                    let mut break_section = "vibing";

                    if !state.synced_lyrics.is_empty() {
                        let adjusted = track.position_ms + offset_ms as f64;
                        if adjusted < state.synced_lyrics[0].time {
                            is_non_singing_break = true;
                            break_section = "intro";
                            state.prev_line.clear();
                            state.current_line = "♪".to_string();
                            state.next_line = state.synced_lyrics[0].text.clone();
                            state.next_next_line = state
                                .synced_lyrics
                                .get(1)
                                .map(|l| l.text.clone())
                                .unwrap_or_default();
                        } else {
                            // O(1) amortized sliding window
                            if state.active_index >= state.synced_lyrics.len()
                                || (state.active_index > 0
                                    && adjusted < state.synced_lyrics[state.active_index].time)
                            {
                                state.active_index = 0;
                            }
                            while state.active_index + 1 < state.synced_lyrics.len()
                                && adjusted >= state.synced_lyrics[state.active_index + 1].time
                            {
                                state.active_index += 1;
                            }

                            let idx = state.active_index;
                            let prev_found = idx.checked_sub(1).and_then(|i| state.synced_lyrics.get(i));
                            let found = &state.synced_lyrics[idx];
                            let next_found = state.synced_lyrics.get(idx + 1);
                            let next_next_found = state.synced_lyrics.get(idx + 2);

                            let elapsed_in_line = adjusted - found.time;
                            let estimated_sing_ms =
                                ((found.text.chars().count() as f64) * 140.0).clamp(5500.0, 9000.0);
                            let is_mid_break = next_found.is_some_and(|n| {
                                (n.time - found.time) >= (estimated_sing_ms + 4500.0)
                                    && elapsed_in_line >= estimated_sing_ms
                                    && (n.time - adjusted) >= 1000.0
                            });
                            let is_outro_break = next_found.is_none()
                                && elapsed_in_line >= estimated_sing_ms.max(6000.0);

                            if is_instrumental_text(&found.text) {
                                is_non_singing_break = true;
                                break_section = if idx == 0 {
                                    "intro"
                                } else if next_found.is_none() {
                                    "outro"
                                } else {
                                    "solo"
                                };
                                state.prev_line = prev_found
                                    .filter(|l| !is_instrumental_text(&l.text))
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                                state.current_line = "♪".to_string();
                                state.next_line = next_found
                                    .filter(|l| !is_instrumental_text(&l.text))
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                                state.next_next_line = next_next_found
                                    .filter(|l| !is_instrumental_text(&l.text))
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                            } else if is_mid_break || is_outro_break {
                                is_non_singing_break = true;
                                break_section = if is_outro_break { "outro" } else { "solo" };
                                state.prev_line = found.text.clone();
                                state.current_line = "♪".to_string();
                                state.next_line = next_found
                                    .filter(|l| !is_instrumental_text(&l.text))
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                                state.next_next_line = next_next_found
                                    .filter(|l| !is_instrumental_text(&l.text))
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                            } else {
                                if state.current_line != found.text {
                                    state.prev_line = prev_found
                                        .filter(|l| !is_instrumental_text(&l.text))
                                        .map(|l| l.text.clone())
                                        .unwrap_or_default();
                                    state.current_line = found.text.clone();
                                    state.next_line = next_found
                                        .filter(|l| !is_instrumental_text(&l.text))
                                        .map(|l| l.text.clone())
                                        .unwrap_or_default();
                                    state.next_next_line = next_next_found
                                        .filter(|l| !is_instrumental_text(&l.text))
                                        .map(|l| l.text.clone())
                                        .unwrap_or_default();
                                }
                                current_translated =
                                    translator.get_cached_translation(&state.current_line).await;
                                current_romaji =
                                    translator.get_cached_romaji(&state.current_line).await;
                            }
                        }
                    }

                    state.sub_lyric = if web_settings.auto_trans {
                        current_translated.clone()
                    } else if web_settings.romaji {
                        current_romaji.clone()
                    } else {
                        String::new()
                    };

                    let now_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let is_instrumental =
                        is_non_singing_break || is_instrumental_text(&state.current_line);
                    let break_display = get_break_display(
                        &web_settings.break_style,
                        state.emoji_engine.mood_info().mood,
                        break_section,
                        &track.title,
                        &web_settings.font_style,
                        now_ms,
                    );

                    let status_text = if state.current_line == "LOADING..."
                        || state.current_line == "NO LYRICS"
                        || state.current_line.trim().is_empty()
                        || is_instrumental
                    {
                        let dur_sec = (track.duration_ms / 1000.0).floor().max(1.0);
                        let pos_sec = ((track.position_ms + offset_ms as f64) / 1000.0)
                            .floor()
                            .max(0.0);
                        let p = (pos_sec / dur_sec).clamp(0.0, 1.0);
                        let bar_len = 4usize;
                        let filled = ((p * bar_len as f64).round() as usize).min(bar_len);
                        let p_bar = format!(
                            "{}●{}",
                            "━".repeat(filled),
                            "─".repeat(bar_len - filled)
                        );
                        if track.duration_ms > 0.0 {
                            format!(
                                "▶\u{00A0}{}\u{00A0}{p_bar}\u{00A0}{}\n{}",
                                format_time(pos_sec * 1000.0),
                                format_time(dur_sec * 1000.0),
                                break_display.line
                            )
                        } else {
                            format!("▶\u{00A0}{p_bar}\n{}", break_display.line)
                        }
                    } else {
                        let raw_lyric = state.current_line.clone();
                        let font = &web_settings.font_style;
                        let text = apply_font(&raw_lyric, font);
                        let text_trans = if current_translated.is_empty() {
                            String::new()
                        } else {
                            apply_font(&current_translated, font)
                        };
                        let text_romaji = if current_romaji.is_empty() {
                            String::new()
                        } else {
                            apply_font(&current_romaji, font)
                        };
                        let text_next = if state.next_line.is_empty() || state.next_line == "..." {
                            String::new()
                        } else {
                            apply_font(&state.next_line, font)
                        };
                        let text_next_trans = if !state.next_line.is_empty() && web_settings.auto_trans {
                            let nt = translator.get_cached_translation(&state.next_line).await;
                            if nt.is_empty() {
                                String::new()
                            } else {
                                apply_font(&nt, font)
                            }
                        } else {
                            String::new()
                        };

                        let use_both = web_settings.discord_trans_mode == "both";
                        let extra = if !current_translated.is_empty() {
                            current_translated.as_str()
                        } else {
                            current_romaji.as_str()
                        };
                        let line_key = format!("{}:{}", state.active_index, raw_lyric);

                        let mut built = if web_settings.auto_trans && !text_trans.is_empty() {
                            if use_both {
                                format!(
                                    "{} · {text_trans}",
                                    state.emoji_engine.attach_emoji(&text, &raw_lyric, extra, Some(&line_key))
                                )
                            } else {
                                state.emoji_engine.attach_emoji(&text_trans, &raw_lyric, extra, Some(&line_key))
                            }
                        } else if web_settings.romaji && !text_romaji.is_empty() {
                            if use_both {
                                format!(
                                    "{} · {text_romaji}",
                                    state.emoji_engine.attach_emoji(&text, &raw_lyric, extra, Some(&line_key))
                                )
                            } else {
                                state.emoji_engine.attach_emoji(&text_romaji, &raw_lyric, extra, Some(&line_key))
                            }
                        } else {
                            state.emoji_engine.attach_emoji(&text, &raw_lyric, extra, Some(&line_key))
                        };

                        if web_settings.dual_line && !text_next.is_empty() {
                            let next_for_dc = if web_settings.auto_trans && !use_both && !text_next_trans.is_empty() {
                                &text_next_trans
                            } else {
                                &text_next
                            };
                            built.push_str(&format!(" · {next_for_dc}"));
                        }
                        built
                    };

                    state.status_preview = safe_slice_chars(&status_text, 128);

                    if state.mode == SyncMode::Hybrid {
                        discord
                            .sync_hybrid_card(&track, state.external_asset.as_deref(), offset_ms)
                            .await;
                    }

                    let mut deferred_logs: Vec<(String, LogLevel)> = Vec::new();
                    discord
                        .update_lyric(
                            state.mode,
                            &track,
                            &status_text,
                            &state.album_art,
                            state.external_asset.as_deref(),
                            offset_ms,
                            |m, l| deferred_logs.push((m, l)),
                        )
                        .await;
                    for (m, l) in deferred_logs {
                        state.log(m, l);
                    }

                    let colors = web_hub.get_colors().await;
                    web_hub
                        .broadcast_playback(Some(PlaybackBroadcast {
                            title: track.title.clone(),
                            artist: track.artist.clone(),
                            source: track.source.clone(),
                            position: track.position_ms + offset_ms as f64,
                            duration: track.duration_ms,
                            prev_lyric: state.prev_line.clone(),
                            current_lyric: if is_instrumental {
                                break_display.badge
                            } else {
                                state.current_line.clone()
                            },
                            next_lyric: state.next_line.clone(),
                            next_next_lyric: state.next_next_line.clone(),
                            translated_lyric: current_translated,
                            romaji_lyric: current_romaji,
                            status_preview: state.status_preview.clone(),
                            sync_mode: state.mode.as_str().to_string(),
                            album_art: state.album_art.clone(),
                            video_id: track.video_id.clone(),
                            colors,
                        }))
                        .await;
                } else {
                    state.current_track = None;
                    state.status_preview = "💤 Idle".to_string();
                    discord.clear_idle(state.mode).await;
                    web_hub.broadcast_playback(None).await;
                }
            }
        }
    }

    // Graceful cleanup on exit
    drop(tui_runner);
    discord.clear_idle(state.mode).await;
    Ok(())
}
