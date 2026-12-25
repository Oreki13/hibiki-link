//! scrcpy 5.1 carries media and pointer/navigation input. Hibiki WSS owns consent.
use super::{Events, control::Control, post};
use crate::{pairing::nonce, usb};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{async_runtime::JoinHandle, ipc::InvokeResponseBody};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    sync::{mpsc, watch},
    time::{Instant, sleep, timeout},
};

const SERVER: &[u8] = include_bytes!("../../vendor/scrcpy/scrcpy-server-v5.1");
const LIMIT: usize = 8 << 20;
const SESSION: u64 = 1 << 63;
const CONFIG: u64 = 1 << 62;
const KEY: u64 = 1 << 61;

#[derive(Clone, Copy, Deserialize)]
struct Quality {
    max_short_edge: u32,
    max_fps: u32,
    bitrate_bps: u32,
}

impl Quality {
    fn parse(value: &Value) -> Result<Self, String> {
        let q: Self = serde_json::from_value(value.clone()).map_err(|_| "Profil tidak valid.")?;
        if !(128..=2160).contains(&q.max_short_edge)
            || !(1..=120).contains(&q.max_fps)
            || !(100_000..=50_000_000).contains(&q.bitrate_bps)
        {
            return Err("Profil di luar batas.".into());
        }
        Ok(q)
    }
}

pub(super) struct Capture {
    pub(super) control: Arc<Mutex<Control>>,
    requested: bool,
    quality: watch::Sender<Quality>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.control.lock().unwrap().connect(None);
        // Close the ADB shell and media sockets together even during startup.
        if let Some(worker) = self.worker.take() {
            worker.abort();
        }
    }
}

impl Capture {
    pub(super) fn new(quality: &Value, requested: bool) -> Result<Self, String> {
        Ok(Self {
            control: Default::default(),
            requested,
            quality: watch::channel(Quality::parse(quality)?).0,
            worker: None,
        })
    }

    pub(super) fn configure(&self, quality: &Value) -> Result<(), String> {
        self.quality.send_replace(Quality::parse(quality)?);
        Ok(())
    }

    pub(super) fn start(
        &mut self,
        request: &str,
        ready: &Value,
        events: Events,
        tx: mpsc::Sender<Value>,
    ) {
        if self.worker.is_some() {
            return;
        }
        let mut quality = self.quality.subscribe();
        let control = self.control.clone();
        let native = self.requested && ready["native"] == true;
        let request = request.to_owned();
        let ready = ready.clone();
        self.worker = Some(tauri::async_runtime::spawn(async move {
            // A change of encoder settings replaces only the scrcpy server. The
            // viewer, phone notification and grant for remote control stay alive.
            loop {
                let q = *quality.borrow_and_update();
                let opened =
                    timeout(Duration::from_secs(14), open(&request, &ready, q, native)).await;
                #[cfg(test)]
                if let Ok(Err(error)) = &opened {
                    eprintln!("ADB startup: {error}");
                }
                let Ok(Ok((mut media, shell, socket))) = opened else {
                    break;
                };
                control.lock().unwrap().connect(socket);
                if tx
                    .send(json!({"type":"mirror.adb.active","stream_id":request}))
                    .await
                    .is_err()
                {
                    return;
                }
                let restart = tokio::select! {
                    changed = quality.changed() => changed.is_ok(),
                    _ = media.forward(&events) => false,
                    _ = monitor(shell, &control, &tx, &request) => false,
                };
                control.lock().unwrap().connect(None);
                if !restart {
                    break;
                }
            }
            let _ = post(&events, json!({"type":"adb.fallback"}));
        }));
    }
}

// scrcpy reports Android permission failures on the server console, not via
// a control acknowledgement. Keep draining it even after switching to Accessibility.
async fn monitor(
    shell: impl AsyncRead + Unpin,
    control: &Mutex<Control>,
    tx: &mpsc::Sender<Value>,
    request: &str,
) -> Result<()> {
    let mut lines = BufReader::new(shell).lines();
    while let Some(line) = lines.next_line().await? {
        if (line.contains("INJECT_EVENTS") || line.contains("USB debugging (Security Settings)"))
            && control.lock().unwrap().disable("inject_denied")
        {
            tx.send(json!({"type":"control.fallback","stream_id":request}))
                .await?;
        }
    }
    Ok(())
}

