use serde_json::{Value, json};
use std::{
    ffi::c_void,
    ptr,
    sync::{Mutex, Once},
};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, Webview, WebviewUrl, WebviewWindowBuilder,
};
use tokio::sync::Notify;
use windows_sys::Win32::{
    Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT},
    UI::{
        Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, SHQueryUserNotificationState},
        WindowsAndMessaging::{SPI_GETMESSAGEDURATION, SystemParametersInfoW},
    },
};

use crate::{dashboard, mirror, pairing::Shared, toast::Toast};

// Hibiki Link's own notification popup, drawn from the Stitch design. Unlike a Windows toast it
// lives only in this process and never reaches the lock screen, so it may show the message the
// phone chose to send. It holds no copy: it reads the row from the in-memory inbox.

pub const LABEL: &str = "popup";
// Multiples of 4 stay whole pixels at 125, 150 and 175% scale. A fractional height lets
// WebView2 round up past the window and clip the card's bottom border.
const WIDTH: f64 = 396.0;
const HEIGHT: f64 = 180.0;
const MARGIN: f64 = 12.0;

#[derive(Default)]
pub struct Popup {
    slot: Mutex<Slot>,
    // A single task builds and closes the window: Tauri lets two concurrent builds of one
    // label both succeed, which would leave an orphan window on screen.
    wake: Notify,
    worker: Once,
}

#[derive(Default)]
struct Slot {
    quiet: bool,
    // (device, notification_key)
    shown: Option<(String, String)>,
    // Counts alerts, so the page restarts its countdown only for a new one.
    serial: u64,
    // We asked the window to close. Otherwise its Destroyed event means a lock or sleep.
    closing: bool,
}

impl Popup {
    pub fn quiet(&self) -> bool {
        self.slot.lock().unwrap().quiet
    }
}

pub fn set_quiet(app: &AppHandle, quiet: bool) {
    let popup = app.state::<Popup>();
    let mut slot = popup.slot.lock().unwrap();
    slot.quiet = quiet;
    if quiet && slot.shown.take().is_some() {
        drop(slot);
        wake(app);
    }
}

fn showing(slot: &Slot, device: &str, key: Option<&str>) -> bool {
    slot.shown
        .as_ref()
        .is_some_and(|(d, k)| d == device && key.is_none_or(|key| key == k))
}

pub fn dismiss_device(app: &AppHandle, device: &str) {
    let popup = app.state::<Popup>();
    let mut slot = popup.slot.lock().unwrap();
    if showing(&slot, device, None) {
        slot.shown = None;
        drop(slot);
        wake(app);
    }
}

// Like a toast, stay quiet in full screen, presentation mode, quiet time or while Windows is locked.
fn accepts() -> bool {
    let mut state = 0;
    // SAFETY: the out pointer is a live local.
    let failed = unsafe { SHQueryUserNotificationState(&mut state) } != 0;
    failed || matches!(state, QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP)
}

// Windows' "Show notifications for" accessibility setting, in seconds.
fn duration_ms() -> u32 {
    let mut seconds = 0u32;
    // SAFETY: SPI_GETMESSAGEDURATION writes one ULONG into the local.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETMESSAGEDURATION,
            0,
            (&mut seconds as *mut u32).cast::<c_void>(),
            0,
        )
    };
    if ok == 0 || seconds == 0 { 5 } else { seconds }.saturating_mul(1000)
}

