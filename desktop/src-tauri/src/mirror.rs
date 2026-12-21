use crate::pairing::{Shared, nonce};
use serde_json::{Value, json};
use std::net::IpAddr;
use tauri::{
    AppHandle, Manager, State, Webview, WebviewUrl, WebviewWindowBuilder,
    ipc::{Channel, InvokeResponseBody},
};
use tokio::sync::{mpsc, oneshot};
use windows_sys::Win32::{
    Foundation::HWND,
    System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            PBT_APMSUSPEND, PostMessageW, WM_CLOSE, WM_NCDESTROY, WM_POWERBROADCAST,
            WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK,
        },
    },
};

// JSON signals and, over USB, binary media frames share one channel so the window sees them in order.
type Events = Channel<InvokeResponseBody>;

const WINDOW_PREFIX: &str = "mirror-";

pub fn window_session(label: &str) -> Option<&str> {
    label.strip_prefix(WINDOW_PREFIX)
}

pub fn window_label(session: &str) -> String {
    format!("{WINDOW_PREFIX}{session}")
}

fn post(events: &Events, frame: Value) -> tauri::Result<()> {
    events.send(InvokeResponseBody::Json(frame.to_string()))
}

struct Viewer {
    request: String,
    stream: Option<String>,
    popups_muted: bool,
    events: Events,
    // USB only: the one-use token for the video socket, then the handle that keeps it open.
    token: Option<String>,
    _video: Option<oneshot::Sender<()>>,
}

pub struct Mirror {
    tx: mpsc::Sender<Value>,
    local_ip: IpAddr,
    usb: bool,
    viewer: Option<Viewer>,
}

impl Mirror {
    pub fn new(tx: mpsc::Sender<Value>, local_ip: IpAddr, usb: bool) -> Self {
        Self {
            tx,
            local_ip,
            usb,
            viewer: None,
        }
    }

    fn signal(&mut self, mut frame: Value, events: Option<Events>) -> Result<(), String> {
        let kind = frame["type"].as_str().unwrap_or_default();
        if kind == "mirror.start" {
            let events = events.ok_or("Jendela belum siap.")?;
            self.stop();
            let request = nonce();
            frame["request_id"] = json!(request);
            // Over USB the phone answers with its own video socket that presents this token.
            let token = self.usb.then(nonce);
            if let Some(token) = &token {
                frame["video_token"] = json!(token);
            }
            self.viewer = Some(Viewer {
                request,
                stream: None,
                popups_muted: false,
                events,
                token,
                _video: None,
            });
        } else if kind == "mirror.stop" {
            self.stop();
            return Ok(());
        } else {
            // Control and input only reach the phone, which enforces its own grant and geometry.
            if !matches!(
                kind,
                "rtc.answer"
                    | "rtc.ice"
                    | "mirror.configure"
                    | "mirror.keyframe"
                    | "control.request"
                    | "control.revoke"
                    | "input.tap"
                    | "input.swipe"
                    | "input.global"
                    | "input.text"
                    | "input.key"
            ) {
                return Err("Pesan mirror tidak dikenal.".into());
            }
            let stream = self
                .viewer
                .as_ref()
                .and_then(|v| v.stream.as_deref())
                .ok_or("Mirror sudah berhenti.")?;
            if kind == "mirror.configure" {
                frame["request_id"] = json!(nonce());
            } else if kind == "rtc.ice" {
                // WebView2 masks its host IP with mDNS. The authenticated WSS socket
                // already tells us which private interface this phone can reach.
                let candidate = frame["candidate"]["candidate"].as_str().unwrap_or_default();
                if let Some(host) = candidate.split_ascii_whitespace().nth(4)
                    && host.ends_with(".local")
                    && candidate.contains(" typ host")
                {
                    frame["candidate"]["candidate"] =
                        json!(candidate.replacen(host, &self.local_ip.to_string(), 1));
                }
            }
            frame["stream_id"] = json!(stream);
        }
        self.tx
            .try_send(frame)
            .map_err(|_| "Jalur mirror tidak tersedia.".into())
    }

