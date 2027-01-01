//! Joins a phone and a PC that both dial out (doc 04 · Jalur relay). It forwards binary frames
//! unchanged. Those carry the mTLS session between the two, so the relay sees no content.
//!
//! Rooms live in memory only. After a restart every PC opens its room again.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream, accept_async_with_config,
    tungstenite::{
        Message,
        protocol::{CloseFrame, WebSocketConfig},
    },
};

/// Close codes the phone and the PC act on.
pub mod code {
    /// The phone's code is not on the PC's list.
    pub const REFUSED: u16 = 4403;
    /// No PC is waiting in this room.
    pub const OFFLINE: u16 = 4404;
    /// The PC did not answer in time.
    pub const TIMEOUT: u16 = 4408;
    /// A newer connection of the same PC took over the room.
    pub const REPLACED: u16 = 4409;
    /// A limit of this relay is reached.
    pub const BUSY: u16 = 4429;
}

const CONNECTIONS: usize = 512;
const ROOMS: usize = 64;
const DIALS: usize = 64;
const WAITING: usize = 4;
const MESSAGE: usize = 64 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(10);
/// How long a phone waits for the PC. Shorter than the 10 seconds after which the phone gives up
/// by itself, so it still learns the reason.
const ANSWER: Duration = Duration::from_secs(7);
/// The PC pings its control socket every 30 seconds.
const SILENCE: Duration = Duration::from_secs(100);
/// Phone and PC ping each other inside the tunnel, which moves bytes both ways.
const IDLE: Duration = Duration::from_secs(300);

type Socket = WebSocketStream<TcpStream>;
/// A socket and its place among `CONNECTIONS`.
type Guest = (Socket, OwnedSemaphorePermit);

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Hello {
    #[serde(rename = "listen")]
    Listen {
        v: u8,
        secret: String,
        dials: HashSet<String>,
    },
    #[serde(rename = "dial")]
    Dial { v: u8, room: String, dial: String },
    #[serde(rename = "accept")]
    Accept { v: u8, ticket: String },
}

struct Room {
    owner: u64,
    // SHA-256 of each phone's code. The codes themselves never reach the relay in advance.
    dials: HashSet<String>,
    tickets: mpsc::Sender<String>,
}

struct Ticket {
    room: String,
    answer: oneshot::Sender<Guest>,
}

#[derive(Default)]
struct State {
    owners: u64,
    rooms: HashMap<String, Room>,
    tickets: HashMap<String, Ticket>,
}

type Shared = Arc<Mutex<State>>;

/// SHA-256 of a hex code, in hex. A room is the hash of the PC's secret.
pub fn hash(code: &str) -> Result<String> {
    let bytes = hex::decode(code)?;
    ensure!(bytes.len() == 32, "expected 32 bytes");
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub async fn serve(listener: TcpListener) {
    let state = Shared::default();
    let slots = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // Out of file handles, for example. Do not spin until some are free again.
            sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let state = state.clone();
        tokio::spawn(async move {
            let _ = connection(stream, permit, state).await;
        });
    }
}

async fn connection(stream: TcpStream, permit: OwnedSemaphorePermit, state: Shared) -> Result<()> {
    stream.set_nodelay(true)?;
    let config = WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .max_message_size(Some(MESSAGE))
        .max_frame_size(Some(MESSAGE));
    let (mut ws, hello) = timeout(HANDSHAKE, async {
        let mut ws = accept_async_with_config(stream, Some(config)).await?;
        let hello = read(&mut ws).await?;
        anyhow::Ok((ws, hello))
    })
    .await??;
    match hello {
        Hello::Listen {
            v: 1,
            secret,
            dials,
        } => {
            let room = hash(&secret)?;
            let Some((owner, tickets)) = open(&state, &room, dials) else {
                return close(&mut ws, code::BUSY).await;
            };
            let result = host(&mut ws, &state, &room, owner, tickets).await;
            let mut state = state.lock().unwrap();
            if state.rooms.get(&room).is_some_and(|r| r.owner == owner) {
                state.rooms.remove(&room);
            }
            result
        }
        Hello::Dial { v: 1, room, dial } => {
            let (ticket, answer) = match knock(&state, &room, &hash(&dial)?) {
                Ok(waiting) => waiting,
                Err(code) => return close(&mut ws, code).await,
            };
            let answer = timeout(ANSWER, answer).await;
            state.lock().unwrap().tickets.remove(&ticket);
            match answer {
                Ok(Ok(desktop)) => {
                    splice((ws, permit), desktop).await;
                    Ok(())
                }
                _ => close(&mut ws, code::TIMEOUT).await,
            }
        }
        Hello::Accept { v: 1, ticket } => {
            let waiting = state.lock().unwrap().tickets.remove(&ticket);
            match waiting {
                // The phone's task takes over this socket.
                Some(waiting) => {
                    let _ = waiting.answer.send((ws, permit));
                    Ok(())
                }
                None => close(&mut ws, code::TIMEOUT).await,
            }
        }
        _ => bail!("unsupported version"),
    }
}