/// Called by the toast worker, in inbox order and without the hub locked. `allowed` is the
/// Windows setting for Hibiki Link notifications.
pub fn notify(app: &AppHandle, device: &str, action: &Toast, allowed: bool) {
    let Some(popup) = app.try_state::<Popup>() else {
        return;
    };
    // An edit to a chat is usually a new message. Other edits (progress, media) stay silent.
    let alert = matches!(action, Toast::Show { update, chat, .. } if !update || *chat)
        && allowed
        && accepts();
    // Lock in the same order as mirror_signal so a mute cannot miss a new popup.
    let Some(shared) = app.try_state::<Shared>() else {
        return;
    };
    let hub = alert.then(|| shared.lock().unwrap());
    if hub.as_ref().is_some_and(|h| !h.allows_popup(device)) {
        return;
    }
    let mut slot = popup.slot.lock().unwrap();
    drop(hub);
    if slot.quiet {
        return;
    }
    match action {
        Toast::Show { key, .. } if alert => {
            slot.serial += 1;
            slot.shown = Some((device.into(), key.clone()));
        }
        Toast::Remove(key) if showing(&slot, device, Some(key)) => slot.shown = None,
        Toast::Clear if showing(&slot, device, None) => slot.shown = None,
        // The row on screen may have changed. Otherwise there is nothing to do.
        _ if showing(&slot, device, None) => {}
        _ => return,
    }
    drop(slot);
    if alert {
        // The silent toast plays no sound, so play the notification sound of the user's scheme.
        // SAFETY: a static wide string; SND_ASYNC copies nothing after return.
        unsafe {
            PlaySoundW(
                windows_sys::w!("Notification.Default"),
                ptr::null_mut(),
                SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
    wake(app);
}

// Wakes the window task. Wakes that arrive while it works fold into one more pass.
fn wake(app: &AppHandle) {
    let popup = app.state::<Popup>();
    popup.worker.call_once(|| {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let popup = app.state::<Popup>();
            loop {
                popup.wake.notified().await;
                if let Err(error) = sync(&app) {
                    eprintln!("Gagal menampilkan popup notifikasi Hibiki Link: {error}");
                }
            }
        });
    });
    popup.wake.notify_one();
}

/// What the popup page renders, or None when nothing should be on screen.
fn view(app: &AppHandle) -> Option<Value> {
    let (device, key, serial) = {
        let popup = app.state::<Popup>();
        let slot = popup.slot.lock().unwrap();
        let (device, key) = slot.shown.clone()?;
        (device, key, slot.serial)
    };
    // A panic here would end the window task for the session, so never assume the hub.
    let hub = app.try_state::<Shared>()?;
    let hub = hub.lock().ok()?;
    let item = hub.inboxes.get(&device)?.item(&key)?;
    let session = hub.sessions.get(&device)?;
    Some(json!({
        "serial": serial,
        "name": hub.identity.devices.get(&device)?,
        "transport": session.transport,
        "mirror": !session.capabilities.is_null(),
        "duration_ms": duration_ms(),
        "item": item,
    }))
}

// Runs only on the window task. Every change wakes it, so the window exists exactly while
// there is a row to show.
fn sync(app: &AppHandle) -> tauri::Result<()> {
    let show = view(app).is_some();
    let Some(window) = app.get_webview_window(LABEL) else {
        return if show { open(app) } else { Ok(()) };
    };
    let popup = app.state::<Popup>();
    let mut slot = popup.slot.lock().unwrap();
    if slot.closing {
        // closed() wakes the task again once the window is gone.
        return Ok(());
    }
    if show {
        drop(slot);
        return app.emit_to(LABEL, "popup-changed", ());
    }
    slot.closing = true;
    drop(slot);
    window
        .close()
        .inspect_err(|_| popup.slot.lock().unwrap().closing = false)
}

fn open(app: &AppHandle) -> tauri::Result<()> {
    let Some(monitor) = app.primary_monitor()? else {
        return Ok(());
    };
    // Bottom right of the primary screen, above the taskbar, where Windows puts its toasts.
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let margin = (MARGIN * scale).round() as i32;
    let corner = |width: u32, height: u32| {
        PhysicalPosition::new(
            area.position.x + area.size.width as i32 - width as i32 - margin,
            area.position.y + area.size.height as i32 - height as i32 - margin,
        )
    };
    let start = corner((WIDTH * scale) as u32, (HEIGHT * scale) as u32).to_logical::<f64>(scale);
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("popup.html".into()))
        .title("Notifikasi Hibiki Link")
        .inner_size(WIDTH, HEIGHT)
        .position(start.x, start.y)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Shown without taking focus, and clicks do not take it either: typing goes on elsewhere.
        .focused(false)
        .focusable(false)
        .theme(Some(tauri::Theme::Dark))
        .build()?;
    // A close that raced a lock or sleep never got its Destroyed. Any earlier window is gone
    // by now, since Tauri drops it from the map in the same dispatch that runs closed().
    app.state::<Popup>().slot.lock().unwrap().closing = false;
    // The start position assumed the primary screen's scale. Nothing has been painted yet.
    let placed = window
        .outer_size()
        .and_then(|size| window.set_position(corner(size.width, size.height)))
        .and_then(|()| mirror::close_on_lock(&window));
    if placed.is_err() {
        // Give up on this alert rather than leave a stray window on screen.
        let popup = app.state::<Popup>();
        let mut slot = popup.slot.lock().unwrap();
        slot.shown = None;
        slot.closing = true;
        drop(slot);
        let _ = window.close();
    }
    placed
}

