//! Asking a running Java server for its player count: the Server List Ping protocol,
//! the same thing the multiplayer screen does.

use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::motd::{component_codes, component_text, strip_codes};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Ping {
    pub online: u32,
    pub max: u32,
    /// Some servers list who's on (vanilla shows up to 12).
    pub names: Vec<String>,
    /// The description as plain text, without `§` codes.
    pub motd: String,
    pub version: String,
    /// The description with its `§` colour and style codes (chat components turned
    /// into codes), as the multiplayer list shows it.
    pub motd_codes: String,
    /// The server icon, a `data:image/png;base64,…` URL.
    pub favicon: Option<String>,
    /// Round trip of a ping packet (or of the status request, if it doesn't answer one).
    pub latency_ms: u32,
}

fn write_varint(buf: &mut Vec<u8>, mut value: i32) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value = ((value as u32) >> 7) as i32;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

async fn read_varint(stream: &mut TcpStream) -> Result<i32> {
    let mut value = 0i32;
    for i in 0..5 {
        let byte = stream
            .read_u8()
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        value |= ((byte & 0x7F) as i32) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(Error::Other("bad varint".into()))
}

fn packet(id: i32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    write_varint(&mut inner, id);
    inner.extend_from_slice(body);
    let mut out = Vec::new();
    write_varint(&mut out, inner.len() as i32);
    out.extend(inner);
    out
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    version: Option<StatusVersion>,
    #[serde(default)]
    players: Option<StatusPlayers>,
    #[serde(default)]
    description: Option<serde_json::Value>,
    #[serde(default)]
    favicon: Option<String>,
}

#[derive(Deserialize)]
struct StatusVersion {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct StatusPlayers {
    #[serde(default)]
    online: u32,
    #[serde(default)]
    max: u32,
    #[serde(default)]
    sample: Vec<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    #[serde(default)]
    name: String,
}

/// Pings a Java Edition server at `host:port`.
pub async fn ping(host: &str, port: u16) -> Result<Ping> {
    let run = async {
        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        let mut handshake = Vec::new();
        write_varint(&mut handshake, 767); // any recent protocol works for status
        write_varint(&mut handshake, host.len() as i32);
        handshake.extend_from_slice(host.as_bytes());
        handshake.extend_from_slice(&port.to_be_bytes());
        write_varint(&mut handshake, 1); // next state: status
        stream
            .write_all(&packet(0, &handshake))
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        stream
            .write_all(&packet(0, &[]))
            .await
            .map_err(|e| Error::Other(e.to_string()))?;

        let asked = std::time::Instant::now();
        let _length = read_varint(&mut stream).await?;
        let _id = read_varint(&mut stream).await?;
        let len = read_varint(&mut stream).await?;
        if !(0..=1 << 20).contains(&len) {
            return Err(Error::Other("status too large".into()));
        }
        let mut json = vec![0u8; len as usize];
        stream
            .read_exact(&mut json)
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        let status_ms = asked.elapsed().as_millis();
        let status: Status =
            serde_json::from_slice(&json).map_err(|e| Error::Other(e.to_string()))?;
        // The ping packet: what the multiplayer list measures. Some servers close the
        // connection instead; then the status request's time stands in.
        let latency = tokio::time::timeout(Duration::from_millis(1500), async {
            let sent = std::time::Instant::now();
            stream
                .write_all(&packet(1, &42i64.to_be_bytes()))
                .await
                .ok()?;
            let _length = read_varint(&mut stream).await.ok()?;
            let id = read_varint(&mut stream).await.ok()?;
            let mut payload = [0u8; 8];
            stream.read_exact(&mut payload).await.ok()?;
            (id == 1).then(|| sent.elapsed().as_millis())
        })
        .await
        .ok()
        .flatten()
        .unwrap_or(status_ms);
        let players = status.players.unwrap_or(StatusPlayers {
            online: 0,
            max: 0,
            sample: Vec::new(),
        });
        Ok(Ping {
            online: players.online,
            max: players.max,
            names: players
                .sample
                .into_iter()
                .map(|s| s.name)
                .filter(|n| !n.is_empty())
                .collect(),
            motd: status
                .description
                .as_ref()
                .map(|d| strip_codes(&component_text(d)))
                .unwrap_or_default(),
            motd_codes: status
                .description
                .as_ref()
                .map(component_codes)
                .unwrap_or_default(),
            version: status.version.map(|v| v.name).unwrap_or_default(),
            favicon: status
                .favicon
                .filter(|f| f.starts_with("data:image/") && f.len() < 512 * 1024),
            latency_ms: u32::try_from(latency).unwrap_or(u32::MAX),
        })
    };
    tokio::time::timeout(Duration::from_secs(3), run)
        .await
        .map_err(|_| Error::Other("no answer".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_encode() {
        let mut buf = Vec::new();
        write_varint(&mut buf, 300);
        assert_eq!(buf, [0xAC, 0x02]);
        buf.clear();
        write_varint(&mut buf, -1);
        assert_eq!(buf, [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    }
}
