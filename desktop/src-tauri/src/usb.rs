//! Cable mode (doc 02 · USB debugging dan ADB reverse). ADB reverse maps the phone's loopback
//! ports to this PC. The control channel is the same WSS server as Wi-Fi on 127.0.0.1. Video and
//! audio use one extra mTLS socket per stream, forwarded unchanged to the mirror window.
//!
//! ADB is spoken through its server protocol on port 5037. The adb client would first replace a
//! server of another ADB version, which other tools on this PC may be using.

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tauri::{async_runtime::JoinHandle, ipc::InvokeResponseBody};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::Command,
    sync::oneshot,
    time::{sleep, timeout},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

use crate::{
    pairing::Shared,
    server::{self, HANDSHAKE, Transport},
};

pub const CONTROL: u16 = 27183;
pub const VIDEO: u16 = 27184;
// Video first: a control mapping alone would draw the phone to a cable without video.
const PORTS: [u16; 2] = [VIDEO, CONTROL];
pub(crate) const SERVER: (Ipv4Addr, u16) = (Ipv4Addr::LOCALHOST, 5037);
const FRAME_LIMIT: usize = 8 << 20;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RETRY: Duration = Duration::from_secs(5);
const STOPPED: &str = "ADB berhenti. Mencoba lagi dalam beberapa detik…";

#[derive(Default)]
pub struct Usb {
    pub status: String,
    watcher: Option<JoinHandle<()>>,
    // Phones whose reverse mappings belong to this run, removed again on exit.
    mapped: BTreeSet<String>,
}

// Both listener tasks run while these senders live.
type Keep = (oneshot::Sender<()>, oneshot::Sender<()>);

pub fn start(hub: &Shared) {
    hub.lock().unwrap().usb.status = "Memeriksa ADB…".into();
    let watcher = tauri::async_runtime::spawn(watch(hub.clone()));
    hub.lock().unwrap().usb.watcher = Some(watcher);
}

// Everything is retried: a port may be freed, ADB installed or its server restarted later.
async fn watch(hub: Shared) {
    let mut keep = None;
    loop {
        let status = if keep.is_none() {
            match listen(&hub) {
                Ok(listening) => {
                    keep = Some(listening);
                    continue;
                }
                Err(e) => e.to_string(),
            }
        } else {
            match server().await {
                Ok(socket) => {
                    let _ = follow(socket, &hub).await;
                    STOPPED.to_string()
                }
                Err(e) => e.to_string(),
            }
        };
        {
            // A restarted ADB server has forgotten every reverse mapping.
            let mut h = hub.lock().unwrap();
            h.usb.mapped.clear();
            if h.usb.status != status {
                h.usb.status = status;
                h.changed();
            }
        }
        sleep(RETRY).await;
    }
}

// Open both loopback listeners before any mapping exists. They stay open for the app's lifetime.
fn listen(hub: &Shared) -> Result<Keep> {
    let bind = |port| -> Result<TcpListener> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .with_context(|| format!("Port {port} di PC sedang digunakan aplikasi lain."))?;
        socket.set_nonblocking(true)?;
        Ok(socket)
    };
    let (control, video) = (bind(CONTROL)?, bind(VIDEO)?);
    let tls = hub
        .lock()
        .unwrap()
        .identity
        .server(Ipv4Addr::LOCALHOST.to_string())?
        .0;
    let (keep_control, control_stop) = oneshot::channel();
    let (keep_video, video_stop) = oneshot::channel();
    let spawn = |socket, stop, transport| {
        tauri::async_runtime::spawn(server::listen(
            socket,
            tls.clone(),
            hub.clone(),
            stop,
            transport,
        ))
    };
    spawn(control, control_stop, Transport::Usb);
    spawn(video, video_stop, Transport::Video);
    Ok((keep_control, keep_video))
}

// The running ADB server, whichever tool started it. Only when none runs, start one.
async fn server() -> Result<TcpStream> {
    if let Ok(socket) = TcpStream::connect(SERVER).await {
        return Ok(socket);
    }
    let adb = find_adb()
        .context("ADB tidak ditemukan. Pasang Android SDK Platform Tools untuk mode kabel USB.")?;
    // No console window from the tray app, no pipes for the server to inherit, and a client that
    // outlives the timeout is killed with it.
    let started = Command::new(adb)
        .arg("start-server")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .status();
    let started = timeout(HANDSHAKE, started).await.ok().and_then(Result::ok);
    ensure!(
        started.is_some_and(|s| s.success()),
        "ADB gagal dijalankan."
    );
    Ok(TcpStream::connect(SERVER).await?)
}

