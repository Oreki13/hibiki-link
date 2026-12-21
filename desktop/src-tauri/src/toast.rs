use std::{
    sync::{Arc, mpsc},
    thread,
};
use tauri::{AppHandle, Emitter};
use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager as Manager,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use crate::identity::fingerprint;

fn register(id: &str) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{id}"))?;
    key.set_value("DisplayName", &"Hibiki Link")
}

pub enum Toast {
    Show {
        key: String,
        update: bool,
        chat: bool,
    },
    Remove(String),
    Clear,
    Refresh,
}

pub type Notify = Arc<dyn Fn(&str, Toast) + Send + Sync>;

// The system notification center can outlive our process and appear on a lock
// screen. Only the in-memory dashboard and popup may display message content.
// The popup alerts on screen, so this toast only leaves a silent record.
fn apply(app: &HSTRING, device: &str, action: Toast) -> windows::core::Result<()> {
    let tag = |key: &str| HSTRING::from(&fingerprint(key.as_bytes())[..16]);
    let group = tag(device);
    match action {
        Toast::Show { key, .. } => {
            let xml = XmlDocument::new()?;
            xml.LoadXml(&HSTRING::from(r#"<toast><visual><binding template="ToastGeneric"><text>Notifikasi dari HP</text><text>Buka Hibiki Link untuk melihat notifikasi.</text></binding></visual></toast>"#))?;
            let toast = ToastNotification::CreateToastNotification(&xml)?;
            toast.SetTag(&tag(&key))?;
            toast.SetGroup(&group)?;
            toast.SetSuppressPopup(true)?;
            Manager::CreateToastNotifierWithId(app)?.Show(&toast)
        }
        Toast::Remove(key) => Manager::History()?.RemoveGroupedTagWithId(&tag(&key), &group, app),
        Toast::Clear => Manager::History()?.RemoveGroupWithId(&group, app),
        Toast::Refresh => Ok(()),
    }
}

// Off by the user in Windows Settings > Notifications. An unknown answer allows.
fn allowed(app: &HSTRING) -> bool {
    Manager::CreateToastNotifierWithId(app)
        .and_then(|notifier| notifier.Setting())
        .map_or(true, |setting| setting == NotificationSetting::Enabled)
}

pub fn worker(handle: AppHandle) -> Notify {
    // Room for a snapshot that removes a full inbox (512 rows) and its Refresh.
    let (tx, rx) = mpsc::sync_channel::<(String, Toast)>(1024);
    let id = handle.config().identifier.clone();
    let popup = handle.clone();
    thread::spawn(move || {
        // SAFETY: this dedicated thread owns one balanced WinRT initialization.
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let app = HSTRING::from(&id);
        let _ = register(&id);
        let _ = Manager::History().and_then(|history| history.ClearWithId(&app));
        for (device, action) in rx {
            // The popup sees changes in inbox order, without the hub locked.
            let allowed = matches!(action, Toast::Show { .. }) && allowed(&app);
            crate::popup::notify(&popup, &device, &action, allowed);
            if apply(&app, &device, action).is_err() {
                eprintln!("Windows tidak dapat memperbarui toast Hibiki Link.");
            }
        }
        unsafe {
            RoUninitialize();
        }
    });
    Arc::new(move |device, action| {
        if matches!(action, Toast::Refresh | Toast::Clear) {
            let _ = handle.emit("notifications-changed", ());
        }
        let _ = tx.try_send((device.to_owned(), action));
    })
}

#[test]
#[ignore = "registers Hibiki Link and checks a silent toast on Windows"]
fn windows_silent_toast() -> anyhow::Result<()> {
    // SAFETY: this test runs on its own thread with balanced WinRT initialization.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let id = "dev.gunzho.hibiki";
    register(id)?;
    let app = HSTRING::from(id);
    let key = crate::pairing::nonce();
    let tag = HSTRING::from(&fingerprint(key.as_bytes())[..16]);
    let present = || -> windows::core::Result<bool> {
        let history = Manager::History()?.GetHistoryWithId(&app)?;
        for index in 0..history.Size()? {
            if history.GetAt(index)?.Tag()? == tag {
                return Ok(true);
            }
        }
        Ok(false)
    };
    assert!(
        allowed(&app),
        "Hibiki Link notifications are off in Windows Settings"
    );
    apply(
        &app,
        "test-device",
        Toast::Show {
            key: key.clone(),
            update: true,
            chat: false,
        },
    )?;
    thread::sleep(std::time::Duration::from_millis(1200));
    let found = present();
    apply(&app, "test-device", Toast::Remove(key))?;
    thread::sleep(std::time::Duration::from_millis(400));
    let removed = !present()?;
    unsafe {
        RoUninitialize();
    }
    assert!(found? && removed);
    Ok(())
}
