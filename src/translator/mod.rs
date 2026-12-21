pub mod romaji;

use crate::config::USER_AGENT;
use crate::lyrics::parser::is_instrumental_text;
use crate::translator::romaji::RomajiConverter;
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

#[derive(Default)]
struct CacheState {
    song_id: String,
    translations: HashMap<String, String>,
    romaji: HashMap<String, String>,
    in_flight_trans: HashSet<String>,
    in_flight_romaji: HashSet<String>,
}

#[derive(Clone)]
pub struct TranslatorService {
    http: Client,
    state: Arc<RwLock<CacheState>>,
    romaji_converter: Arc<RwLock<Option<Arc<RomajiConverter>>>>,
}

impl TranslatorService {
    pub fn new(http: Client) -> Self {
        Self {
            http,
            state: Arc::new(RwLock::new(CacheState::default())),
            romaji_converter: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn init_romaji(&self) -> anyhow::Result<()> {
        let converter = tokio::task::spawn_blocking(RomajiConverter::new).await??;
        let mut guard = self.romaji_converter.write().await;
        *guard = Some(Arc::new(converter));
        Ok(())
    }

    pub async fn clear_song_cache(&self, song_id: &str) {
        let mut st = self.state.write().await;
        if st.song_id != song_id {
            st.song_id = song_id.to_string();
            st.translations.clear();
            st.romaji.clear();
            st.in_flight_trans.clear();
            st.in_flight_romaji.clear();
        }
    }

    pub async fn get_cached_translation(&self, line: &str) -> String {
        let st = self.state.read().await;
        st.translations.get(line).cloned().unwrap_or_default()
    }

    pub async fn get_cached_romaji(&self, line: &str) -> String {
        let st = self.state.read().await;
        st.romaji.get(line).cloned().unwrap_or_default()
    }

    pub async fn translate_bulk(
        &self,
        lines: &[String],
        target_lang: &str,
        start_index: usize,
    ) -> usize {
        if lines.is_empty() {
            return 0;
        }

        let safe_start = start_index.min(lines.len().saturating_sub(1));
        let ordered = lines[safe_start..].iter().chain(lines[..safe_start].iter());

        let (song_id_snapshot, to_translate) = {
            let mut st = self.state.write().await;
            let snap = st.song_id.clone();
            let mut pending = Vec::new();
            let mut seen = HashSet::new();

            for line in ordered {
                if is_instrumental_text(line) || !seen.insert(line.as_str()) {
                    continue;
                }
                if st.translations.contains_key(line) {
                    continue;
                }
                if is_already_target_thai(line, target_lang) {
                    st.translations.insert(line.clone(), String::new());
                    continue;
                }
                if st.in_flight_trans.insert(line.clone()) {
                    pending.push(line.clone());
                }
            }
            (snap, pending)
        };

        if to_translate.is_empty() {
            return 0;
        }

        let chunks = build_chunks(&to_translate, 15, 1200);
        let mut translated_count = 0usize;

        for chunk in chunks {
            if self.state.read().await.song_id != song_id_snapshot {
                break;
            }

            let translated_chunk = self.translate_chunk_aligned(&chunk, target_lang).await;

            let mut st = self.state.write().await;
            if st.song_id != song_id_snapshot {
                break;
            }

            for (original, raw_trans) in chunk.iter().zip(translated_chunk) {
                let trimmed = raw_trans.trim();
                let final_trans = if trimmed.eq_ignore_ascii_case(original.trim()) {
                    String::new()
                } else {
                    trimmed.to_string()
                };
                if !final_trans.is_empty() {
                    translated_count += 1;
                }
                st.translations.insert(original.clone(), final_trans);
                st.in_flight_trans.remove(original);
            }
        }

        // Clean up any leftover in_flight entries if aborted mid-song
        let mut st = self.state.write().await;
        for line in &to_translate {
            st.in_flight_trans.remove(line);
        }

        translated_count
    }

    pub async fn romaji_bulk(&self, lines: &[String], start_index: usize) -> usize {
        if lines.is_empty() {
            return 0;
        }
        let converter = {
            let guard = self.romaji_converter.read().await;
            guard.clone()
        };
        let Some(converter) = converter else {
            return 0;
        };

        let safe_start = start_index.min(lines.len().saturating_sub(1));
        let ordered = lines[safe_start..].iter().chain(lines[..safe_start].iter());

        let (song_id_snapshot, to_convert) = {
            let mut st = self.state.write().await;
            let snap = st.song_id.clone();
            let mut pending = Vec::new();
            let mut seen = HashSet::new();

            for line in ordered {
                if is_instrumental_text(line) || !seen.insert(line.as_str()) {
                    continue;
                }
                if st.romaji.contains_key(line) {
                    continue;
                }
                if st.in_flight_romaji.insert(line.clone()) {
                    pending.push(line.clone());
                }
            }
            (snap, pending)
        };

        if to_convert.is_empty() {
            return 0;
        }

        let mut converted_count = 0usize;
        let conv_clone = Arc::clone(&converter);
        let lines_for_blocking = to_convert.clone();

        let results: Vec<(String, String)> = tokio::task::spawn_blocking(move || {
            lines_for_blocking
                .into_iter()
                .map(|line| {
                    let r = if RomajiConverter::has_japanese(&line) {
                        conv_clone.convert(&line)
                    } else {
                        String::new()
                    };
                    (line, r)
                })
                .collect()
        })
        .await
        .unwrap_or_default();

        let mut st = self.state.write().await;
        if st.song_id == song_id_snapshot {
            for (original, rom) in results {
                if !rom.is_empty() {
                    converted_count += 1;
                }
                st.romaji.insert(original.clone(), rom);
                st.in_flight_romaji.remove(&original);
            }
        }
        for line in &to_convert {
            st.in_flight_romaji.remove(line);
        }

        converted_count
    }

    async fn translate_via_gtx(&self, text: &str, target_lang: &str) -> anyhow::Result<String> {
        let resp = self
            .http
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", "gtx"),
                ("sl", "auto"),
                ("tl", target_lang),
                ("dt", "t"),
            ])
            .header("User-Agent", USER_AGENT)
            .form(&[("q", text)])
            .timeout(Duration::from_secs(8))
            .send()
            .await?;

        if !resp.status().is_success() {
            anyhow::bail!("GTX HTTP {}", resp.status());
        }

        let val: Value = resp.json().await?;
        let arr = val
            .get(0)
            .and_then(|v| v.as_array())
            .ok_or_else(|| anyhow::anyhow!("Unexpected GTX response"))?;

        let mut out = String::new();
        for part in arr {
            if let Some(seg) = part.get(0).and_then(|v| v.as_str()) {
                out.push_str(seg);
            }
        }
        Ok(out)
    }