// Prefer the adb on PATH, the one other tools most likely run.
fn find_adb() -> Option<PathBuf> {
    let path = std::env::var_os("PATH");
    let sdks = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android\\Sdk")))
        .map(|sdk| sdk.join("platform-tools"));
    path.iter()
        .flat_map(std::env::split_paths)
        .chain(sdks)
        .map(|dir| dir.join("adb.exe"))
        .find(|adb| adb.is_file())
}

// One request: a 4-hex-digit length, then the text. The server answers OKAY or FAIL.
pub(crate) async fn send(socket: &mut TcpStream, request: &str) -> Result<()> {
    let line = format!("{:04x}{request}", request.len());
    socket.write_all(line.as_bytes()).await?;
    let mut reply = [0; 4];
    socket.read_exact(&mut reply).await?;
    ensure!(&reply == b"OKAY", "ADB menolak {request}");
    Ok(())
}

// A service on the phone. Its reply: OKAY or FAIL for a change, a length-prefixed list for a query.
async fn device(serial: &str, service: &str) -> Result<Vec<u8>> {
    timeout(HANDSHAKE, async {
        let mut socket = TcpStream::connect(SERVER).await?;
        send(&mut socket, &format!("host:transport:{serial}")).await?;
        send(&mut socket, service).await?;
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).await?;
        Ok(reply)
    })
    .await?
}

// host:track-devices pushes the whole list on every change, so no polling is needed, except to
// retry a phone that could not be mapped yet.
async fn follow(mut socket: TcpStream, hub: &Shared) -> Result<()> {
    send(&mut socket, "host:track-devices").await?;
    let mut list = String::new();
    let mut retry = false;
    loop {
        // peek consumes nothing, so timing it out keeps the stream in step.
        if retry && timeout(RETRY, socket.peek(&mut [0; 1])).await.is_err() {
            retry = !sync(hub, &list).await;
            continue;
        }
        let mut size = [0; 4];
        socket.read_exact(&mut size).await?;
        let mut bytes = vec![0; usize::from_str_radix(std::str::from_utf8(&size)?, 16)?];
        socket.read_exact(&mut bytes).await?;
        list = String::from_utf8_lossy(&bytes).into_owned();
        retry = !sync(hub, &list).await;
    }
}

// Maps every ready phone it can. False while one of them is still unmapped.
async fn sync(hub: &Shared, list: &str) -> bool {
    // A cable only. Network ADB is ip:port or an mDNS name. Emulators help in debug builds.
    let devices: Vec<_> = list
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(serial, _)| {
            !serial.contains(':')
                && !serial.contains("._adb")
                && (cfg!(debug_assertions) || !serial.starts_with("emulator-"))
        })
        .collect();
    let mut mapped = hub.lock().unwrap().usb.mapped.clone();
    mapped.retain(|serial| devices.contains(&(serial.as_str(), "device")));
    let mut problem = None;
    for &(serial, state) in &devices {
        let result = match state {
            "device" if mapped.contains(serial) => Ok(()),
            "device" => reverse(serial).await.map(|()| {
                mapped.insert(serial.to_owned());
            }),
            "unauthorized" => Err(anyhow!(
                "Buka kunci HP lalu izinkan USB debugging untuk PC ini."
            )),
            _ => Err(anyhow!(
                "HP belum siap di ADB ({state}). Cabut lalu pasang kembali kabel."
            )),
        };
        if let Err(e) = result {
            problem.get_or_insert(e.to_string());
        }
    }
    let done = devices
        .iter()
        .all(|&(serial, state)| state != "device" || mapped.contains(serial));
    let mut h = hub.lock().unwrap();
    h.usb.status = match (mapped.is_empty(), problem) {
        (false, _) => "Kabel USB siap. Buka Hibiki Link di HP lalu pilih Hubungkan.".into(),
        (true, Some(problem)) => problem,
        (true, None) => "Hubungkan HP dengan kabel data dan aktifkan USB debugging.".into(),
    };
    h.usb.mapped = mapped;
    h.changed();
    done
}

// Both ports or neither.
async fn reverse(serial: &str) -> Result<()> {
    for (i, port) in PORTS.into_iter().enumerate() {
        if let Err(e) = map(serial, port).await {
            for &port in &PORTS[..i] {
                unmap(serial, port).await;
            }
            return Err(e);
        }
    }
    Ok(())
}