// Pin every service to an ADB transport id, even if two phones have identical
// names or a wireless device reconnects with a different address.
async fn service(id: u64, name: &str) -> Result<TcpStream> {
    let mut socket = TcpStream::connect(usb::SERVER).await?;
    socket.set_nodelay(true)?;
    usb::send(&mut socket, &format!("host:transport-id:{id}")).await?;
    usb::send(&mut socket, name).await?;
    Ok(socket)
}

fn transports(list: &str) -> Vec<(bool, u64)> {
    let mut ids: Vec<_> = list
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let serial = fields.next()?;
            if fields.next()? != "device" {
                return None;
            }
            let id = fields
                .find_map(|f| f.strip_prefix("transport_id:"))?
                .parse()
                .ok()?;
            Some((serial.contains(':') || serial.contains("._adb"), id))
        })
        .collect();
    ids.sort_unstable();
    ids
}

async fn identify(request: &str, proof: &str) -> Result<(bool, u64)> {
    ensure!(proof.len() == 36);
    let mut socket = TcpStream::connect(usb::SERVER).await?;
    usb::send(&mut socket, "host:devices-l").await?;
    let mut size = [0; 4];
    socket.read_exact(&mut size).await?;
    let mut list = vec![0; usize::from_str_radix(std::str::from_utf8(&size)?, 16)?];
    socket.read_exact(&mut list).await?;
    for (wireless, id) in transports(std::str::from_utf8(&list)?) {
        // An emulator can expose both transports. Exercise the network path independently.
        #[cfg(test)]
        if !wireless && std::env::var_os("HIBIKI_TEST_ADB_NETWORK").is_some() {
            continue;
        }
        let probe = async {
            let mut link = service(id, &format!("localabstract:hibiki_{request}")).await?;
            let mut reply = [0; 36];
            link.read_exact(&mut reply).await?;
            Ok::<_, anyhow::Error>(reply == proof.as_bytes())
        };
        if matches!(
            timeout(Duration::from_millis(800), probe).await,
            Ok(Ok(true))
        ) {
            return Ok((wireless, id));
        }
    }
    bail!("No matching ADB transport")
}

// ADB sync v1. Only a private, freshly named server artifact is uploaded.
// scrcpy's own cleanup process unlinks this exact file on startup.
async fn push(id: u64, path: &str) -> Result<()> {
    let mut socket = service(id, "sync:").await?;
    let target = format!("{path},33188");
    socket.write_all(b"SEND").await?;
    socket.write_u32_le(target.len() as u32).await?;
    socket.write_all(target.as_bytes()).await?;
    for block in SERVER.chunks(65536) {
        socket.write_all(b"DATA").await?;
        socket.write_u32_le(block.len() as u32).await?;
        socket.write_all(block).await?;
    }
    socket.write_all(b"DONE\0\0\0\0").await?;
    let mut response = [0; 8];
    socket.read_exact(&mut response).await?;
    ensure!(&response[..4] == b"OKAY");
    Ok(())
}

struct Media {
    video: TcpStream,
    audio: Option<TcpStream>,
    wireless: bool,
    headers: Vec<u8>,
    first: Vec<u8>,
}