    pub fn receive(&mut self, frame: Value) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let kind = frame["type"].as_str().unwrap_or_default();
        if let Some(id) = &viewer.stream {
            if frame["stream_id"] != *id {
                return;
            }
        } else {
            if frame["request_id"] != viewer.request {
                return;
            }
            match kind {
                "mirror.configured" => {
                    let Some(id) = frame["stream_id"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 64)
                    else {
                        return;
                    };
                    viewer.stream = Some(id.to_owned());
                }
                "error" | "mirror.stop" => {}
                _ => return,
            }
        }
        if post(&viewer.events, frame).is_err() {
            self.stop();
        }
    }

    /// USB: hands the viewer's channel to the video socket that presents this request's token,
    /// once. Dropping the viewer (stop, a new start, the session ending) closes that socket.
    pub fn video(&mut self, stream: &str, token: &str) -> Option<(Events, oneshot::Receiver<()>)> {
        let viewer = self.viewer.as_mut()?;
        // mirror.configured travels on the control socket and may arrive after this one.
        if viewer.token.as_deref() != Some(token)
            || viewer.stream.as_deref().is_some_and(|s| s != stream)
        {
            return None;
        }
        viewer.token = None;
        let (tx, rx) = oneshot::channel();
        viewer._video = Some(tx);
        Some((viewer.events.clone(), rx))
    }

    pub fn active(&self) -> bool {
        self.viewer.is_some()
    }

    pub fn popups_muted(&self) -> bool {
        self.viewer.as_ref().is_some_and(|v| v.popups_muted)
    }

    fn mute_popups(&mut self, muted: bool) {
        if let Some(viewer) = self.viewer.as_mut().filter(|v| v.stream.is_some()) {
            viewer.popups_muted = muted;
        }
    }

    pub fn stop(&mut self) {
        if let Some(viewer) = self.viewer.take() {
            let mut msg = json!({"type":"mirror.stop", "request_id":viewer.request});
            if let Some(id) = viewer.stream {
                msg["stream_id"] = json!(id);
            }
            let _ = self.tx.try_send(msg);
        }
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        if let Some(viewer) = self.viewer.take() {
            let _ = post(&viewer.events, json!({"type":"disconnected"}));
        }
    }
}

