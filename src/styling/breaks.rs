use crate::styling::fonts::apply_font;

const VIBING_KAOMOJI: &[&str] = &[
    "₍^.\u{00A0}.^₎⟆\u{00A0}♪",
    "₍^._.^₎\u{00A0}♫",
    "₍^.\u{00A0}.^₎⟆\u{00A0}♬",
    "₍^\u{00A0}ᵕ\u{00A0}^₎\u{00A0}♪",
];

const WAVE_FRAMES: &[&str] = &["▁▄▂▆▃", "▄▂▆▃▅", "▂▆▃▅▁", "▆▃▅▁▄"];

const VINYL_FRAMES: &[&str] = &["◉\u{00A0}──", "◎\u{00A0}──"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakDisplay {
    pub resolved: &'static str,
    pub badge: String,
    pub line: String,
}

pub fn resolve_break_style(style: &str, mood: &str) -> &'static str {
    match style {
        "cat" => "cat",
        "wave" => "wave",
        "dark" => "dark",
        "vinyl" => "vinyl",
        _ => match mood {
            "dark" | "sad" => "dark",
            "hype" => "wave",
            _ => "cat",
        },
    }
}

pub fn get_break_display(
    style: &str,
    mood: &str,
    section: &str,
    title: &str,
    font_style: &str,
    now_ms: u64,
) -> BreakDisplay {
    const INTERVAL_MS: u64 = 3500;
    let resolved = resolve_break_style(style, mood);
    let step = (now_ms / INTERVAL_MS) as usize;
    let styled_title = if !title.is_empty() && font_style != "normal" {
        apply_font(title, font_style)
    } else {
        title.to_string()
    };

    let (badge, line) = match resolved {
        "wave" => {
            let wave = WAVE_FRAMES[step % WAVE_FRAMES.len()];
            let line = if styled_title.is_empty() {
                wave.to_string()
            } else {
                format!("{wave}\u{00A0}·\u{00A0}{styled_title}")
            };
            (wave.to_string(), line)
        }
        "dark" => {
            let icon = if section == "outro" {
                if step.is_multiple_of(2) { "☾" } else { "✧" }
            } else if step.is_multiple_of(2) {
                "✦"
            } else {
                "✧"
            };
            let label_raw = match section {
                "intro" => "intro",
                "outro" => "outro",
                "solo" => "solo",
                _ => "vibing",
            };
            let label = if font_style != "normal" {
                apply_font(label_raw, font_style)
            } else {
                label_raw.to_string()
            };
            let badge = format!("{icon}\u{00A0}{label}");
            let line = if styled_title.is_empty() {
                badge.clone()
            } else {
                format!("{badge}\u{00A0}//\u{00A0}{styled_title}")
            };
            (badge, line)
        }
        "vinyl" => {
            let vinyl = VINYL_FRAMES[step % VINYL_FRAMES.len()];
            let line = if styled_title.is_empty() {
                vinyl.to_string()
            } else {
                format!("{vinyl} {styled_title}")
            };
            (vinyl.to_string(), line)
        }
        _ => {
            let cat = VIBING_KAOMOJI[step % VIBING_KAOMOJI.len()];
            let line = if styled_title.is_empty() {
                cat.to_string()
            } else {
                format!("{cat} {styled_title}")
            };
            (cat.to_string(), line)
        }
    };

    BreakDisplay {
        resolved,
        badge,
        line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_break_style() {
        assert_eq!(resolve_break_style("auto", "dark"), "dark");
        assert_eq!(resolve_break_style("auto", "sad"), "dark");
        assert_eq!(resolve_break_style("auto", "hype"), "wave");
        assert_eq!(resolve_break_style("auto", "chill"), "cat");
        assert_eq!(resolve_break_style("vinyl", "dark"), "vinyl");
    }

    #[test]
    fn test_get_break_display_modes() {
        let dark = get_break_display("auto", "dark", "outro", "After Hours", "normal", 0);
        assert_eq!(dark.resolved, "dark");
        assert_eq!(dark.badge, "☾\u{00A0}outro");
        assert!(dark.line.contains("After Hours"));

        let wave = get_break_display("wave", "chill", "solo", "Starboy", "normal", 3500);
        assert_eq!(wave.resolved, "wave");
        assert_eq!(wave.badge, WAVE_FRAMES[1]);
        assert!(wave.line.contains("Starboy"));

        let cat = get_break_display("cat", "chill", "intro", "Blue", "soft_italic", 0);
        assert_eq!(cat.resolved, "cat");
        assert!(cat.badge.contains("♪"));
        assert!(cat.line.contains("𝑏𝑙𝑢𝑒"));
    }
}
