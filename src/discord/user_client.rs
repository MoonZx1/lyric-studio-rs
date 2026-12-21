use crate::config::USER_AGENT;
use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug)]
pub enum UserDiscordError {
    RateLimited(u64),
    Other(String),
}

#[derive(Debug, Clone)]
pub struct GatewayActivity {
    pub application_id: String,
    pub name: String,
    pub details: String,
    pub state: String,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ExternalAssetItem {
    external_asset_path: Option<String>,
}

#[derive(Clone)]
pub struct DiscordUserClient {
    http: Client,
    token: String,
    app_id: String,
    asset_cache: Arc<RwLock<HashMap<String, String>>>,
    presence_tx: mpsc::UnboundedSender<Option<GatewayActivity>>,
    gateway_ready: Arc<AtomicBool>,
}

impl DiscordUserClient {
    pub fn start(http: Client, token: String, app_id: String) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let ready = Arc::new(AtomicBool::new(false));

        let gw_token = token.clone();
        let gw_ready = Arc::clone(&ready);
        tokio::spawn(async move {
            gateway_loop(gw_token, rx, gw_ready).await;
        });

        Self {
            http,
            token,
            app_id,
            asset_cache: Arc::new(RwLock::new(HashMap::new())),
            presence_tx: tx,
            gateway_ready: ready,
        }
    }

    pub fn is_gateway_ready(&self) -> bool {
        self.gateway_ready.load(Ordering::Relaxed)
    }

    pub async fn set_custom_status(&self, text: Option<&str>) -> Result<(), UserDiscordError> {
        let body = match text {
            Some(t) => json!({ "custom_status": { "text": t } }),
            None => json!({ "custom_status": Value::Null }),
        };

        let resp = self
            .http
            .patch("https://discord.com/api/v9/users/@me/settings")
            .header("Authorization", &self.token)
            .header("User-Agent", USER_AGENT)
            .json(&body)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .map_err(|e| UserDiscordError::Other(e.to_string()))?;

        let status = resp.status();
        if status.as_u16() == 429 {
            let retry_after = resp
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("retry_after").and_then(|r| r.as_f64()))
                .map(|s| s.ceil().max(15.0) as u64)
                .unwrap_or(60);
            return Err(UserDiscordError::RateLimited(retry_after));
        }

        if !status.is_success() {
            return Err(UserDiscordError::Other(format!("HTTP {}", status.as_u16())));
        }
        Ok(())
    }

    pub async fn resolve_external_asset(&self, url: &str) -> Option<String> {
        if url.is_empty() {
            return None;
        }
        if let Some(cached) = self.asset_cache.read().await.get(url) {
            return Some(cached.clone());
        }

        let endpoint = format!(
            "https://discord.com/api/v9/applications/{}/external-assets",
            self.app_id
        );
        let resp = self
            .http
            .post(endpoint)
            .header("Authorization", &self.token)
            .header("User-Agent", USER_AGENT)
            .json(&json!({ "urls": [url] }))
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let items: Vec<ExternalAssetItem> = resp.json().await.ok()?;
        let raw_path = items.into_iter().next()?.external_asset_path?;
        let normalized = if raw_path.starts_with("mp:") {
            raw_path
        } else {
            format!("mp:{raw_path}")
        };

        self.asset_cache
            .write()
            .await
            .insert(url.to_string(), normalized.clone());
        Some(normalized)
    }

    pub fn set_presence(&self, activity: Option<GatewayActivity>) {
        let _ = self.presence_tx.send(activity);
    }
}

