use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
type PipeStream = std::os::unix::net::UnixStream;
#[cfg(windows)]
type PipeStream = std::fs::File;

pub fn encode_frame(opcode: u32, payload: &Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(payload)?;
    let len = u32::try_from(body.len())?;
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

pub fn decode_frame<R: Read>(reader: &mut R) -> Result<(u32, Value)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes(header[0..4].try_into()?);
    let len = u32::from_le_bytes(header[4..8].try_into()?) as usize;
    if len > 1024 * 1024 {
        bail!("IPC frame too large: {len} bytes");
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let val: Value = serde_json::from_slice(&body)?;
    Ok((opcode, val))
}

#[derive(Debug, Clone)]
pub struct RpcActivityPayload {
    pub details: String,
    pub state: String,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub start_timestamp: Option<i64>,
    pub end_timestamp: Option<i64>,
}

pub struct DiscordIpcClient {
    app_id: String,
    stream: Option<PipeStream>,
}

impl DiscordIpcClient {
    pub fn new(app_id: String) -> Self {
        Self {
            app_id,
            stream: None,
        }
    }

    pub fn connect(&mut self) -> Result<()> {
        if self.stream.is_some() {
            return Ok(());
        }

        let mut stream = Self::open_socket()?;

        #[cfg(unix)]
        {
            use std::time::Duration;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        }

        let handshake = json!({
            "v": 1,
            "client_id": self.app_id,
        });
        let frame = encode_frame(OP_HANDSHAKE, &handshake)?;
        stream.write_all(&frame)?;
        let _ = decode_frame(&mut stream)?;

        self.stream = Some(stream);
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.stream = None;
    }

    pub fn set_activity(&mut self, activity: &RpcActivityPayload) -> Result<()> {
        if self.stream.is_none() {
            self.connect()?;
        }

        let nonce = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed).to_string();
        let mut act = json!({
            "type": 2, // LISTENING
            "details": activity.details,
            "state": activity.state,
        });

        let mut assets = serde_json::Map::new();
        if let Some(img) = &activity.large_image
            && !img.is_empty()
        {
            assets.insert("large_image".to_string(), json!(img));
        }
        if let Some(txt) = &activity.large_text
            && !txt.is_empty()
        {
            assets.insert("large_text".to_string(), json!(txt));
        }
        if !assets.is_empty() {
            act["assets"] = Value::Object(assets);
        }

        if let (Some(start), Some(end)) = (activity.start_timestamp, activity.end_timestamp) {
            act["timestamps"] = json!({
                "start": start,
                "end": end,
            });
        }

        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": act,
            },
            "nonce": nonce,
        });

        self.send_frame(&payload)
    }

    pub fn clear_activity(&mut self) -> Result<()> {
        if self.stream.is_none() {
            return Ok(());
        }
        let nonce = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed).to_string();
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": Value::Null,
            },
            "nonce": nonce,
        });
        self.send_frame(&payload)
    }

    fn send_frame(&mut self, payload: &Value) -> Result<()> {
        let frame = encode_frame(OP_FRAME, payload)?;
        let result = if let Some(stream) = self.stream.as_mut() {
            stream
                .write_all(&frame)
                .map_err(anyhow::Error::from)
                .and_then(|_| decode_frame(stream).map(|_| ()))
        } else {
            bail!("Discord IPC not connected")
        };

        if result.is_err() {
            self.stream = None;
        }
        result
    }

    #[cfg(unix)]
    fn open_socket() -> Result<PipeStream> {
        let mut bases: Vec<String> = Vec::new();
        for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim_end_matches('/').to_string();
                if !trimmed.is_empty() && !bases.contains(&trimmed) {
                    bases.push(trimmed.clone());
                    // Flatpak & Snap Discord paths on Linux
                    bases.push(format!("{trimmed}/app/com.discordapp.Discord"));
                    bases.push(format!("{trimmed}/snap.discord"));
                }
            }
        }
        if !bases.iter().any(|b| b == "/tmp") {
            bases.push("/tmp".to_string());
        }

        for base in bases {
            for i in 0..10 {
                let path = format!("{base}/discord-ipc-{i}");
                if let Ok(stream) = std::os::unix::net::UnixStream::connect(&path) {
                    return Ok(stream);
                }
            }
        }
        bail!("Discord desktop app IPC socket not found")
    }

    #[cfg(windows)]
    fn open_socket() -> Result<PipeStream> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(file) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                return Ok(file);
            }
        }
        bail!("Discord desktop app named pipe not found")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_ipc_frame_codec_roundtrip() {
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": 1234, "activity": { "type": 2, "details": "Song" } },
            "nonce": "1"
        });
        let bytes = encode_frame(OP_FRAME, &payload).unwrap();
        assert!(bytes.len() > 8);
        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), OP_FRAME);

        let mut cursor = Cursor::new(bytes);
        let (op, decoded) = decode_frame(&mut cursor).unwrap();
        assert_eq!(op, OP_FRAME);
        assert_eq!(decoded, payload);
    }
}
