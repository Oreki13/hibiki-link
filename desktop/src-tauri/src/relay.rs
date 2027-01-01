//! Reaches phones on other networks (doc 04 · Jalur relay). The PC keeps one outgoing WebSocket
//! to the user's relay. For every phone that calls, it opens a second one and runs the same mTLS
//! session as Wi-Fi and USB inside it, so the relay only carries encrypted bytes.

use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream},
    net::TcpStream,
    sync::{Semaphore, watch},
    time::{Instant, interval, sleep, timeout},
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, pki_types::ServerName},
};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, http::Uri, protocol::WebSocketConfig},
};

use crate::{
    identity::provider,
    pairing::Shared,
    server::{self, HANDSHAKE, Io, Transport},
};

const PING: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(90);
const FAREWELL: Duration = Duration::from_secs(2);
const CHUNK: usize = 16 * 1024;
const MESSAGE: usize = 64 * 1024;

type Socket = WebSocketStream<Io>;

/// The user's relay and the random codes that replace an account on it. A new address gets new
/// codes, so the previous relay cannot use the old ones.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Relay {
    pub url: String,
    /// Proves to the relay that this PC owns the room.
    secret: String,
    /// One code per paired phone, which lets only that phone call this room.
    pub dials: BTreeMap<String, String>,
}

fn code() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

fn hash(code: &str) -> String {
    hex::encode(Sha256::digest(hex::decode(code).unwrap_or_default()))
}

/// Accepts what a tunnel provider prints, with or without `https://`.
fn address(input: &str) -> Result<String> {
    const INVALID: &str = "Alamat relay tidak valid. Contoh: wss://relay.contoh.com";
    let input = input.trim();
    let (scheme, rest) = input.split_once("://").unwrap_or(("wss", input));
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "https" => "wss".to_owned(),
        other => other.to_owned(),
    };
    let url = format!("{scheme}://{}", rest.trim_end_matches('/'));
    let uri: Uri = url.parse().ok().context(INVALID)?;
    // Without TLS the codes would cross the network readable. Emulator tests have no certificate.
    let secure = uri.scheme_str() == Some("wss")
        || (cfg!(debug_assertions) && uri.scheme_str() == Some("ws"));
    ensure!(
        secure
            && url.len() <= 200
            && uri.query().is_none()
            && uri.authority().is_some_and(|a| reachable(a.as_str())),
        INVALID
    );
    Ok(url)
}

/// The phone's HTTP library refuses more than `Uri` does, for example port 87870.
fn reachable(authority: &str) -> bool {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority, None),
    };
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let host = match host.strip_prefix('[').and_then(|ip| ip.strip_suffix(']')) {
        Some(ip) => ip.parse::<std::net::Ipv6Addr>().is_ok(),
        None => host.split('.').all(label),
    };
    host && port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0))
}

impl Relay {
    pub fn new(input: &str) -> Result<Self> {
        Ok(Self {
            url: address(input)?,
            secret: code(),
            dials: BTreeMap::new(),
        })
    }

    pub fn add(&mut self, device: &str) {
        self.dials.entry(device.into()).or_insert_with(code);
    }

    /// What this phone needs to call. It travels inside the authenticated session.
    pub fn access(&self, device: &str) -> Option<Value> {
        let dial = self.dials.get(device)?;
        Some(json!({"url":self.url,"room":hash(&self.secret),"dial":dial}))
    }

    fn listen(&self) -> Message {
        let dials: Vec<_> = self.dials.values().map(|dial| hash(dial)).collect();
        let hello = json!({"v":1,"type":"listen","secret":self.secret,"dials":dials});
        Message::text(hello.to_string())
    }
}

pub fn start(hub: &Shared) {
    tauri::async_runtime::spawn(run(hub.clone()));
}

fn report(hub: &Shared, status: &str) {
    let mut hub = hub.lock().unwrap();
    if hub.relay_status != status {
        hub.relay_status = status.into();
        hub.changed();
    }
}