async fn read(ws: &mut Socket) -> Result<Hello> {
    loop {
        match ws.next().await.context("closed")?? {
            Message::Text(data) => return Ok(serde_json::from_str(&data)?),
            Message::Ping(_) | Message::Pong(_) => {}
            _ => bail!("unexpected message"),
        }
    }
}

async fn send(ws: &mut Socket, message: Value) -> Result<()> {
    timeout(HANDSHAKE, ws.send(Message::text(message.to_string()))).await??;
    Ok(())
}

async fn close(ws: &mut Socket, code: u16) -> Result<()> {
    let frame = CloseFrame {
        code: code.into(),
        reason: "".into(),
    };
    timeout(HANDSHAKE, async {
        ws.close(Some(frame)).await?;
        // Wait for the answer, so the code arrives before the connection is reset.
        while ws.next().await.is_some_and(|message| message.is_ok()) {}
        Ok(())
    })
    .await?
}

/// Opens the PC's room, or takes it over from the PC's previous connection.
fn open(
    state: &Shared,
    room: &str,
    dials: HashSet<String>,
) -> Option<(u64, mpsc::Receiver<String>)> {
    let mut state = state.lock().unwrap();
    if dials.len() > DIALS || (state.rooms.len() >= ROOMS && !state.rooms.contains_key(room)) {
        return None;
    }
    state.owners += 1;
    let owner = state.owners;
    let (tickets, waiting) = mpsc::channel(WAITING);
    // Dropping the old sender ends the previous connection.
    state.rooms.insert(
        room.into(),
        Room {
            owner,
            dials,
            tickets,
        },
    );
    Some((owner, waiting))
}

async fn host(
    ws: &mut Socket,
    state: &Shared,
    room: &str,
    owner: u64,
    mut tickets: mpsc::Receiver<String>,
) -> Result<()> {
    send(ws, json!({"v":1,"type":"listening"})).await?;
    loop {
        let message = tokio::select! {
            ticket = tickets.recv() => match ticket {
                Some(ticket) => {
                    send(ws, json!({"v":1,"type":"dial","ticket":ticket})).await?;
                    continue;
                }
                None => return close(ws, code::REPLACED).await,
            },
            message = timeout(SILENCE, ws.next()) => message?.context("closed")??,
        };
        match message {
            // The PC paired or revoked a phone.
            Message::Text(data) => {
                let Hello::Listen {
                    v: 1,
                    secret,
                    dials,
                } = serde_json::from_str(&data)?
                else {
                    bail!("unexpected message")
                };
                ensure!(hash(&secret)? == room && dials.len() <= DIALS);
                let mut state = state.lock().unwrap();
                if let Some(open) = state.rooms.get_mut(room).filter(|r| r.owner == owner) {
                    open.dials = dials;
                }
            }
            Message::Ping(_) | Message::Pong(_) => {}
            _ => bail!("closed"),
        }
    }
}

/// Asks the PC to open a connection for this phone.
fn knock(
    state: &Shared,
    room: &str,
    dial: &str,
) -> Result<(String, oneshot::Receiver<Guest>), u16> {
    let mut state = state.lock().unwrap();
    let open = state.rooms.get(room).ok_or(code::OFFLINE)?;
    if !open.dials.contains(dial) {
        return Err(code::REFUSED);
    }
    if state.tickets.values().filter(|t| t.room == room).count() >= WAITING {
        return Err(code::BUSY);
    }
    let ticket = hex::encode(rand::random::<[u8; 16]>());
    open.tickets
        .try_send(ticket.clone())
        .map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => code::BUSY,
            mpsc::error::TrySendError::Closed(_) => code::OFFLINE,
        })?;
    let (answer, waiting) = oneshot::channel();
    state.tickets.insert(
        ticket.clone(),
        Ticket {
            room: room.into(),
            answer,
        },
    );
    Ok((ticket, waiting))
}

async fn splice((phone, _phone): Guest, (desktop, _desktop): Guest) {
    let (mut to_phone, mut from_phone) = phone.split();
    let (mut to_desktop, mut from_desktop) = desktop.split();
    tokio::select! {
        _ = forward(&mut from_phone, &mut to_desktop) => {}
        _ = forward(&mut from_desktop, &mut to_phone) => {}
    }
    // One side is gone. End the other one too.
    let _ = timeout(HANDSHAKE, async {
        tokio::join!(
            finish(to_phone, from_phone),
            finish(to_desktop, from_desktop)
        )
    })
    .await;
}

/// Closing a socket with unread data resets it, and the peer then loses the last bytes.
async fn finish(mut sink: SplitSink<Socket, Message>, mut source: SplitStream<Socket>) {
    let _ = sink.close().await;
    while source.next().await.is_some_and(|message| message.is_ok()) {}
}

async fn forward(
    from: &mut SplitStream<Socket>,
    to: &mut SplitSink<Socket, Message>,
) -> Result<()> {
    loop {
        // The limit also covers a receiver that stopped reading.
        timeout(IDLE, async {
            match from.next().await.context("closed")?? {
                message @ Message::Binary(_) => to.send(message).await?,
                Message::Ping(_) | Message::Pong(_) => {}
                _ => bail!("closed"),
            }
            Ok(())
        })
        .await??;
    }
}
