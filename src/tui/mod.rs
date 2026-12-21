pub mod anims;

use crate::config::SyncMode;
use crate::tui::anims::ALL_ANIMS;
use crate::types::{LogEntry, LogLevel, TrackInfo, format_time};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use std::io::{self, Stdout};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct TuiState {
    pub started: bool,
    pub mode: SyncMode,
    pub has_token: bool,
    pub gateway_ready: bool,
    pub web_port: u16,
    pub offset_ms: i64,
    pub track: Option<TrackInfo>,
    pub lyric_line: String,
    pub sub_lyric: String,
    pub has_synced_lyrics: bool,
    pub status_preview: String,
    pub discord_status: String,
    pub suspension_secs: Option<u64>,
    pub permission_hint: Option<String>,
    pub mood_badge: String,
    pub logs: Vec<LogEntry>,
    pub anim_index: usize,
    pub anim_frame: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiAction {
    None,
    SelectMode(SyncMode),
    CycleMode,
    OffsetDelta(i64),
    Quit,
}

pub struct TuiRunner {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TuiRunner {
    pub fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;

        // Restore terminal cleanly on panic
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
            prev_hook(info);
        }));

        Ok(Self { terminal })
    }

    pub fn draw(&mut self, state: &TuiState) -> anyhow::Result<()> {
        self.terminal.draw(|f| render(f, state))?;
        Ok(())
    }

    pub fn poll_action(&self, started: bool, has_token: bool) -> TuiAction {
        let Ok(ready) = event::poll(Duration::from_millis(10)) else {
            return TuiAction::None;
        };
        if !ready {
            return TuiAction::None;
        }
        let Ok(Event::Key(key)) = event::read() else {
            return TuiAction::None;
        };
        if key.kind != KeyEventKind::Press {
            return TuiAction::None;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            return TuiAction::Quit;
        }
        if key.code == KeyCode::Esc {
            return TuiAction::Quit;
        }

        if let KeyCode::Char(c) = key.code {
            let ch = c.to_lowercase().next().unwrap_or(c);
            // Quick exit: q / Q / ๆ (Thai Kedmanee Q)
            if ch == 'q' || ch == 'ๆ' {
                return TuiAction::Quit;
            }

            if !started {
                return match_startup_key(ch, has_token);
            } else {
                // Toggle Mode: M / ท / ฒ / ม
                if matches!(ch, 'm' | 'ท' | 'ฒ' | 'ม') {
                    return TuiAction::CycleMode;
                }
                // Offset +100ms: + / = / ช / ๙
                if matches!(ch, '+' | '=' | 'ช' | '๙') {
                    return TuiAction::OffsetDelta(100);
                }
                // Offset -100ms: - / _ / ข / ๘
                if matches!(ch, '-' | '_' | 'ข' | '๘') {
                    return TuiAction::OffsetDelta(-100);
                }
            }
        }

        TuiAction::None
    }
}