pub async fn run(hub: Shared) {
    let mut config = hub.lock().unwrap().relay.subscribe();
    let slots = Arc::new(Semaphore::new(12));
    let mut attempt = 0;
    loop {
        let Some(relay) = config.borrow_and_update().clone() else {
            report(&hub, "");
            attempt = 0;
            if config.changed().await.is_err() {
                return;
            }
            continue;
        };
        if attempt == 0 {
            report(&hub, "Menghubungi relay…");
        }
        let mut listening = false;
        let result = listen(&hub, &relay, &mut config, &slots, &mut listening).await;
        if listening {
            attempt = 0;
        }
        if result.is_ok() {
            continue;
        }
        report(
            &hub,
            "Relay tidak terjangkau. Mencoba lagi… Periksa alamat, server relay, dan internet PC.",
        );
        let delay = Duration::from_secs(1 << attempt.min(5)).min(PING);
        attempt += 1;
        tokio::select! {
            _ = sleep(delay) => {}
            changed = config.changed() => {
                if changed.is_err() {
                    return;
                }
                attempt = 0;
            }
        }
    }
}

/// Holds the room open. Returns without an error once the user chose another relay.
async fn listen(
    hub: &Shared,
    relay: &Relay,
    config: &mut watch::Receiver<Option<Relay>>,
    slots: &Arc<Semaphore>,
    listening: &mut bool,
) -> Result<()> {
    let mut ws = connect(&relay.url).await?;
    timeout(HANDSHAKE, ws.send(relay.listen())).await??;
    let mut ping = interval(PING);
    let mut heard = Instant::now();
    loop {
        let message = tokio::select! {
            changed = config.changed() => {
                changed?;
                let next = config.borrow_and_update().clone();
                match next {
                    // Only the list of phones changed.
                    Some(next) if next.url == relay.url && next.secret == relay.secret => {
                        timeout(HANDSHAKE, ws.send(next.listen())).await??;
                        continue;
                    }
                    _ => {
                        let _ = timeout(HANDSHAKE, ws.close(None)).await;
                        return Ok(());
                    }
                }
            }
            _ = ping.tick() => {
                ensure!(heard.elapsed() < SILENCE, "relay stopped answering");
                timeout(HANDSHAKE, ws.send(Message::Ping(Default::default()))).await??;
                continue;
            }
            message = ws.next() => message.context("closed")??,
        };
        heard = Instant::now();
        match message {
            Message::Text(data) => {
                let frame: Value = serde_json::from_str(&data)?;
                match frame["type"].as_str() {
                    Some("listening") => {
                        *listening = true;
                        report(hub, "Terhubung ke relay.");
                    }
                    Some("dial") => {
                        let ticket = frame["ticket"].as_str().context("no ticket")?.to_owned();
                        // A relay that sends too many calls only loses the extra ones.
                        if let Ok(slot) = slots.clone().try_acquire_owned() {
                            let (hub, url) = (hub.clone(), relay.url.clone());
                            tokio::spawn(async move {
                                let _slot = slot;
                                let _ = answer(hub, &url, &ticket).await;
                            });
                        }
                    }
                    _ => bail!("unexpected message"),
                }
            }
            Message::Ping(_) | Message::Pong(_) => {}
            _ => bail!("closed"),
        }
    }
}

async fn connect(url: &str) -> Result<Socket> {
    let uri: Uri = url.parse()?;
    let secure = uri.scheme_str() == Some("wss");
    let host = uri.host().context("no host")?.trim_matches(['[', ']']);
    // The emulator's name for this PC, see mobile/README.md.
    #[cfg(test)]
    let host = if host == "10.0.2.2" {
        "127.0.0.1"
    } else {
        host
    };
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    timeout(HANDSHAKE, async {
        let tcp = TcpStream::connect((host, port)).await?;
        tcp.set_nodelay(true)?;
        let stream: Io = if secure {
            let name = ServerName::try_from(host.to_owned())?;
            Box::new(connector()?.connect(name, tcp).await?)
        } else {
            Box::new(tcp)
        };
        let config = WebSocketConfig::default()
            .max_message_size(Some(MESSAGE))
            .max_frame_size(Some(MESSAGE));
        Ok(client_async_with_config(&uri, stream, Some(config))
            .await?
            .0)
    })
    .await?
}

