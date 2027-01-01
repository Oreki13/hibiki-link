use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::{IpAddr, TcpListener},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Semaphore, oneshot, watch},
    time::{Instant, sleep_until, timeout},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, accept_async_with_config,
    tungstenite::{
        Message,
        protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
    },
};

use crate::{
    identity::fingerprint,
    pairing::{Battery, Session, Shared, nonce},
};

const LIMIT: usize = 256 * 1024;
pub const HANDSHAKE: Duration = Duration::from_secs(10);
type Socket = WebSocketStream<TlsStream<Io>>;

/// A phone connection: a TCP socket, or a tunnel through the relay.
pub type Io = Box<dyn Stream>;
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// How a phone is connected. USB sockets arrive from ADB reverse on loopback.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Wifi,
    Usb,
    /// From another network, through the relay. Notifications only, no pairing or mirroring.
    Relay,
    /// The per-stream USB video socket, see `usb::video`.
    Video,
}

pub async fn listen(
    socket: TcpListener,
    tls: TlsAcceptor,
    hub: Shared,
    mut stop: oneshot::Receiver<()>,
    transport: Transport,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(socket) else {
        return;
    };
    let slots = Arc::new(Semaphore::new(12));
    loop {
        let accepted = tokio::select! {
            _=&mut stop=>break,
            accepted=listener.accept()=>accepted,
        };
        let Ok((stream, addr)) = accepted else { break };
        let allowed = match addr.ip() {
            IpAddr::V4(ip) if transport == Transport::Wifi => {
                ip.is_private() || (cfg!(test) && ip.is_loopback())
            }
            ip => transport != Transport::Wifi && ip.is_loopback(),
        };
        if !allowed {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let hub = hub.clone();
        let tls = tls.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = match transport {
                Transport::Video => crate::usb::video(stream, tls, hub).await,
                _ => match stream.local_addr() {
                    Ok(local) => {
                        let stream = Box::new(stream);
                        serve(stream, addr.ip(), local.ip(), tls, hub, transport).await
                    }
                    Err(e) => Err(e.into()),
                },
            };
        });
    }
}

/// TLS with the phone's own certificate. The device id is the SHA-256 of that certificate.
pub async fn accept<S: Stream>(stream: S, tls: &TlsAcceptor) -> Result<(TlsStream<S>, String)> {
    let tls = timeout(HANDSHAKE, tls.accept(stream)).await??;
    let peer = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .context("no certificate")?;
    let device = fingerprint(peer);
    Ok((tls, device))
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Request {
    #[serde(rename = "pair.start")]
    Start {
        v: u8,
        device_id: String,
        token: String,
        name: String,
    },
    #[serde(rename = "pair.confirm")]
    Confirm {
        v: u8,
        request_id: String,
        approve: bool,
    },
    #[serde(rename = "hello")]
    Hello { v: u8, device_id: String },
}

async fn send(ws: &mut Socket, msg: Value) -> Result<()> {
    timeout(HANDSHAKE, ws.send(Message::text(msg.to_string()))).await??;
    Ok(())
}

async fn read(ws: &mut Socket) -> Result<Request> {
    loop {
        match ws.next().await.context("closed")?? {
            Message::Text(data) => return Ok(serde_json::from_str(&data)?),
            Message::Ping(_) | Message::Pong(_) => ws.flush().await?,
            _ => bail!("closed"),
        }
    }
}

pub async fn serve(
    stream: Io,
    ip: IpAddr,
    local_ip: IpAddr,
    tls: TlsAcceptor,
    hub: Shared,
    transport: Transport,
) -> Result<()> {
    #[cfg(test)]
    let local_ip = std::env::var("HIBIKI_TEST_ICE_IP")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(local_ip);
    let (tls, device) = accept(stream, &tls).await?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(LIMIT))
        .max_frame_size(Some(LIMIT));
    let mut ws = timeout(HANDSHAKE, accept_async_with_config(tls, Some(config))).await??;
    let first = timeout(HANDSHAKE, read(&mut ws)).await??;
    match first {
        Request::Start {
            v: 1,
            device_id,
            token,
            name,
        } if device_id == device && transport != Transport::Relay => {
            ensure!(
                !name.trim().is_empty() && name.len() <= 96 && !name.chars().any(char::is_control)
            );
            let claim = hub.lock().unwrap().claim(&token, name);
            let Ok((id, code, deadline, mut desktop)) = claim else {
                return send(&mut ws, json!({"v":1,"type":"error","code":"invalid_qr"})).await;
            };
            if confirm(&mut ws, &id, code, deadline, &mut desktop)
                .await
                .and_then(|()| hub.lock().unwrap().finish(&id, &device))
                .is_err()
            {
                {
                    let mut state = hub.lock().unwrap();
                    if state.pending.as_ref().is_some_and(|p| p.id == id) {
                        state.cancel();
                        state.message =
                            "Pairing tidak selesai. Buat QR baru lalu coba lagi.".into();
                        state.changed();
                    }
                }
                return send(&mut ws, json!({"v":1,"type":"error","code":"cancelled"})).await;
            }
            send(&mut ws, json!({"v":1,"type":"pair.ok","request_id":id})).await?;
            ensure!(matches!(timeout(HANDSHAKE,read(&mut ws)).await??,
                Request::Hello{v:1,device_id} if device_id==device));
        }
        Request::Hello { v: 1, device_id } if device_id == device => {}
        _ => bail!("unexpected handshake"),
    };
    let id = nonce();
    let (tx, mut stop) = oneshot::channel();
    let (signals, incoming) = tokio::sync::mpsc::channel(64);
    let accepted = hub.lock().unwrap().connect(Session {
        device: device.clone(),
        id: id.clone(),
        ip,
        transport,
        _stop: tx,
        capabilities: Value::Null,
        battery: None,
        mirror: crate::mirror::Mirror::new(signals, local_ip, transport == Transport::Usb),
    });
    if !accepted {
        return send(&mut ws, json!({"v":1,"type":"error","code":"unpaired"})).await;
    }
    let result = session(&mut ws, &hub, &id, &device, transport, &mut stop, incoming).await;
    // Disconnect, revoke and a newer session remove this one first, and the phone then stays
    // away. Otherwise the session failed, and the code tells the phone to reconnect.
    let failed = hub.lock().unwrap().disconnect(&device, &id);
    let frame = failed.then(|| CloseFrame {
        code: CloseCode::Error,
        reason: "".into(),
    });
    let _ = timeout(Duration::from_secs(2), ws.close(frame)).await;
    result
}