fn build_presence_payload(activity: &Option<GatewayActivity>) -> Value {
    let activities = match activity {
        Some(act) => {
            let mut obj = json!({
                "application_id": act.application_id,
                "type": 2, // LISTENING
                "name": act.name,
                "details": act.details,
                "state": act.state,
            });
            let mut assets = serde_json::Map::new();
            if let Some(img) = &act.large_image
                && !img.is_empty()
            {
                assets.insert("large_image".to_string(), json!(img));
            }
            if let Some(txt) = &act.large_text
                && !txt.is_empty()
            {
                assets.insert("large_text".to_string(), json!(txt));
            }
            if !assets.is_empty() {
                obj["assets"] = Value::Object(assets);
            }
            if let (Some(start), Some(end)) = (act.start_ms, act.end_ms) {
                obj["timestamps"] = json!({ "start": start, "end": end });
            }
            vec![obj]
        }
        None => Vec::new(),
    };

    json!({
        "op": 3,
        "d": {
            "since": Value::Null,
            "activities": activities,
            "status": "online",
            "afk": false
        }
    })
}

async fn gateway_loop(
    token: String,
    mut rx: mpsc::UnboundedReceiver<Option<GatewayActivity>>,
    ready_flag: Arc<AtomicBool>,
) {
    let mut latest_activity: Option<GatewayActivity> = None;
    let mut backoff_secs = 2u64;

    loop {
        ready_flag.store(false, Ordering::Relaxed);
        let connect_res = connect_async("wss://gateway.discord.gg/?v=9&encoding=json").await;

        let Ok((ws_stream, _)) = connect_res else {
            tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
            backoff_secs = (backoff_secs * 2).min(60);
            continue;
        };

        backoff_secs = 2;
        let (mut write, mut read) = ws_stream.split();
        let mut seq: Option<u64> = None;
        let mut heartbeat_interval = tokio::time::interval(Duration::from_secs(41));
        let mut identified = false;

        loop {
            tokio::select! {
                _ = heartbeat_interval.tick(), if identified => {
                    let hb = json!({ "op": 1, "d": seq });
                    if write.send(Message::Text(hb.to_string().into())).await.is_err() {
                        break;
                    }
                }
                maybe_act = rx.recv() => {
                    match maybe_act {
                        Some(act) => {
                            latest_activity = act;
                            if identified {
                                let payload = build_presence_payload(&latest_activity);
                                if write.send(Message::Text(payload.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        None => return,
                    }
                }
                maybe_msg = read.next() => {
                    let Some(Ok(msg)) = maybe_msg else {
                        break;
                    };
                    let Message::Text(text) = msg else {
                        if matches!(msg, Message::Close(_)) {
                            break;
                        }
                        continue;
                    };
                    let Ok(val) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    if let Some(s) = val.get("s").and_then(|v| v.as_u64()) {
                        seq = Some(s);
                    }
                    let op = val.get("op").and_then(|v| v.as_u64()).unwrap_or(99);
                    match op {
                        10 => {
                            // Hello -> set heartbeat interval & Identify
                            let interval_ms = val
                                .get("d")
                                .and_then(|d| d.get("heartbeat_interval"))
                                .and_then(|i| i.as_u64())
                                .unwrap_or(41_250);
                            heartbeat_interval = tokio::time::interval(Duration::from_millis(interval_ms));
                            heartbeat_interval.tick().await; // consume immediate tick

                            let identify = json!({
                                "op": 2,
                                "d": {
                                    "token": token,
                                    "capabilities": 16381,
                                    "properties": {
                                        "os": std::env::consts::OS,
                                        "browser": "Discord Client",
                                        "device": ""
                                    },
                                    "presence": {
                                        "status": "online",
                                        "since": 0,
                                        "activities": [],
                                        "afk": false
                                    }
                                }
                            });
                            if write.send(Message::Text(identify.to_string().into())).await.is_err() {
                                break;
                            }
                            identified = true;
                        }
                        0 => {
                            if val.get("t").and_then(|t| t.as_str()) == Some("READY") {
                                ready_flag.store(true, Ordering::Relaxed);
                                if latest_activity.is_some() {
                                    let payload = build_presence_payload(&latest_activity);
                                    let _ = write.send(Message::Text(payload.to_string().into())).await;
                                }
                            }
                        }
                        1 => {
                            // Immediate heartbeat request
                            let hb = json!({ "op": 1, "d": seq });
                            if write.send(Message::Text(hb.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        7 | 9 => {
                            // Reconnect / Invalid Session
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }

        ready_flag.store(false, Ordering::Relaxed);
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}