/// Unlike the pinned phone connection, the relay has an ordinary public certificate.
fn connector() -> Result<TlsConnector> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config.clone().into());
    }
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(CONFIG.get_or_init(|| Arc::new(config)).clone().into())
}

/// One phone: its bytes go to the session server as if they came from a socket.
async fn answer(hub: Shared, url: &str, ticket: &str) -> Result<()> {
    let mut ws = connect(url).await?;
    let accept = json!({"v":1,"type":"accept","ticket":ticket});
    timeout(HANDSHAKE, ws.send(Message::text(accept.to_string()))).await??;
    // The phone reaches the tunnel through its own loopback, like the cable.
    let tls = hub
        .lock()
        .unwrap()
        .identity
        .server(Ipv4Addr::LOCALHOST.to_string())?
        .0;
    let (near, far) = tokio::io::duplex(MESSAGE);
    let ip = Ipv4Addr::UNSPECIFIED.into();
    let session = server::serve(Box::new(far), ip, ip, tls, hub, Transport::Relay);
    // The pump ends once the session has closed its end and the last bytes are sent.
    let (_, pumped) = tokio::join!(session, pump(ws, near));
    pumped
}

async fn pump(ws: Socket, stream: DuplexStream) -> Result<()> {
    let (mut sink, mut source) = ws.split();
    let (mut reader, mut writer) = tokio::io::split(stream);
    let up = async {
        let mut buffer = vec![0; CHUNK];
        loop {
            let size = reader.read(&mut buffer).await?;
            if size == 0 {
                break;
            }
            let bytes = Message::binary(buffer[..size].to_vec());
            timeout(PING, sink.send(bytes)).await??;
        }
        timeout(HANDSHAKE, sink.close()).await??;
        Ok(())
    };
    let down = async {
        loop {
            match source.next().await.context("closed")?? {
                // Once the session has ended, keep reading without it. Closing a socket with
                // unread data resets it, and the phone then loses the session's last bytes.
                Message::Binary(bytes) => drop(writer.write_all(&bytes).await),
                Message::Ping(_) | Message::Pong(_) => {}
                _ => return Ok(()),
            }
        }
    };
    tokio::pin!(down);
    tokio::select! {
        result = up => {
            let _ = timeout(FAREWELL, down).await;
            result
        }
        result = &mut down => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_need_tls_and_no_extras() {
        for (input, url) in [
            ("relay.contoh.com", "wss://relay.contoh.com"),
            (
                " https://a.trycloudflare.com/ ",
                "wss://a.trycloudflare.com",
            ),
            (
                "wss://relay.contoh.com:8443/hibiki",
                "wss://relay.contoh.com:8443/hibiki",
            ),
            ("HTTPS://relay.contoh.com", "wss://relay.contoh.com"),
            ("wss://[2001:db8::1]:8443", "wss://[2001:db8::1]:8443"),
        ] {
            assert_eq!(address(input).unwrap(), url);
        }
        for input in [
            "",
            "http://relay.contoh.com",
            "wss://",
            "wss://user@relay.contoh.com",
            "relay.contoh.com?a=b",
            "dua kata",
            "relay.contoh.com:87870",
            "relay.contoh.com:0",
            "relay.contoh.com:abc",
            "relay.contoh.com:",
            "relay..contoh.com",
            &format!("{}.com", "a".repeat(64)),
        ] {
            assert!(address(input).is_err(), "{input}");
        }
    }
}