    fn translate_chunk_aligned<'a>(
        &'a self,
        chunk: &'a [String],
        target_lang: &'a str,
    ) -> Pin<Box<dyn Future<Output = Vec<String>> + Send + 'a>> {
        Box::pin(async move {
            if chunk.is_empty() {
                return Vec::new();
            }
            if chunk.len() == 1 {
                let translated = self
                    .translate_via_gtx(&chunk[0], target_lang)
                    .await
                    .unwrap_or_default();
                return vec![translated.trim().to_string()];
            }

            let joined = chunk.join("\n");
            if let Ok(translated_joined) = self.translate_via_gtx(&joined, target_lang).await {
                let split_lines: Vec<String> = translated_joined
                    .split('\n')
                    .map(|s| s.trim().to_string())
                    .collect();
                if split_lines.len() == chunk.len() {
                    return split_lines;
                }
            }

            let mid = chunk.len().div_ceil(2);
            let (mut left, right) = tokio::join!(
                self.translate_chunk_aligned(&chunk[..mid], target_lang),
                self.translate_chunk_aligned(&chunk[mid..], target_lang),
            );
            left.extend(right);
            left
        })
    }
}

fn is_already_target_thai(line: &str, target_lang: &str) -> bool {
    if target_lang != "th" {
        return false;
    }
    let mut thai_count = 0usize;
    let mut foreign_count = 0usize;
    for c in line.chars() {
        let cp = c as u32;
        if (0x0E00..=0x0E7F).contains(&cp) {
            thai_count += 1;
        } else if c.is_ascii_alphabetic()
            || (0x3040..=0x30FF).contains(&cp)
            || (0x4E00..=0x9FFF).contains(&cp)
            || (0xAC00..=0xD7AF).contains(&cp)
        {
            foreign_count += 1;
        }
    }
    thai_count > 0 && thai_count >= foreign_count
}

fn build_chunks(lines: &[String], max_lines: usize, max_chars: usize) -> Vec<Vec<String>> {
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut current_len = 0usize;

    for line in lines {
        if !current.is_empty()
            && (current.len() >= max_lines || current_len + line.len() + 1 > max_chars)
        {
            chunks.push(current);
            current = Vec::new();
            current_len = 0;
        }
        current_len += line.len() + 1;
        current.push(line.clone());
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_already_target_thai() {
        assert!(is_already_target_thai("ฉันคิดถึงเธอ", "th"));
        assert!(!is_already_target_thai("I miss you so much", "th"));
        assert!(!is_already_target_thai("ฉันคิดถึงเธอ", "en"));
    }

    #[test]
    fn test_build_chunks() {
        let lines: Vec<String> = (0..20).map(|i| format!("Line {i}")).collect();
        let chunks = build_chunks(&lines, 15, 1200);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 15);
        assert_eq!(chunks[1].len(), 5);
    }
}
