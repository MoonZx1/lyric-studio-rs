use crate::types::LyricLine;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::Mutex;

pub struct LyricsCache {
    conn: Mutex<Connection>,
}

impl LyricsCache {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS lyrics_cache (
                cacheKey TEXT PRIMARY KEY,
                data TEXT
            );",
        )?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<Vec<LyricLine>> {
        let conn = self.conn.lock().ok()?;
        let data: Option<String> = conn
            .query_row(
                "SELECT data FROM lyrics_cache WHERE cacheKey = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();

        match data {
            Some(json) if json != "null" => serde_json::from_str(&json).ok(),
            _ => None,
        }
    }

    pub fn set(&self, key: &str, lines: &[LyricLine]) -> Result<()> {
        let json = serde_json::to_string(lines)?;
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        conn.execute(
            "INSERT OR REPLACE INTO lyrics_cache (cacheKey, data) VALUES (?1, ?2)",
            params![key, json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sqlite_cache_roundtrip() {
        let cache = LyricsCache::open_in_memory().unwrap();
        assert!(cache.get("song|artist|180000").is_none());

        let sample = vec![
            LyricLine { time: 1000.0, text: "Hello".into() },
            LyricLine { time: 5000.0, text: "World".into() },
        ];
        cache.set("song|artist|180000", &sample).unwrap();

        let loaded = cache.get("song|artist|180000").unwrap();
        assert_eq!(loaded, sample);
    }
}
