use crate::config::WebSettings;
use crate::types::{MediaAction, PlaybackBroadcast, ThemeColors};
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast, mpsc};

const DASHBOARD_HTML: &str = include_str!("../../assets/index.html");

#[derive(Debug, Clone)]
pub enum WebCommand {
    SetOffset(i64),
    SetSettings(WebSettings),
    MediaControl(MediaAction),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum ServerEvent {
    State {
        offset: i64,
        settings: WebSettings,
        colors: ThemeColors,
    },
    Colors(ThemeColors),
    Playback(Option<Box<PlaybackBroadcast>>),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
enum ClientMessage {
    SetOffset(i64),
    SetSettings(WebSettings),
    MediaControl(MediaAction),
}

#[derive(Clone)]
pub struct WebHub {
    tx: broadcast::Sender<String>,
    cmd_tx: mpsc::UnboundedSender<WebCommand>,
    pub offset: Arc<RwLock<i64>>,
    pub settings: Arc<RwLock<WebSettings>>,
    pub colors: Arc<RwLock<ThemeColors>>,
    pub last_playback: Arc<RwLock<Option<PlaybackBroadcast>>>,
}

impl WebHub {
    pub fn new(
        initial_offset: i64,
        cmd_tx: mpsc::UnboundedSender<WebCommand>,
    ) -> Self {
        let (tx, _) = broadcast::channel(64);
        Self {
            tx,
            cmd_tx,
            offset: Arc::new(RwLock::new(initial_offset)),
            settings: Arc::new(RwLock::new(WebSettings::default())),
            colors: Arc::new(RwLock::new(ThemeColors::default())),
            last_playback: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn broadcast_state(&self) {
        let offset = *self.offset.read().await;
        let settings = self.settings.read().await.clone();
        let colors = self.colors.read().await.clone();
        let ev = ServerEvent::State {
            offset,
            settings,
            colors,
        };
        if let Ok(text) = serde_json::to_string(&ev) {
            let _ = self.tx.send(text);
        }
    }

    pub async fn set_colors(&self, colors: ThemeColors) {
        *self.colors.write().await = colors.clone();
        if let Ok(text) = serde_json::to_string(&ServerEvent::Colors(colors)) {
            let _ = self.tx.send(text);
        }
    }

    pub async fn broadcast_playback(&self, data: Option<PlaybackBroadcast>) {
        *self.last_playback.write().await = data.clone();
        if let Ok(text) = serde_json::to_string(&ServerEvent::Playback(data.map(Box::new))) {
            let _ = self.tx.send(text);
        }
    }

    pub async fn get_offset(&self) -> i64 {
        *self.offset.read().await
    }

    pub async fn set_offset(&self, val: i64) {
        *self.offset.write().await = val.clamp(-5000, 5000);
        self.broadcast_state().await;
    }

    pub async fn get_settings(&self) -> WebSettings {
        self.settings.read().await.clone()
    }

    pub async fn get_colors(&self) -> ThemeColors {
        self.colors.read().await.clone()
    }

    /// Bind localhost (IPv4 127.0.0.1 + optional IPv6 ::1) with automatic port fallback
    /// (`preferred_port..=preferred_port+10`) so a busy port never fails silently.
    pub async fn start_server(self, preferred_port: u16) -> anyhow::Result<u16> {
        let app = Router::new()
            .route("/", get(index_handler))
            .route("/ws", get(ws_handler))
            .route("/health", get(|| async { axum::Json(json!({ "ok": true })) }))
            .with_state(self);

        let mut last_err = None;
        for port in preferred_port..=preferred_port.saturating_add(10) {
            let v4_addr = SocketAddr::from(([127, 0, 0, 1], port));
            match tokio::net::TcpListener::bind(v4_addr).await {
                Ok(v4_listener) => {
                    let app_v4 = app.clone();
                    tokio::spawn(async move {
                        let _ = axum::serve(v4_listener, app_v4).await;
                    });

                    // Best-effort IPv6 loopback listener so `localhost` resolves cleanly on Windows 11 too
                    let v6_addr = SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port));
                    if let Ok(v6_listener) = tokio::net::TcpListener::bind(v6_addr).await {
                        tokio::spawn(async move {
                            let _ = axum::serve(v6_listener, app).await;
                        });
                    }
                    return Ok(port);
                }
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }

        Err(anyhow::anyhow!(
            "Failed to bind Web Dashboard on ports {preferred_port}..={}: {}",
            preferred_port.saturating_add(10),
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown error".to_string())
        ))
    }
}

async fn index_handler() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(DASHBOARD_HTML),
    )
}

fn is_allowed_ws_origin(origin: Option<&str>) -> bool {
    let Some(orig) = origin else {
        // Non-browser local clients may omit Origin
        return true;
    };
    let Ok(parsed) = url::Url::parse(orig) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

async fn ws_handler(
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    State(hub): State<WebHub>,
) -> impl IntoResponse {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if !is_allowed_ws_origin(origin) {
        return (StatusCode::FORBIDDEN, "Forbidden origin").into_response();
    }
    ws.on_upgrade(move |socket| handle_socket(socket, hub))
        .into_response()
}

async fn handle_socket(socket: WebSocket, hub: WebHub) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = hub.tx.subscribe();

    // Send initial state and latest playback snapshot on connect
    let initial_state = ServerEvent::State {
        offset: *hub.offset.read().await,
        settings: hub.settings.read().await.clone(),
        colors: hub.colors.read().await.clone(),
    };
    if let Ok(text) = serde_json::to_string(&initial_state) {
        let _ = sender.send(Message::Text(text.into())).await;
    }
    let initial_playback = hub.last_playback.read().await.clone();
    if let Ok(text) = serde_json::to_string(&ServerEvent::Playback(initial_playback.map(Box::new))) {
        let _ = sender.send(Message::Text(text.into())).await;
    }

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        let Message::Text(text) = msg else {
            if matches!(msg, Message::Close(_)) {
                break;
            }
            continue;
        };

        if let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) {
            match client_msg {
                ClientMessage::SetOffset(val) => {
                    let clamped = val.clamp(-5000, 5000);
                    *hub.offset.write().await = clamped;
                    hub.broadcast_state().await;
                    let _ = hub.cmd_tx.send(WebCommand::SetOffset(clamped));
                }
                ClientMessage::SetSettings(mut settings) => {
                    settings.sanitize();
                    *hub.settings.write().await = settings.clone();
                    hub.broadcast_state().await;
                    let _ = hub.cmd_tx.send(WebCommand::SetSettings(settings));
                }
                ClientMessage::MediaControl(action) => {
                    let _ = hub.cmd_tx.send(WebCommand::MediaControl(action));
                }
            }
        }
    }

    send_task.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ws_origin_blocks_cswsh() {
        assert!(is_allowed_ws_origin(None));
        assert!(is_allowed_ws_origin(Some("http://localhost:3000")));
        assert!(is_allowed_ws_origin(Some("http://127.0.0.1:3000")));
        assert!(!is_allowed_ws_origin(Some("https://evil.example.com")));
        assert!(!is_allowed_ws_origin(Some("http://localhost.evil.com:3000")));
        assert!(!is_allowed_ws_origin(Some("javascript:alert(1)")));
    }
}