async fn open(
    request: &str,
    ready: &Value,
    q: Quality,
    native: bool,
) -> Result<(Media, TcpStream, Option<std::net::TcpStream>)> {
    let proof = ready["proof"].as_str().context("no ADB proof")?;
    let (wireless, id) = identify(request, proof).await?;
    let width = ready["width"].as_u64().context("width")?.clamp(1, 16384);
    let height = ready["height"].as_u64().context("height")?.clamp(1, 16384);
    let long = width.max(height);
    let size = (long * u64::from(q.max_short_edge) / width.min(height))
        .min(long)
        .min(4096);
    let audio = ready["audio"] == true;
    let path = format!("/data/local/tmp/hibiki-{}.jar", nonce());
    let scid = rand::random::<u32>() & 0x7fff_ffff;
    push(id, &path).await?;
    // Only locally generated names, booleans and bounded numbers enter the shell.
    let command = format!(
        "shell:CLASSPATH={path} app_process / com.genymobile.scrcpy.Server 5.1 \
         scid={scid:08x} tunnel_forward=true control={native} send_device_meta=false \
         clipboard_autosync=false power_on=false \
         video_codec=h264 audio={audio} audio_codec=raw audio_source=output \
         max_size={size} max_fps={} video_bit_rate={} video_codec_options=i-frame-interval=2",
        q.max_fps, q.bitrate_bps
    );
    let mut shell = service(id, &command).await?;
    let name = format!("localabstract:scrcpy_{scid:08x}");
    let mut video = loop {
        if let Ok(mut socket) = service(id, &name).await
            && socket.read_u8().await.ok() == Some(0)
        {
            break socket;
        }
        let mut log = [0; 1024];
        tokio::select! {
            _ = sleep(Duration::from_millis(80)) => {},
            n = shell.read(&mut log) => ensure!(n? != 0, "scrcpy exited"),
        }
    };
    // The server accepts all sockets in order before writing any codec headers.
    let mut audio = if audio {
        Some(service(id, &name).await?)
    } else {
        None
    };
    let control = if native {
        Some(service(id, &name).await?.into_std()?)
    } else {
        None
    };
    if let Some(socket) = &mut audio {
        ensure!(
            socket.read_u32().await? == u32::from_be_bytes(*b"\0raw"),
            "no PCM"
        );
    }
    ensure!(video.read_u32().await? == u32::from_be_bytes(*b"h264"));
    let mut headers = Vec::new();
    let first = video_frame(&mut video, &mut headers).await?;
    ensure!(first[8] == 1, "missing initial keyframe");
    Ok((
        Media {
            video,
            audio,
            wireless,
            headers,
            first,
        },
        shell,
        control,
    ))
}

// scrcpy 5.1 multiplexes session metadata, codec configuration and media
// packets on each stream. Normalize them to the existing WebCodecs IPC format.
async fn video_frame(
    reader: &mut (impl AsyncRead + Unpin),
    headers: &mut Vec<u8>,
) -> Result<Vec<u8>> {
    loop {
        let pts = reader.read_u64().await?;
        let len = reader.read_u32().await? as usize;
        if pts & SESSION != 0 {
            // The remaining fields are width/height, not a payload length.
            headers.clear();
            continue;
        }
        ensure!((1..=LIMIT).contains(&len));
        if pts & CONFIG != 0 {
            ensure!(len <= 65536);
            headers.resize(len, 0);
            reader.read_exact(headers).await?;
            continue;
        }
        let key = pts & KEY != 0;
        let mut frame = (pts & (KEY - 1)).to_be_bytes().to_vec();
        frame.push(u8::from(key));
        if key {
            frame.extend_from_slice(headers);
        }
        let offset = frame.len();
        frame.resize(offset + len, 0);
        reader.read_exact(&mut frame[offset..]).await?;
        return Ok(frame);
    }
}

async fn audio_frame(reader: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let pts = reader.read_u64().await?;
    let len = reader.read_u32().await? as usize;
    ensure!(pts < KEY && (4..=65536).contains(&len) && len.is_multiple_of(4));
    let mut frame = vec![0; 9 + len];
    frame[..8].copy_from_slice(&pts.to_be_bytes());
    frame[8] = 2 | 4; // stereo s16 PCM
    reader.read_exact(&mut frame[9..]).await?;
    Ok(frame)
}