/// The window is gone. If we closed it, show a row that arrived meanwhile. Otherwise Windows
/// locked or went to sleep: forget the row it showed.
pub fn closed(app: &AppHandle) {
    let Some(popup) = app.try_state::<Popup>() else {
        return;
    };
    let mut slot = popup.slot.lock().unwrap();
    if std::mem::take(&mut slot.closing) {
        if slot.shown.is_some() {
            drop(slot);
            wake(app);
        }
    } else {
        slot.shown = None;
    }
}

#[tauri::command]
pub fn popup_notification(app: AppHandle, webview: Webview) -> Value {
    if webview.label() != LABEL {
        return Value::Null;
    }
    view(&app).unwrap_or_default()
}

/// The page asks to close the popup it shows, and with `open` to open that phone's mirror.
#[tauri::command]
pub async fn popup_action(
    app: AppHandle,
    webview: Webview,
    serial: u64,
    open: bool,
) -> Result<(), String> {
    if webview.label() != LABEL {
        return Err("Jendela tidak valid.".into());
    }
    let device = {
        let popup = app.state::<Popup>();
        let mut slot = popup.slot.lock().unwrap();
        // A newer notification has replaced the one the user acted on.
        if slot.serial != serial {
            return Ok(());
        }
        slot.shown.take().map(|(device, _)| device)
    };
    wake(&app);
    if open && let Some(device) = device {
        let session = {
            let hub = app.state::<Shared>();
            let hub = hub.lock().unwrap();
            hub.sessions.get(&device).map(|s| s.id.clone())
        };
        if session.is_none_or(|id| mirror::open(&app, &id).is_err()) {
            dashboard::open(&app);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pairing::Hub, pairing::Session, server::Transport};
    use anyhow::{Result, ensure};
    use std::{
        net::Ipv4Addr,
        sync::{Arc, mpsc},
        time::{Duration, Instant, SystemTime},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT},
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
                SendInput,
            },
            WindowsAndMessaging::{
                EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetCursorPos, GetWindowLongPtrW,
                GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, SetCursorPos,
                WS_EX_NOACTIVATE, WS_EX_TOPMOST, WindowFromPoint,
            },
        },
    };

    // Every popup window of this process, also one Tauri no longer tracks.
    fn popups() -> usize {
        unsafe extern "system" fn count(hwnd: HWND, total: LPARAM) -> windows_sys::core::BOOL {
            let mut pid = 0;
            let mut title = [0u16; 64];
            // SAFETY: EnumWindows passes a live window and our counter.
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
                let len = GetWindowTextW(hwnd, title.as_mut_ptr(), 64).max(0) as usize;
                if pid == std::process::id()
                    && String::from_utf16_lossy(&title[..len]) == "Notifikasi Hibiki Link"
                {
                    *(total as *mut usize) += 1;
                }
            }
            1
        }
        let mut total = 0usize;
        // SAFETY: the callback only writes the local counter during this call.
        unsafe { EnumWindows(Some(count), &mut total as *mut usize as LPARAM) };
        total
    }

    const BODY: &str = "File revisi desain sudah masuk ya, tolong cek sebelum jam 3 sore.";

    fn frame(data: Value) -> crate::inbox::Frame {
        let mut data = data;
        for (key, value) in [
            ("v", json!(1)),
            ("session_id", json!("s1")),
            ("epoch", json!("e1")),
        ] {
            data[key] = value;
        }
        serde_json::from_value(data).unwrap()
    }

    fn upsert(sequence: u64, key: &str) -> crate::inbox::Frame {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        frame(
            json!({"type":"notification.upsert","sequence":sequence,"event_id":format!("e{sequence}"),
            "notification_key":key,"package":"com.whatsapp","app":"WhatsApp","title":"Budi Santoso",
            "body":BODY,"chat":true,"posted_at_ms":now.as_millis() as u64}),
        )
    }

    fn click(x: i32, y: i32) {
        let button = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [button(MOUSEEVENTF_LEFTDOWN), button(MOUSEEVENTF_LEFTUP)];
        let mut saved = POINT { x: 0, y: 0 };
        // SAFETY: plain Win32 calls with live locals; the cursor is put back afterwards.
        unsafe {
            GetCursorPos(&mut saved);
            SetCursorPos(x, y);
            SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32);
            std::thread::sleep(Duration::from_millis(150));
            SetCursorPos(saved.x, saved.y);
        }
    }

    #[allow(deprecated)]
    fn wait(
        app: &mut tauri::App,
        what: &str,
        mut done: impl FnMut(&AppHandle) -> bool,
    ) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            app.run_iteration(|_, _| {});
            std::thread::sleep(Duration::from_millis(10));
            if done(app.handle()) {
                return Ok(());
            }
        }
        anyhow::bail!("timed out: {what}")
    }

    #[test]
    #[ignore = "shows the popup on this desktop, plays the notification sound and clicks it with the mouse; build the frontend and enable custom-protocol"]
    fn popup_shows_the_row_without_focus_and_closes() -> Result<()> {
        ensure!(
            cfg!(feature = "custom-protocol"),
            "build frontend and enable custom-protocol"
        );
        ensure!(
            accepts(),
            "Windows is in quiet mode (full screen, presentation or Do Not Disturb)"
        );
        let dir = tempfile::tempdir()?;
        let shared = Hub::new(dir.path().join("test"), |_| {})?;
        let mut app = crate::builder()
            .any_thread()
            .manage(shared.clone())
            .build(tauri::generate_context!())?;
        let handle = app.handle().clone();
        let (notifier, actions) = mpsc::channel();
        let (stop, _stopped) = tokio::sync::oneshot::channel();
        let (signals, _) = tokio::sync::mpsc::channel(1);
        {
            let mut hub = shared.lock().unwrap();
            hub.identity
                .devices
                .insert("phone".into(), "Poco X6 Pro".into());
            hub.notify_toast = Some(Arc::new(move |device, action| {
                notifier.send((device.to_owned(), action)).unwrap();
            }));
            let ip = Ipv4Addr::LOCALHOST.into();
            assert!(hub.connect(Session {
                device: "phone".into(),
                id: "s1".into(),
                ip,
                transport: Transport::Usb,
                _stop: stop,
                battery: None,
                capabilities: Value::Null,
                mirror: crate::mirror::Mirror::new(signals, ip, true),
            }));
        }
        let receive = |data: crate::inbox::Frame| {
            let mut hub = shared.lock().unwrap();
            let inbox = hub.inboxes.get_mut("phone").unwrap();
            inbox.receive("s1", data).unwrap();
            drop(hub);
            for (device, action) in actions.try_iter() {
                notify(&handle, &device, &action, true);
            }
        };
        // The callback comes back through the event loop, so poll it between iterations.
        let (tx, rx) = mpsc::channel::<String>();
        let read = move |window: &tauri::WebviewWindow| {
            let tx = tx.clone();
            let _ = window.eval_with_callback(
                r#"(() => {
                    const text = id => document.getElementById(id).textContent;
                    const close = document.querySelector(".actions [data-close]").getBoundingClientRect();
                    return {hidden: document.getElementById("card").hidden, sender: text("sender"),
                      message: text("message"), source: text("source-name"), app: text("app-name"),
                      appHidden: document.getElementById("app-name").hidden, open: text("open-label"),
                      time: text("time"), x: close.x + close.width / 2, y: close.y + close.height / 2,
                      scale: devicePixelRatio, width: innerWidth, height: innerHeight,
                      overflow: document.getElementById("card").scrollHeight - document.getElementById("card").clientHeight};
                })()"#,
                move |result| {
                    let _ = tx.send(result);
                },
            );
        };

        receive(frame(
            json!({"type":"notification.snapshot","sequence":0,"snapshot_id":"snap",
            "part":0,"parts":1,"access":true,"enabled":true,"items":[]}),
        ));
        let alerted = Instant::now();
        receive(upsert(1, "k1"));
        let mut page = Value::Null;
        let mut asked = Instant::now();
        wait(&mut app, "popup renders the row", |app| {
            let Some(window) = app.get_webview_window(LABEL) else {
                return false;
            };
            if let Ok(result) = rx.try_recv() {
                page = serde_json::from_str(&result).unwrap_or_default();
            }
            if asked.elapsed() > Duration::from_millis(50) {
                asked = Instant::now();
                read(&window);
            }
            page["hidden"] == false
        })?;
        println!(
            "popup rendered {} ms after the upsert: {page}",
            alerted.elapsed().as_millis()
        );
        assert_eq!(popups(), 1, "more than one popup window");
        assert_eq!(page["sender"], "Budi Santoso");
        assert_eq!(page["message"], BODY);
        assert_eq!(page["source"], "Poco X6 Pro · USB");
        assert_eq!(page["app"], "WhatsApp");
        assert_eq!(page["appHidden"], false);
        assert_eq!(page["time"], "Baru saja");
        // No mirror capabilities: the primary action opens the dashboard.
        assert_eq!(page["open"], "Buka Hibiki Link");
        assert_eq!(
            page["overflow"], 0,
            "the card is clipped, so the countdown is hidden"
        );

        let window = handle.get_webview_window(LABEL).unwrap();
        let hwnd = window.hwnd()?.0;
        // SAFETY: reads the style of our own live window.
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        assert!(unsafe { IsWindowVisible(hwnd) } != 0);
        assert_eq!(
            style & (WS_EX_NOACTIVATE | WS_EX_TOPMOST),
            WS_EX_NOACTIVATE | WS_EX_TOPMOST
        );
        assert!(!window.is_focused()?, "the popup took focus when shown");
        let monitor = handle.primary_monitor()?.unwrap();
        let area = monitor.work_area();
        let (position, size) = (window.outer_position()?, window.outer_size()?);
        let margin = (MARGIN * monitor.scale_factor()).round() as i32;
        assert_eq!(
            position.x + size.width as i32,
            area.position.x + area.size.width as i32 - margin
        );
        assert_eq!(
            position.y + size.height as i32,
            area.position.y + area.size.height as i32 - margin
        );

        // A real click on Tutup, only once the point is known to be on the popup.
        let inner = window.inner_position()?;
        let scale = page["scale"].as_f64().unwrap();
        let (x, y) = (
            inner.x + (page["x"].as_f64().unwrap() * scale) as i32,
            inner.y + (page["y"].as_f64().unwrap() * scale) as i32,
        );
        // SAFETY: hit-tests a screen point.
        let hit = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        ensure!(hit == hwnd, "another window covers the popup");
        click(x, y);
        wait(&mut app, "Tutup closes the popup", |app| {
            app.get_webview_window(LABEL).is_none() && popups() == 0
        })?;
        assert!(handle.state::<Popup>().slot.lock().unwrap().shown.is_none());
        assert!(handle.get_webview_window("dashboard").is_none());

        // The phone dismisses the notification while it is on screen.
        let alerted = Instant::now();
        receive(upsert(2, "k2"));
        wait(&mut app, "second popup", |app| {
            app.get_webview_window(LABEL).is_some()
        })?;
        println!(
            "second popup window {} ms after the upsert",
            alerted.elapsed().as_millis()
        );
        receive(frame(
            json!({"type":"notification.remove","sequence":3,"event_id":"e3",
            "notification_key":"k2"}),
        ));
        wait(&mut app, "removal closes the popup", |app| {
            app.get_webview_window(LABEL).is_none() && popups() == 0
        })?;
        set_quiet(&handle, true);
        receive(upsert(4, "k4"));
        assert!(view(&handle).is_none());
        assert!(shared.lock().unwrap().inboxes["phone"].item("k4").is_some());
        set_quiet(&handle, false);
        assert!(view(&handle).is_none(), "do not replay muted notifications");
        Ok(())
    }
}
