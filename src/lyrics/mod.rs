pub mod cache;
pub mod parser;

use crate::config::USER_AGENT;
use crate::lyrics::cache::LyricsCache;
use crate::lyrics::parser::{create_artificial_timestamps, parse_lrc};
use crate::types::{LogLevel, LyricLine};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

static BRACKET_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[.*?\]").unwrap());
static VIDEO_PAREN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\(.*?video.*?\)").unwrap());
static SPLIT_CLEAN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[-\[(]").unwrap());
static GENIUS_CONTAINER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<div data-lyrics-container="true"[^>]*>(.*?)</div>"#).unwrap()
});
static BR_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
static HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

#[derive(Debug, Deserialize)]
struct LrclibItem {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct GeniusSearchResponse {
    response: Option<GeniusResponseBody>,
}

#[derive(Debug, Deserialize)]
struct GeniusResponseBody {
    hits: Option<Vec<GeniusHit>>,
}

#[derive(Debug, Deserialize)]
struct GeniusHit {
    result: GeniusResult,
}

#[derive(Debug, Deserialize)]
struct GeniusResult {
    url: String,
}

fn basic_clean(s: &str) -> String {
    let no_brackets = BRACKET_RE.replace_all(s, "");
    let no_video = VIDEO_PAREN_RE.replace_all(&no_brackets, "");
    no_video.trim().to_string()
}

fn aggressive_clean(s: &str) -> String {
    SPLIT_CLEAN_RE
        .split(s)
        .next()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .unwrap_or(s)
        .to_string()
}

fn find_best_match(results: &[LrclibItem], target_duration_ms: f64) -> Option<&LrclibItem> {
    let synced: Vec<&LrclibItem> = results
        .iter()
        .filter(|t| t.synced_lyrics.as_ref().is_some_and(|s| !s.trim().is_empty()))
        .collect();
    if synced.is_empty() {
        return None;
    }

    if target_duration_ms > 0.0 {
        let target_sec = (target_duration_ms / 1000.0).round();
        let mut close: Vec<&LrclibItem> = synced
            .iter()
            .copied()
            .filter(|t| t.duration.is_some_and(|d| (d - target_sec).abs() <= 15.0))
            .collect();
        if !close.is_empty() {
            close.sort_by(|a, b| {
                let da = (a.duration.unwrap_or(0.0) - target_sec).abs();
                let db = (b.duration.unwrap_or(0.0) - target_sec).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });
            return close.into_iter().next();
        }
    }

    synced.into_iter().next()
}

pub struct LyricsFetcher {
    http: Client,
    cache: Option<Arc<LyricsCache>>,
    genius_token: Option<String>,
}

impl LyricsFetcher {
    pub fn new(http: Client, cache: Option<Arc<LyricsCache>>, genius_token: Option<String>) -> Self {
        Self {
            http,
            cache,
            genius_token,
        }
    }