impl Media {
    async fn forward(&mut self, events: &Events) -> Result<()> {
        events.send(InvokeResponseBody::Raw(std::mem::take(&mut self.first)))?;
        let audio = async {
            let Some(socket) = &mut self.audio else {
                return std::future::pending::<Result<()>>().await;
            };
            loop {
                events.send(InvokeResponseBody::Raw(audio_frame(socket).await?))?;
            }
        };
        let video = async {
            let mut start = Instant::now();
            let (mut count, mut bytes) = (0, 0usize);
            loop {
                let frame = video_frame(&mut self.video, &mut self.headers).await?;
                bytes += frame.len();
                count += 1;
                events.send(InvokeResponseBody::Raw(frame))?;
                let elapsed = start.elapsed().as_secs_f64();
                if elapsed >= 1.0 {
                    post(
                        events,
                        json!({"type":"mirror.stats","encoder":"scrcpy 5.1","wireless":self.wireless,
                        "fps":(count as f64 / elapsed).round(), "bitrate_bps": bytes as f64 * 8.0 / elapsed}),
                    )?;
                    start = Instant::now();
                    (count, bytes) = (0, 0);
                }
            }
        };
        // Never cancel a partial packet to read the other socket.
        tokio::select! { result = video => result, result = audio => result }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn permission_denial_switches_once_and_stops_native_packets() {
        use std::io::Read;
        let mut control = Control::default();
        let mut peer = control.test_peer();
        assert!(control.request());
        control.receive(&json!({"type":"mirror.geometry","geometry_id":4}));
        control.receive(&json!({"type":"control.granted","native":true}));
        control
            .input(&json!({"type":"input.scroll","geometry_id":4,
            "width":720,"height":1280,"x":0.2,"y":0.8,"dx":0,"dy":1}))
            .unwrap();
        control
            .input(&json!({"type":"input.native_key","geometry_id":4,"action":"back"}))
            .unwrap();
        let control = Mutex::new(control);
        let (tx, mut rx) = mpsc::channel(4);
        let log = b"[server] ERROR: Injecting input events requires the caller (or the source of the instrumentation, if any) to have the INJECT_EVENTS permission.\n\
                    [server] ERROR: Make sure you have enabled \"USB debugging (Security Settings)\" and then rebooted your device.\n";
        monitor(&log[..], &control, &tx, "stream").await.unwrap();
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"type":"control.fallback","stream_id":"stream"})
        );
        assert!(rx.try_recv().is_err());
        let mut control = control.into_inner().unwrap();
        control.receive(&json!({"type":"control.fallback","pending":false}));
        assert_eq!(control.fallback_reason(), Some("inject_denied"));
        assert!(!control.request());
        control
            .input(&json!({"type":"input.native_key","geometry_id":4,"action":"home"}))
            .unwrap();
        drop(control);
        let mut bytes = Vec::new();
        peer.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 49);
        assert_eq!(bytes[0], 3);
        assert_eq!(&bytes[13..17], &[0, 0, 248, 0]);
        assert_eq!(&bytes[21..27], &[0, 0, 0, 0, 0, 4]);
        assert_eq!(&bytes[35..41], &[0, 1, 0, 0, 0, 4]);
    }

    #[test]
    fn pinned_server_matches_upstream() {
        use sha2::{Digest, Sha256};
        assert_eq!(
            hex::encode(Sha256::digest(SERVER)),
            "7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739"
        );
    }

    #[test]
    fn only_online_transports_and_prefer_cable() {
        let list = "192.168.1.2:39435 device transport_id:1\nadb-x._adb-tls-connect._tcp device transport_id:3\nabc unauthorized transport_id:4\nx offline transport_id:5\ncable device model:x transport_id:8\n";
        assert_eq!(transports(list), [(false, 8), (true, 1), (true, 3)]);
    }

    fn packet(flags: u64, body: &[u8]) -> Vec<u8> {
        [
            &flags.to_be_bytes()[..],
            &(body.len() as u32).to_be_bytes(),
            body,
        ]
        .concat()
    }

    #[tokio::test]
    async fn session_changes_reset_sps_and_keep_timestamps() -> Result<()> {
        let bytes = [
            packet(CONFIG, b"old"),
            packet(SESSION | 720, &[]),
            packet(CONFIG, b"sps"),
            packet(KEY | 93, b"idr"),
            packet(94, b"delta"),
            packet(KEY | 95, b"next"),
        ]
        .concat();
        let mut reader = &bytes[..];
        let mut headers = vec![];
        for (pts, key, payload) in [(93, 1, "spsidr"), (94, 0, "delta"), (95, 1, "spsnext")] {
            let frame = video_frame(&mut reader, &mut headers).await?;
            assert_eq!(u64::from_be_bytes(frame[..8].try_into()?), pts);
            assert_eq!(frame[8], key);
            assert_eq!(&frame[9..], payload.as_bytes());
        }
        let bytes = packet(CONFIG, &[]);
        assert!(video_frame(&mut &bytes[..], &mut headers).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn pcm_keeps_both_channels_and_rejects_partial_samples() -> Result<()> {
        let pcm = packet(42, &[1, 2, 3, 4]);
        let frame = audio_frame(&mut &pcm[..]).await?;
        assert_eq!(&frame[7..], &[42, 6, 1, 2, 3, 4]);
        assert!(audio_frame(&mut &packet(0, &[1, 2])[..]).await.is_err());
        Ok(())
    }
}