// norebind never replaces another tool's mapping. An identical one is left from an earlier run.
async fn map(serial: &str, port: u16) -> Result<()> {
    let spec = format!("tcp:{port}");
    let failed = "ADB gagal memetakan port ke HP. Mencoba lagi…";
    let service = format!("reverse:forward:norebind:{spec};{spec}");
    if device(serial, &service)
        .await
        .context(failed)?
        .starts_with(b"OKAY")
    {
        return Ok(());
    }
    let list = device(serial, "reverse:list-forward")
        .await
        .context(failed)?;
    // Each line: transport, remote (phone) spec, local (PC) spec.
    for line in String::from_utf8_lossy(list.get(4..).unwrap_or_default()).lines() {
        let mut words = line.split_whitespace().skip(1);
        if words.next() == Some(&spec) {
            ensure!(
                words.next() == Some(&spec),
                "Port {port} di HP sudah dipetakan alat lain. Hapus pemetaan itu, Hibiki Link mencoba lagi otomatis."
            );
            return Ok(());
        }
    }
    bail!(failed)
}

async fn unmap(serial: &str, port: u16) {
    let _ = device(serial, &format!("reverse:killforward:tcp:{port}")).await;
}

/// Stops the watcher, then removes only this run's mappings, within a bounded time so exit never
/// hangs on ADB. Never kill-server or killforward-all: other tools share ADB.
pub async fn cleanup(hub: &Shared) {
    let mapped = {
        let mut h = hub.lock().unwrap();
        if let Some(watcher) = h.usb.watcher.take() {
            watcher.abort();
        }
        std::mem::take(&mut h.usb.mapped)
    };
    let _ = timeout(HANDSHAKE, async {
        for serial in &mapped {
            for port in PORTS.into_iter().rev() {
                unmap(serial, port).await;
            }
        }
    })
    .await;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    v: u8,
    session_id: String,
    stream_id: String,
    token: String,
}

/// One socket per USB stream (doc 04 · Video melalui USB): a JSON header, then frames.
pub async fn video(stream: TcpStream, tls: TlsAcceptor, hub: Shared) -> Result<()> {
    let (mut tls, device) = server::accept(stream, &tls).await?;
    let header = timeout(HANDSHAKE, async {
        let len = tls.read_u32().await? as usize;
        ensure!(len <= 4096);
        let mut header = vec![0; len];
        tls.read_exact(&mut header).await?;
        Ok(serde_json::from_slice::<Header>(&header)?)
    })
    .await??;
    ensure!(header.v == 1);
    let (events, mut stop) = {
        let mut hub = hub.lock().unwrap();
        let active = hub
            .sessions
            .get_mut(&device)
            .filter(|s| s.id == header.session_id && s.transport == Transport::Usb)
            .context("no session")?;
        active
            .mirror
            .video(&header.stream_id, &header.token)
            .context("invalid token")?
    };
    loop {
        let frame = tokio::select! {
            _ = &mut stop => return Ok(()),
            frame = read_frame(&mut tls) => frame?,
        };
        events.send(InvokeResponseBody::Raw(frame))?;
    }
}

// Wire: payload length u32, PTS µs u64, flags u8, payload, all big-endian. The window gets
// everything after the length. Flags: bit 0 keyframe, bit 1 PCM audio.
async fn read_frame(tls: &mut TlsStream<TcpStream>) -> Result<Vec<u8>> {
    let len = tls.read_u32().await? as usize;
    ensure!((1..=FRAME_LIMIT).contains(&len));
    let mut frame = vec![0; 9 + len];
    tls.read_exact(&mut frame).await?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn mappings(serial: &str) -> Result<String> {
        let list = device(serial, "reverse:list-forward").await?;
        Ok(String::from_utf8_lossy(list.get(4..).unwrap_or_default()).into_owned())
    }

    #[tokio::test]
    #[ignore = "needs a phone or emulator on ADB: set HIBIKI_TEST_SERIAL"]
    async fn reverse_takes_both_ports_or_neither_and_never_a_foreign_one() -> Result<()> {
        let serial = std::env::var("HIBIKI_TEST_SERIAL")?;
        let foreign = format!("reverse:forward:tcp:{CONTROL};tcp:9");
        ensure!(device(&serial, &foreign).await?.starts_with(b"OKAY"));
        let refused = reverse(&serial).await.unwrap_err().to_string();
        ensure!(refused.contains("alat lain"), "{refused}");
        // The video port mapped first was rolled back, the other tool's mapping is untouched.
        let list = mappings(&serial).await?;
        ensure!(list.contains(&format!("tcp:{CONTROL} tcp:9")), "{list}");
        ensure!(!list.contains(&format!("tcp:{VIDEO}")), "{list}");
        unmap(&serial, CONTROL).await;
        reverse(&serial).await?;
        // Identical mappings left by an earlier run are taken over.
        reverse(&serial).await?;
        let list = mappings(&serial).await?;
        for port in PORTS {
            ensure!(list.contains(&format!("tcp:{port} tcp:{port}")), "{list}");
        }
        for port in PORTS {
            unmap(&serial, port).await;
        }
        ensure!(mappings(&serial).await?.is_empty());
        Ok(())
    }
}