async fn confirm(
    ws: &mut Socket,
    id: &str,
    code: String,
    deadline: Instant,
    desktop: &mut watch::Receiver<bool>,
) -> Result<()> {
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Hibiki Link".into());
    send(
        ws,
        json!({"v":1,"type":"pair.code","request_id":id,"code":code,"name":name}),
    )
    .await?;
    let mut phone_ok = false;
    while !phone_ok || !*desktop.borrow() {
        tokio::select! {
            _ = sleep_until(deadline) => bail!("expired"),
            changed = desktop.changed() => changed?,
            msg = read(ws) => {
                ensure!(!phone_ok && matches!(msg?,
                    Request::Confirm{v:1,request_id,approve:true} if request_id==id));
                phone_ok = true;
            }
        }
    }
    Ok(())
}

async fn session(
    ws: &mut Socket,
    hub: &Shared,
    id: &str,
    device: &str,
    transport: Transport,
    stop: &mut oneshot::Receiver<()>,
    mut incoming: tokio::sync::mpsc::Receiver<Value>,
) -> Result<()> {
    // Media does not pass through the relay.
    let mirror = transport != Transport::Relay;
    let mut ready = json!({"v":1,"type":"session.ready","session_id":id,"transport":transport,"mirror":mirror,"battery":true});
    // Null makes the phone forget a relay that is no longer used. Without a saved code the field
    // stays out, and the phone keeps what it has.
    if let Ok(relay) = hub.lock().unwrap().relay_access(device) {
        ready["relay"] = relay;
    }
    send(ws, ready).await?;
    let resume = {
        let state = hub.lock().unwrap();
        ensure!(state.sessions.get(device).is_some_and(|s| s.id == id));
        state.inboxes[device].cursor("session.resume", id)
    };
    send(ws, resume).await?;
    let mut missed = 0;
    loop {
        let next = tokio::select! {
            _ = &mut *stop => break,
            Some(mut signal) = incoming.recv() => {
                signal["v"] = json!(1);
                signal["session_id"] = json!(id);
                send(ws, signal).await?;
                continue;
            }
            frame = timeout(Duration::from_secs(30),ws.next()) => frame,
        };
        match next {
            Err(_) if missed < 3 => {
                missed += 1;
                timeout(HANDSHAKE, ws.send(Message::Ping(Default::default()))).await??;
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {
                missed = 0;
                timeout(HANDSHAKE, ws.flush()).await??;
            }
            Ok(Some(Ok(Message::Text(data)))) => {
                missed = 0;
                let frame: Value = serde_json::from_str(&data)?;
                let reply = {
                    let mut state = hub.lock().unwrap();
                    let active = state
                        .sessions
                        .get_mut(device)
                        .filter(|s| s.id == id)
                        .context("session has ended")?;
                    if frame["type"] == "pair.revoke" {
                        ensure!(frame["v"] == 1 && frame["session_id"] == id);
                        state.revoke(device)?;
                        break;
                    }
                    let kind = frame["type"].as_str().unwrap_or_default();
                    if kind == "session.battery" {
                        if frame["v"] == 1
                            && frame["session_id"] == id
                            && let Ok(battery) = serde_json::from_value::<Battery>(frame)
                            && battery.level <= 100
                            && active.battery.as_ref() != Some(&battery)
                        {
                            active.battery = Some(battery);
                            state.changed();
                        }
                        continue;
                    }
                    if kind.starts_with("mirror.")
                        || kind.starts_with("rtc.")
                        || kind.starts_with("control.")
                        || kind == "error"
                    {
                        if frame["v"] == 1 && frame["session_id"] == id {
                            if kind == "mirror.capabilities" {
                                active.capabilities = frame;
                                // Keep the interactive MediaProjection fixture available on emulators.
                                #[cfg(test)]
                                if std::env::var_os("HIBIKI_TEST_ADB").is_none() {
                                    active.capabilities["adb"] = Value::Bool(false);
                                }
                                state.changed();
                            } else {
                                active.mirror.receive(frame);
                            }
                        }
                        continue;
                    }
                    state
                        .inboxes
                        .get_mut(device)
                        .context("missing inbox")?
                        .receive(id, serde_json::from_value(frame)?)?
                };
                if let Some(reply) = reply {
                    send(ws, reply).await?;
                }
            }
            _ => break,
        }
    }
    Ok(())
}
