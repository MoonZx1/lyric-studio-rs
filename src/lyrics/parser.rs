use crate::types::LyricLine;
use regex::Regex;
use std::sync::LazyLock;

static LRC_TIME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[(\d+):(\d+(?:\.\d+)?)\]").unwrap());
static ALL_LRC_TAGS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\d+:\d+(?:\.\d+)?\]").unwrap());
static BRACKET_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[.*?\]").unwrap());
static ONLY_MUSIC_SYMBOLS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[♪♫♬♩🎵🎶\s.•·\-~]+$").unwrap());

pub fn is_instrumental_text(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return true;
    }
    matches!(
        t.as_str(),
        "♪" | "♫"
            | "♬"
            | "♩"
            | "🎶"
            | "🎵"
            | "..."
            | "…"
            | "•••"
            | "---"
            | "—"
            | "instrumental"
            | "[instrumental]"
            | "(instrumental)"
            | "(music)"
            | "[music]"
    ) || ONLY_MUSIC_SYMBOLS_RE.is_match(&t)
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut raw: Vec<LyricLine> = Vec::new();
    for line in lrc.lines() {
        if let Some(caps) = LRC_TIME_RE.captures(line) {
            let mins: f64 = caps[1].parse().unwrap_or(0.0);
            let secs: f64 = caps[2].parse().unwrap_or(0.0);
            let time = (mins * 60.0 + secs) * 1000.0;
            let text = ALL_LRC_TAGS_RE.replace_all(line, "").trim().to_string();
            raw.push(LyricLine { time, text });
        }
    }

    if !raw.iter().any(|l| !l.text.is_empty()) {
        return Vec::new();
    }

    // Preserve empty timestamp lines as instrumental markers ("♪") when they mark a real break (>= 3s)
    let mut parsed: Vec<LyricLine> = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let item = &raw[i];
        if !item.text.is_empty() {
            parsed.push(item.clone());
        } else {
            let next = raw.get(i + 1);
            let is_real_break = match next {
                None => true,
                Some(n) => (n.time - item.time) >= 3000.0,
            };
            let prev_is_break = parsed.last().is_some_and(|p| p.text == "♪");
            if is_real_break && !prev_is_break {
                parsed.push(LyricLine {
                    time: item.time,
                    text: "♪".to_string(),
                });
            }
        }
    }

    parsed
}

pub fn create_artificial_timestamps(raw_lyrics: &str, duration_ms: f64) -> Option<Vec<LyricLine>> {
    let clean_lines: Vec<String> = raw_lyrics
        .lines()
        .map(|line| BRACKET_TAG_RE.replace_all(line.trim(), "").trim().to_string())
        .filter(|line| !line.is_empty() && !line.starts_with('[') && !line.contains("Contributors"))
        .collect();

    if clean_lines.is_empty() {
        return None;
    }

    let song_dur = if duration_ms > 0.0 {
        duration_ms
    } else {
        180_000.0
    };
    let time_per_line = song_dur / clean_lines.len() as f64;

    Some(
        clean_lines
            .into_iter()
            .enumerate()
            .map(|(i, text)| LyricLine {
                time: i as f64 * time_per_line,
                text,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_lrc_and_instrumental_breaks() {
        let lrc = "\
[00:10.00] First line
[00:15.00]
[00:22.50] Second line
[00:24.00]
[00:25.00] Third line
";
        let parsed = parse_lrc(lrc);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].text, "First line");
        assert_eq!(parsed[0].time, 10_000.0);
        // 7.5s gap -> kept as "♪"
        assert_eq!(parsed[1].text, "♪");
        assert_eq!(parsed[1].time, 15_000.0);
        assert_eq!(parsed[2].text, "Second line");
        // 1s gap -> ignored
        assert_eq!(parsed[3].text, "Third line");
    }

    #[test]
    fn test_is_instrumental_text() {
        assert!(is_instrumental_text(""));
        assert!(is_instrumental_text("♪"));
        assert!(is_instrumental_text("[Instrumental]"));
        assert!(is_instrumental_text("..."));
        assert!(!is_instrumental_text("Hello world"));
    }

    #[test]
    fn test_artificial_timestamps() {
        let raw = "[Verse 1]\nLine A\nLine B\n12 Contributors\n[Chorus]\nLine C";
        let lines = create_artificial_timestamps(raw, 90_000.0).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Line A");
        assert_eq!(lines[1].time, 30_000.0);
        assert_eq!(lines[2].time, 60_000.0);
    }
}