#[tauri::command]
pub fn mirror_signal(
    window: Webview,
    hub: State<'_, Shared>,
    session: String,
    frame: Value,
    events: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<(), String> {
    if window_session(window.label()) != Some(session.as_str()) {
        return Err("Jendela tidak valid.".into());
    }
    let mut hub = hub.lock().unwrap();
    let active = hub.session_mut(&session).ok_or("Sesi HP berakhir.")?;
    // Local to this viewer. Never forward the desktop preference to the phone.
    if frame["type"] == "popup.mute" {
        active.mirror.mute_popups(frame["muted"] == true);
        if active.mirror.popups_muted() {
            crate::popup::dismiss_device(window.app_handle(), &active.device);
        }
        return Ok(());
    }
    active
        .mirror
        .signal(frame, events.map(|id| id.channel_on(window)))
}

#[tauri::command]
pub async fn open_mirror(app: AppHandle, session: String) -> Result<(), String> {
    open(&app, &session)
}

pub fn open(app: &AppHandle, session: &str) -> Result<(), String> {
    let name = {
        let state = app.state::<Shared>();
        let hub = state.lock().unwrap();
        let phone = hub
            .session(session)
            .filter(|s| !s.capabilities.is_null())
            .ok_or("Hubungkan HP yang mendukung mirror.")?;
        hub.identity
            .devices
            .get(&phone.device)
            .cloned()
            .ok_or("Sesi HP berakhir.")?
    };
    show(app, session, &name).map_err(|error| error.to_string())
}

fn show(app: &AppHandle, session: &str, name: &str) -> tauri::Result<()> {
    let label = window_label(session);
    let focus = |window: tauri::WebviewWindow| {
        window.unminimize()?;
        window.set_focus()
    };
    if let Some(window) = app.get_webview_window(&label) {
        return focus(window);
    }
    let url = WebviewUrl::App(format!("mirror.html?session={session}").into());
    let window = WebviewWindowBuilder::new(app, &label, url)
        .title(format!("{name} · Hibiki Link"))
        .inner_size(410.0, 810.0)
        .min_inner_size(330.0, 360.0)
        .prevent_overflow()
        .visible(!cfg!(test))
        .decorations(false)
        .theme(Some(tauri::Theme::Dark))
        .background_color(tauri::window::Color(15, 14, 12, 255))
        .center()
        .build();
    let window = match window {
        Ok(window) => window,
        Err(error) => return app.get_webview_window(&label).map_or(Err(error), focus),
    };
    close_on_lock(&window)
}

/// Closes a window that shows phone content when Windows locks or goes to sleep.
pub fn close_on_lock(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let view = window.clone();
    window.run_on_main_thread(move || {
        let Ok(hwnd) = view.hwnd() else { return };
        // Install and remove on the owning UI thread. No app pointers cross the boundary.
        unsafe {
            if WTSRegisterSessionNotification(hwnd.0, 0) == 0
                || SetWindowSubclass(hwnd.0, Some(power_event), 1, 0) == 0
            {
                let _ = view.close();
            }
        }
    })
}

unsafe extern "system" fn power_event(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    unsafe {
        match (msg, w as u32) {
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) | (WM_POWERBROADCAST, PBT_APMSUSPEND) => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            (WM_NCDESTROY, _) => {
                WTSUnRegisterSessionNotification(hwnd);
                RemoveWindowSubclass(hwnd, Some(power_event), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_mute_follows_only_the_playing_viewer() -> anyhow::Result<()> {
        use crate::{
            pairing::{Hub, Session},
            server::Transport,
        };

        let dir = tempfile::tempdir()?;
        let shared = Hub::new(dir.path().join("test"), |_| {})?;
        let mut hub = shared.lock().unwrap();
        for (device, transport) in [("a", Transport::Wifi), ("b", Transport::Usb)] {
            let (tx, mut rx) = mpsc::channel(2);
            let ip = std::net::Ipv4Addr::LOCALHOST.into();
            let mut mirror = Mirror::new(tx, ip, transport == Transport::Usb);
            mirror
                .signal(
                    json!({"type":"mirror.start"}),
                    Some(Channel::new(|_| Ok(()))),
                )
                .unwrap();
            let start = rx.try_recv()?;
            mirror.mute_popups(true);
            assert!(!mirror.popups_muted(), "still waiting for permission");
            mirror.receive(json!({"type":"mirror.configured","request_id":start["request_id"],"stream_id":"video"}));
            hub.identity.devices.insert(device.into(), device.into());
            assert!(hub.connect(Session {
                device: device.into(),
                id: format!("session-{device}"),
                ip,
                transport,
                _stop: oneshot::channel().0,
                capabilities: Value::Null,
                battery: None,
                mirror,
            }));
        }
        assert!(hub.allows_popup("a") && hub.allows_popup("b"));
        hub.session_mut("session-a")
            .unwrap()
            .mirror
            .mute_popups(true);
        assert!(!hub.allows_popup("a") && hub.allows_popup("b"));
        hub.session_mut("session-b")
            .unwrap()
            .mirror
            .mute_popups(true);
        assert!(!hub.allows_popup("a") && !hub.allows_popup("b"));
        hub.session_mut("session-a").unwrap().mirror.stop();
        assert!(hub.allows_popup("a") && !hub.allows_popup("b"));
        hub.session_mut("session-b")
            .unwrap()
            .mirror
            .mute_popups(false);
        assert!(hub.allows_popup("b"));
        hub.disconnect("b", "session-b");
        assert!(!hub.allows_popup("b"));
        Ok(())
    }

    #[test]
    fn only_the_requested_stream_can_reach_the_viewer() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut mirror = Mirror::new(tx, "192.168.1.2".parse().unwrap(), false);
        let (events, seen) = std::sync::mpsc::channel();
        let channel = Channel::new(move |_| {
            events.send(()).unwrap();
            Ok(())
        });
        mirror
            .signal(json!({"type":"mirror.start"}), Some(channel))
            .unwrap();
        let start = rx.try_recv().unwrap();
        assert!(start.get("stream_id").is_none());
        assert!(start.get("video_token").is_none());
        let request = &start["request_id"];
        mirror.receive(json!({"type":"mirror.configured","request_id":"old","stream_id":"a"}));
        assert!(mirror.signal(json!({"type":"rtc.answer"}), None).is_err());
        mirror.receive(json!({"type":"mirror.configured","request_id":request,"stream_id":"b"}));
        mirror.receive(json!({"type":"rtc.offer","stream_id":"a"}));
        mirror.receive(json!({"type":"rtc.offer","stream_id":"b"}));
        assert_eq!(seen.try_iter().count(), 2);
        mirror.signal(json!({"type":"rtc.answer"}), None).unwrap();
        assert_eq!(rx.try_recv().unwrap()["stream_id"], "b");
        mirror
            .signal(json!({"type":"input.tap","x":0.5,"y":0.5}), None)
            .unwrap();
        assert_eq!(rx.try_recv().unwrap()["stream_id"], "b");
        for mut frame in [
            json!({"type":"input.text","editor_id":"e","text":"Halo 😊"}),
            json!({"type":"input.key","editor_id":"e","key":"enter"}),
        ] {
            mirror.signal(frame.clone(), None).unwrap();
            frame["stream_id"] = json!("b");
            assert_eq!(rx.try_recv().unwrap(), frame);
        }
        assert!(
            mirror
                .signal(json!({"type":"input.unknown"}), None)
                .is_err()
        );
        mirror.receive(json!({"type":"control.granted","stream_id":"a"}));
        mirror.receive(json!({"type":"control.granted","stream_id":"b"}));
        assert_eq!(seen.try_iter().count(), 1);
        mirror.signal(json!({"type":"rtc.ice","candidate":{"candidate":"candidate:1 1 udp 100 abc.local 18912 typ host"}}), None).unwrap();
        assert_eq!(
            rx.try_recv().unwrap()["candidate"]["candidate"],
            "candidate:1 1 udp 100 192.168.1.2 18912 typ host"
        );
        mirror.stop();
        mirror.stop();
        assert!(
            mirror
                .signal(json!({"type":"input.text","text":"stale"}), None)
                .is_err()
        );
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"type":"mirror.stop","request_id":request,"stream_id":"b"})
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn usb_video_socket_needs_the_current_token_once() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut mirror = Mirror::new(tx, "127.0.0.1".parse().unwrap(), true);
        let channel = || Channel::new(|_| Ok(()));
        mirror
            .signal(json!({"type":"mirror.start"}), Some(channel()))
            .unwrap();
        let old = rx.try_recv().unwrap()["video_token"].clone();
        mirror
            .signal(json!({"type":"mirror.start"}), Some(channel()))
            .unwrap();
        assert_eq!(rx.try_recv().unwrap()["type"], "mirror.stop");
        let start = rx.try_recv().unwrap();
        let token = start["video_token"].as_str().unwrap();
        assert!(mirror.video("a", old.as_str().unwrap()).is_none());
        // The video socket may open before mirror.configured names the stream.
        let (_, mut open) = mirror.video("a", token).unwrap();
        assert!(mirror.video("a", token).is_none());
        mirror.receive(
            json!({"type":"mirror.configured","request_id":start["request_id"],"stream_id":"a"}),
        );
        mirror
            .signal(json!({"type":"mirror.keyframe"}), None)
            .unwrap();
        assert_eq!(rx.try_recv().unwrap()["stream_id"], "a");
        assert!(
            open.try_recv()
                .is_err_and(|e| e == oneshot::error::TryRecvError::Empty)
        );
        mirror.stop();
        assert!(
            open.try_recv()
                .is_err_and(|e| e == oneshot::error::TryRecvError::Closed)
        );
    }
}
