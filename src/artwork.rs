use crate::config::USER_AGENT;
use crate::types::{DEFAULT_ALBUM_ART, ThemeColors};
use image::GenericImageView;
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

static FEAT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*[\(\[](?:feat|ft|with).*?[\)\]]").unwrap());

#[derive(Debug, Deserialize)]
struct ItunesResp {
    results: Option<Vec<ItunesTrack>>,
}

#[derive(Debug, Deserialize)]
struct ItunesTrack {
    #[serde(rename = "artworkUrl100")]
    artwork_url_100: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeezerResp {
    data: Option<Vec<DeezerTrack>>,
}

#[derive(Debug, Deserialize)]
struct DeezerTrack {
    album: Option<DeezerAlbum>,
}

#[derive(Debug, Deserialize)]
struct DeezerAlbum {
    cover_xl: Option<String>,
    cover_big: Option<String>,
    cover_medium: Option<String>,
}

pub async fn fetch_album_art(http: &Client, title: &str, artist: &str) -> String {
    if title.trim().is_empty() {
        return DEFAULT_ALBUM_ART.to_string();
    }

    let clean_title = FEAT_RE.replace_all(title, "").trim().to_string();
    let clean_title = if clean_title.is_empty() {
        title.to_string()
    } else {
        clean_title
    };
    let clean_artist = FEAT_RE.replace_all(artist, "").trim().to_string();
    let clean_artist = if clean_artist.is_empty() {
        artist.to_string()
    } else {
        clean_artist
    };

    // 1. iTunes Search
    let term = format!("{clean_title} {clean_artist}");
    if let Ok(resp) = http
        .get("https://itunes.apple.com/search")
        .header("User-Agent", USER_AGENT)
        .query(&[("term", term.as_str()), ("entity", "song"), ("limit", "1")])
        .timeout(Duration::from_millis(2500))
        .send()
        .await
        && let Ok(data) = resp.json::<ItunesResp>().await
        && let Some(url) = data
            .results
            .and_then(|v| v.into_iter().next())
            .and_then(|t| t.artwork_url_100)
    {
        return url.replace("100x100", "500x500");
    }

    // 2. Deezer Search (Title + Artist)
    if let Some(url) = deezer_search(http, &term).await {
        return url;
    }

    // 3. Deezer Search (Title only)
    if let Some(url) = deezer_search(http, &clean_title).await {
        return url;
    }

    DEFAULT_ALBUM_ART.to_string()
}

async fn deezer_search(http: &Client, query: &str) -> Option<String> {
    let resp = http
        .get("https://api.deezer.com/search")
        .header("User-Agent", USER_AGENT)
        .query(&[("q", query), ("limit", "1")])
        .timeout(Duration::from_millis(2500))
        .send()
        .await
        .ok()?;
    let data: DeezerResp = resp.json().await.ok()?;
    let album = data.data?.into_iter().next()?.album?;
    album.cover_xl.or(album.cover_big).or(album.cover_medium)
}

pub async fn extract_colors_from_url(http: &Client, url: &str) -> Option<ThemeColors> {
    if url.is_empty() {
        return None;
    }
    let bytes = http
        .get(url)
        .header("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?
        .bytes()
        .await
        .ok()?;

    tokio::task::spawn_blocking(move || extract_colors_from_bytes(&bytes))
        .await
        .ok()
        .flatten()
}

pub fn extract_colors_from_bytes(bytes: &[u8]) -> Option<ThemeColors> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(64, 64);

    // Quantize RGB into 5-bit buckets (32x32x32) to find dominant vibrant colors
    type RgbBucketKey = (u8, u8, u8);
    type RgbBucketAcc = (u64, u64, u64, u64);
    let mut buckets: HashMap<RgbBucketKey, RgbBucketAcc> = HashMap::new();
    for (_, _, px) in thumb.pixels() {
        if px[3] < 128 {
            continue;
        }
        let (r, g, b) = (px[0], px[1], px[2]);
        let key = (r >> 3, g >> 3, b >> 3);
        let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += r as u64;
        entry.1 += g as u64;
        entry.2 += b as u64;
        entry.3 += 1;
    }

    if buckets.is_empty() {
        return None;
    }

    struct Swatch {
        r: u8,
        g: u8,
        b: u8,
        h: f32,
        s: f32,
        l: f32,
        count: u64,
    }

    let swatches: Vec<Swatch> = buckets
        .into_values()
        .map(|(sr, sg, sb, c)| {
            let r = (sr / c) as u8;
            let g = (sg / c) as u8;
            let b = (sb / c) as u8;
            let (h, s, l) = rgb_to_hsl(r, g, b);
            Swatch { r, g, b, h, s, l, count: c }
        })
        .collect();

    let max_pop = swatches.iter().map(|s| s.count).max().unwrap_or(1) as f32;

    // Score Vibrant primary (high saturation, balanced lightness ~0.55)
    let primary_swatch = swatches
        .iter()
        .max_by(|a, b| {
            let sa = vibrant_score(a.s, a.l, a.count as f32 / max_pop, 0.52);
            let sb = vibrant_score(b.s, b.l, b.count as f32 / max_pop, 0.52);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        })?;

    // Score Secondary swatch with hue separation from primary
    let secondary_swatch = swatches
        .iter()
        .max_by(|a, b| {
            let ha = hue_distance(a.h, primary_swatch.h);
            let hb = hue_distance(b.h, primary_swatch.h);
            let sa = vibrant_score(a.s, a.l, a.count as f32 / max_pop, 0.65) + (ha / 180.0) * 1.4;
            let sb = vibrant_score(b.s, b.l, b.count as f32 / max_pop, 0.65) + (hb / 180.0) * 1.4;
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(primary_swatch);

    let (pr, pg, pb) = boost_for_dark_ui(primary_swatch.r, primary_swatch.g, primary_swatch.b);
    let (sr, sg, sb) = boost_for_dark_ui(secondary_swatch.r, secondary_swatch.g, secondary_swatch.b);

    Some(ThemeColors {
        primary: format!("#{pr:02x}{pg:02x}{pb:02x}"),
        secondary: format!("#{sr:02x}{sg:02x}{sb:02x}"),
    })
}

fn vibrant_score(s: f32, l: f32, pop_ratio: f32, target_l: f32) -> f32 {
    let sat_score = s * 3.0;
    let light_score = (1.0 - (l - target_l).abs() * 2.0).max(0.0) * 2.0;
    let pop_score = pop_ratio.sqrt() * 1.2;
    sat_score + light_score + pop_score
}

fn hue_distance(h1: f32, h2: f32) -> f32 {
    let diff = (h1 - h2).abs();
    diff.min(360.0 - diff)
}

fn boost_for_dark_ui(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    let l = l.clamp(0.45, 0.72);
    let s = if s > 0.08 { s.max(0.45) } else { s };
    hsl_to_rgb(h, s, l)
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;

    if d == 0.0 {
        return (0.0, 0.0, l);
    }

    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };

    let mut h = if (max - rf).abs() < f32::EPSILON {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() < f32::EPSILON {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hk = h / 360.0;

    let hue_to_rgb = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };

    let r = (hue_to_rgb(hk + 1.0 / 3.0) * 255.0).round() as u8;
    let g = (hue_to_rgb(hk) * 255.0).round() as u8;
    let b = (hue_to_rgb(hk - 1.0 / 3.0) * 255.0).round() as u8;
    (r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn test_extract_colors_from_synthetic_png() {
        let mut img = RgbaImage::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                if x < 16 {
                    img.put_pixel(x, y, Rgba([235, 64, 140, 255])); // Pink
                } else {
                    img.put_pixel(x, y, Rgba([40, 180, 245, 255])); // Sky Blue
                }
            }
        }
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();

        let colors = extract_colors_from_bytes(&buf.into_inner()).unwrap();
        assert!(colors.primary.starts_with('#') && colors.primary.len() == 7);
        assert!(colors.secondary.starts_with('#') && colors.secondary.len() == 7);
        assert_ne!(colors.primary, colors.secondary);
    }
}