    pub async fn fetch<F>(
        &self,
        raw_title: &str,
        raw_artist: &str,
        duration_ms: f64,
        mut log: F,
    ) -> Option<Vec<LyricLine>>
    where
        F: FnMut(String, LogLevel),
    {
        if raw_title.trim().is_empty() {
            return None;
        }

        let title = basic_clean(raw_title);
        let artist_raw = basic_clean(raw_artist);
        let artist = if artist_raw.is_empty() {
            "Unknown Artist".to_string()
        } else {
            artist_raw
        };

        let clean_title = aggressive_clean(&title);
        let clean_artist = aggressive_clean(&artist);
        let cache_key = format!("{title}|{artist}|{}", duration_ms.round() as i64);

        if let Some(cache) = &self.cache
            && let Some(cached) = cache.get(&cache_key)
        {
            log("Loaded from SQLite Cache".to_string(), LogLevel::Success);
            return Some(cached);
        }

        log(format!("Search: \"{clean_title}\"..."), LogLevel::Info);
        let duration_sec = (duration_ms / 1000.0).round() as i64;
        let mut lines: Option<Vec<LyricLine>> = None;

        // Strategy 1: Exact GET with raw title/artist
        if let Some(found) = self.lrclib_get(&artist, &title, duration_sec).await {
            lines = Some(found);
        }

        // Strategy 2: Exact GET with cleaned title/artist
        if lines.as_ref().is_none_or(|v| v.is_empty())
            && let Some(found) = self.lrclib_get(&clean_artist, &clean_title, duration_sec).await
        {
            lines = Some(found);
        }

        // Strategy 3: Search queries with duration matching
        if lines.as_ref().is_none_or(|v| v.is_empty()) {
            let no_space_artist = clean_artist.replace(' ', "");
            let queries = [
                format!("{title} {artist}"),
                format!("{clean_title} {clean_artist}"),
                format!("{clean_title} {no_space_artist}"),
                clean_title.clone(),
            ];

            for q in queries {
                if let Some(found) = self.lrclib_search(&q, duration_ms).await {
                    log("LRCLIB (Search) Success".to_string(), LogLevel::Success);
                    lines = Some(found);
                    break;
                }
            }
        }

        // Strategy 4: Genius API fallback
        if lines.as_ref().is_none_or(|v| v.is_empty())
            && let Some(token) = &self.genius_token
        {
            log("Trying Genius API...".to_string(), LogLevel::Warn);
            if let Some(found) = self
                .genius_fallback(&clean_title, &clean_artist, duration_ms, token)
                .await
            {
                log("Genius (Direct) Success".to_string(), LogLevel::Success);
                lines = Some(found);
            }
        }

        if let Some(valid) = lines.filter(|v| !v.is_empty()) {
            if let Some(cache) = &self.cache {
                let _ = cache.set(&cache_key, &valid);
            }
            return Some(valid);
        }

        log("No Lyrics Found".to_string(), LogLevel::Error);
        None
    }

    async fn lrclib_get(
        &self,
        artist: &str,
        title: &str,
        duration_sec: i64,
    ) -> Option<Vec<LyricLine>> {
        let mut req = self
            .http
            .get("https://lrclib.net/api/get")
            .header("User-Agent", USER_AGENT)
            .timeout(Duration::from_secs(5))
            .query(&[("artist_name", artist), ("track_name", title)]);

        if duration_sec > 0 {
            req = req.query(&[("duration", duration_sec.to_string())]);
        }

        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let item: LrclibItem = resp.json().await.ok()?;
        let synced = item.synced_lyrics?;
        let parsed = parse_lrc(&synced);
        if parsed.is_empty() { None } else { Some(parsed) }
    }

    async fn lrclib_search(&self, query: &str, duration_ms: f64) -> Option<Vec<LyricLine>> {
        let resp = self
            .http
            .get("https://lrclib.net/api/search")
            .header("User-Agent", USER_AGENT)
            .timeout(Duration::from_secs(5))
            .query(&[("q", query)])
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let items: Vec<LrclibItem> = resp.json().await.ok()?;
        let best = find_best_match(&items, duration_ms)?;
        let synced = best.synced_lyrics.as_deref()?;
        let parsed = parse_lrc(synced);
        if parsed.is_empty() { None } else { Some(parsed) }
    }

    async fn genius_fallback(
        &self,
        clean_title: &str,
        clean_artist: &str,
        duration_ms: f64,
        token: &str,
    ) -> Option<Vec<LyricLine>> {
        let q = format!("{clean_title} {clean_artist}");
        let resp = self
            .http
            .get("https://api.genius.com/search")
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", USER_AGENT)
            .timeout(Duration::from_secs(5))
            .query(&[("q", q)])
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let body: GeniusSearchResponse = resp.json().await.ok()?;
        let url = body.response?.hits?.into_iter().next()?.result.url;

        let html = self
            .http
            .get(url)
            .header("User-Agent", USER_AGENT)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;

        let mut raw_blocks = Vec::new();
        for caps in GENIUS_CONTAINER_RE.captures_iter(&html) {
            let block = BR_TAG_RE.replace_all(&caps[1], "\n");
            let stripped = HTML_TAG_RE.replace_all(&block, "");
            raw_blocks.push(stripped.into_owned());
        }

        if raw_blocks.is_empty() {
            return None;
        }

        let raw_lyrics = raw_blocks
            .join("\n")
            .replace("&#x27;", "'")
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">");

        create_artificial_timestamps(&raw_lyrics, duration_ms)
    }
}