impl Drop for TuiRunner {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

fn match_startup_key(ch: char, has_token: bool) -> TuiAction {
    // 4 / ภ / $ / r / พ -> LOCAL RPC (always available)
    if matches!(ch, '4' | 'ภ' | '$' | '๔' | 'r' | 'พ') {
        return TuiAction::SelectMode(SyncMode::Rpc);
    }
    if !has_token {
        return TuiAction::None;
    }
    // 3 / - / # / ๒ / ๓ / h / ห -> HYBRID
    if matches!(ch, '3' | '-' | '#' | '๒' | '๓' | 'h' | 'ห') {
        return TuiAction::SelectMode(SyncMode::Hybrid);
    }
    // 2 / / / @ / d / ด -> DIRECT
    if matches!(ch, '2' | '/' | '@' | 'd' | 'ด') {
        return TuiAction::SelectMode(SyncMode::Direct);
    }
    // 1 / ๅ / + / ๑ / s -> STABLE
    if matches!(ch, '1' | 'ๅ' | '+' | '๑' | 's') {
        return TuiAction::SelectMode(SyncMode::Stable);
    }
    TuiAction::None
}

fn render(f: &mut Frame, state: &TuiState) {
    if !state.started {
        render_startup(f, state);
    } else {
        render_dashboard(f, state);
    }
}

fn render_startup(f: &mut Frame, state: &TuiState) {
    let area = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(11),
            Constraint::Min(3),
        ])
        .split(area);

    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            "  LYRIC STUDIO RS  ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!("v{} · {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS),
            Style::default().fg(Color::DarkGray),
        ),
    ]))
    .alignment(Alignment::Left);
    f.render_widget(title, chunks[0]);

    let token_style = if state.has_token {
        Style::default().fg(Color::White)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let token_hint = if state.has_token {
        if state.gateway_ready {
            Span::styled("  (Token OK · Gateway Ready)", Style::default().fg(Color::Green))
        } else {
            Span::styled("  (Token OK · Connecting...)", Style::default().fg(Color::Yellow))
        }
    } else {
        Span::styled("  (No DISCORD_TOKEN in .env)", Style::default().fg(Color::DarkGray))
    };

    let options = vec![
        Line::from(vec![
            Span::styled(" Select Sync Mode ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            token_hint,
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("  [1/ๅ] ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::styled("STABLE    — Custom Status lyrics (User Token)", token_style),
        ]),
        Line::from(vec![
            Span::styled("  [2//] ", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
            Span::styled("DIRECT    — Rich Presence Listening Card (User Token)", token_style),
        ]),
        Line::from(vec![
            Span::styled("  [3/-] ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
            Span::styled("HYBRID    — Rich Presence Card + Custom Status (User Token)", token_style),
        ]),
        Line::from(vec![
            Span::styled("  [4/ภ] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
            Span::styled(
                "LOCAL RPC — Official Discord IPC (No Token Required!)",
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!("  Web Dashboard: http://localhost:{}", state.web_port),
                Style::default().fg(Color::DarkGray),
            ),
        ]),
    ];

    let panel = Paragraph::new(options)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .wrap(Wrap { trim: false });
    f.render_widget(panel, chunks[1]);

    let footer = Paragraph::new("  Press [1/2/3/4] (or Thai ๅ / - ภ) to start · [Q/ๆ/^C] Exit")
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(footer, chunks[2]);
}

fn render_dashboard(f: &mut Frame, state: &TuiState) {
    let area = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3), // Header
            Constraint::Length(7), // Player + ASCII Anim
            Constraint::Length(6), // Lyrics
            Constraint::Min(5),    // Logs
            Constraint::Length(1), // Footer
        ])
        .split(area);

    // 1. Header
    let mode_color = match state.mode {
        SyncMode::Stable => Color::Cyan,
        SyncMode::Direct => Color::Magenta,
        SyncMode::Hybrid => Color::Green,
        SyncMode::Rpc => Color::Yellow,
    };

    let (src_text, src_color) = match &state.track {
        Some(t) => match t.source.as_str() {
            "SPOTIFY" => ("SPOTIFY", Color::Green),
            "APPLE_MUSIC" => ("APPLE MUSIC", Color::Magenta),
            "YT MUSIC APP" => ("YT APP", Color::Red),
            "WEB-YT" => ("WEB-YT", Color::Red),
            "WIN-MEDIA" => ("WIN SMTC", Color::Blue),
            "LINUX-MPRIS" => ("MPRIS", Color::Cyan),
            _ => (t.source.as_str(), Color::White),
        },
        None => ("NONE", Color::DarkGray),
    };

    let (status_text, status_color) = if let Some(secs) = state.suspension_secs {
        (format!("BLOCKED ({secs}s)"), Color::Red)
    } else {
        let color = match state.discord_status.as_str() {
            "OK" => Color::Green,
            "READY" | "CONN..." => Color::Yellow,
            _ => Color::Red,
        };
        (state.discord_status.clone(), color)
    };

    let header_lines = vec![
        Line::from(vec![
            Span::styled(
                " RETRO-FUTURE LYRIC STUDIO RS ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                format!("http://localhost:{}", state.web_port),
                Style::default().fg(Color::DarkGray),
            ),
        ]),
        Line::from(vec![
            Span::styled(" Mode: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                state.mode.display_name(),
                Style::default().fg(mode_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled("   Src: ", Style::default().fg(Color::DarkGray)),
            Span::styled(src_text, Style::default().fg(src_color).add_modifier(Modifier::BOLD)),
            Span::styled("   Status: ", Style::default().fg(Color::DarkGray)),
            Span::styled(status_text, Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
            Span::styled("   Offset: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{:+}ms", state.offset_ms),
                Style::default().fg(Color::White),
            ),
            Span::styled("   Vibe: ", Style::default().fg(Color::DarkGray)),
            Span::styled(state.mood_badge.as_str(), Style::default().fg(Color::Cyan)),
        ]),
    ];
    let header = Paragraph::new(header_lines).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(header, chunks[0]);

    // 2. Player Stage
    let player_content: Vec<Line> = if let Some(hint) = &state.permission_hint {
        vec![
            Line::from(""),
            Line::from(Span::styled(
                "  ⚠️  CHECK PERMISSION  ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(format!("  {hint}"), Style::default().fg(Color::White))),
        ]
    } else if state.suspension_secs.is_some() {
        vec![
            Line::from(""),
            Line::from(Span::styled(
                "  ⚠️  RATE LIMIT DETECTED  ",
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "  Discord is blocking updates. Auto-pausing for safety...",
                Style::default().fg(Color::Red),
            )),
        ]
    } else {
        let anim_set = ALL_ANIMS[state.anim_index % ALL_ANIMS.len()];
        let frame = anim_set[state.anim_frame % anim_set.len()];

        let bar_width = 36usize;
        let (title, artist, pos_ms, dur_ms) = match &state.track {
            Some(t) => (
                t.title.to_uppercase(),
                t.artist.clone(),
                (t.position_ms + state.offset_ms as f64).max(0.0),
                t.duration_ms.max(0.0),
            ),
            None => (
                "SYSTEM IDLE".to_string(),
                "Waiting for audio signal...".to_string(),
                0.0,
                0.0,
            ),
        };
        let progress = if dur_ms > 0.0 {
            (pos_ms / dur_ms).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let filled = (progress * bar_width as f64).floor() as usize;
        let bar_filled = "█".repeat(filled);
        let bar_empty = "░".repeat(bar_width.saturating_sub(filled));
        let time_str = if state.track.is_some() {
            format!("{} / {}", format_time(pos_ms), format_time(dur_ms))
        } else {
            String::new()
        };

        vec![
            Line::from(Span::styled(frame[0], Style::default().fg(Color::Magenta))),
            Line::from(vec![
                Span::styled(frame[1], Style::default().fg(Color::Magenta)),
                Span::raw("   "),
                Span::styled(
                    title,
                    Style::default()
                        .fg(if state.track.is_some() { Color::White } else { Color::DarkGray })
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled(frame[2], Style::default().fg(Color::Magenta)),
                Span::raw("   "),
                Span::styled(
                    artist,
                    Style::default().fg(if state.track.is_some() { Color::Cyan } else { Color::DarkGray }),
                ),
            ]),
            Line::from(vec![
                Span::styled(frame[3], Style::default().fg(Color::Magenta)),
                Span::raw("   "),
                Span::styled(bar_filled, Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                Span::styled(bar_empty, Style::default().fg(Color::DarkGray)),
            ]),
            Line::from(vec![
                Span::styled(frame[4], Style::default().fg(Color::Magenta)),
                Span::raw("   "),
                Span::styled(time_str, Style::default().fg(Color::DarkGray)),
            ]),
        ]
    };

    let player_widget = Paragraph::new(player_content).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(player_widget, chunks[1]);

    // 3. Lyrics Panel
    let (badge_text, badge_style) = if state.lyric_line == "LOADING..." {
        (
            " LYRICS : SEARCHING... ",
            Style::default().fg(Color::White).bg(Color::Cyan).add_modifier(Modifier::BOLD),
        )
    } else if state.lyric_line == "NO LYRICS" {
        (
            " LYRICS : NOT FOUND ",
            Style::default().fg(Color::White).bg(Color::Red).add_modifier(Modifier::BOLD),
        )
    } else if state.has_synced_lyrics {
        (
            " LYRICS : FOUND & SYNCED ",
            Style::default().fg(Color::Black).bg(Color::Green).add_modifier(Modifier::BOLD),
        )
    } else {
        (
            " LYRICS ",
            Style::default().fg(Color::White).bg(Color::Cyan).add_modifier(Modifier::BOLD),
        )
    };

    let mut lyric_lines = vec![
        Line::from(Span::styled(badge_text, badge_style)),
        Line::from(vec![
            Span::styled(" » ", Style::default().fg(Color::Cyan)),
            Span::styled(
                state.lyric_line.as_str(),
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    if !state.sub_lyric.is_empty() {
        lyric_lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(state.sub_lyric.as_str(), Style::default().fg(Color::LightMagenta)),
        ]));
    }
    if !state.status_preview.is_empty() {
        let preview = state.status_preview.replace('\n', " · ");
        lyric_lines.push(Line::from(vec![
            Span::styled(" DC: ", Style::default().fg(Color::DarkGray)),
            Span::styled(preview, Style::default().fg(Color::Gray)),
        ]));
    }

    let lyrics_widget = Paragraph::new(lyric_lines)
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(lyrics_widget, chunks[2]);

    // 4. System Logs
    let log_lines: Vec<Line> = if state.logs.is_empty() {
        vec![Line::from(Span::styled(" Ready.", Style::default().fg(Color::DarkGray)))]
    } else {
        state
            .logs
            .iter()
            .take(5)
            .map(|entry| {
                let color = match entry.level {
                    LogLevel::Error => Color::Red,
                    LogLevel::Warn => Color::Yellow,
                    LogLevel::Success => Color::Green,
                    LogLevel::Info => Color::DarkGray,
                };
                Line::from(vec![
                    Span::styled(format!(" [{}] ", entry.time), Style::default().fg(color)),
                    Span::styled(entry.message.as_str(), Style::default().fg(Color::White)),
                ])
            })
            .collect()
    };
    let logs_widget = Paragraph::new(log_lines).block(
        Block::default()
            .title(Span::styled(" System Logs ", Style::default().fg(Color::DarkGray)))
            .borders(Borders::NONE),
    );
    f.render_widget(logs_widget, chunks[3]);

    // 5. Footer
    let footer = Paragraph::new(" [M/ท] Mode   [+/-/ช/ข] Offset ±100ms   [Q/ๆ/^C] Exit")
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(footer, chunks[4]);
}
