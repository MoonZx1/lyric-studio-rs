use anyhow::Result;
use lindera::dictionary::load_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;
use std::borrow::Cow;
use wana_kana::ConvertJapanese;

pub struct RomajiConverter {
    segmenter: Segmenter,
}

impl RomajiConverter {
    pub fn new() -> Result<Self> {
        let dictionary = load_dictionary("embedded://ipadic")
            .map_err(|e| anyhow::anyhow!("Failed to load embedded IPADIC: {e}"))?;
        let segmenter = Segmenter::new(Mode::Normal, dictionary, None);
        Ok(Self { segmenter })
    }

    pub fn has_japanese(text: &str) -> bool {
        text.chars().any(|c| {
            matches!(
                c as u32,
                0x3040..=0x309F // Hiragana
                    | 0x30A0..=0x30FF // Katakana
                    | 0x4E00..=0x9FFF // CJK Unified Ideographs
                    | 0x3400..=0x4DBF // CJK Extension A
            )
        })
    }

    pub fn convert(&self, text: &str) -> String {
        if !Self::has_japanese(text) {
            return String::new();
        }

        let Ok(mut tokens) = self.segmenter.segment(Cow::Borrowed(text)) else {
            return text.to_romaji();
        };

        let mut parts: Vec<String> = Vec::with_capacity(tokens.len());
        for token in tokens.iter_mut() {
            // IPADIC detail index 7 is reading (Katakana)
            let reading = token
                .get_detail(7)
                .filter(|r| !r.is_empty() && *r != "*")
                .map(|r| r.to_romaji());

            let surface = token.surface.as_ref();
            if surface.trim().is_empty() {
                continue;
            }

            let piece = match reading {
                Some(r) if !r.is_empty() => r,
                _ => {
                    if Self::has_japanese(surface) {
                        surface.to_romaji()
                    } else {
                        surface.to_string()
                    }
                }
            };

            let trimmed = piece.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
        }

        // Join tokens with spacing while keeping punctuation tidy
        let mut out = String::new();
        for part in parts {
            let is_punct = part.len() == 1
                && matches!(
                    part.as_bytes()[0],
                    b',' | b'.' | b'!' | b'?' | b')' | b']' | b':' | b';'
                );
            if !out.is_empty() && !is_punct && !out.ends_with('(') && !out.ends_with('[') {
                out.push(' ');
            }
            out.push_str(&part);
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_japanese() {
        assert!(RomajiConverter::has_japanese("愛してる"));
        assert!(RomajiConverter::has_japanese("こんにちは"));
        assert!(!RomajiConverter::has_japanese("Hello world สวัสดี"));
    }

    #[test]
    fn test_kanji_and_kana_to_romaji() {
        let converter = RomajiConverter::new().expect("embedded IPADIC loads");
        let romaji = converter.convert("東京の夜に星を見る");
        assert!(!romaji.is_empty());
        assert!(romaji.is_ascii(), "expected ASCII romaji, got: {romaji}");
        assert!(romaji.to_lowercase().contains("toukyou") || romaji.to_lowercase().contains("tokyo"));
    }
}
