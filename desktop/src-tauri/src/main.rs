#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dashboard;
mod identity;
mod inbox;
mod mirror;
mod pairing;
mod popup;
mod relay;
mod server;
mod toast;
mod tray;
mod usb;
use tauri::{Emitter, Manager, RunEvent};

fn builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .manage(popup::Popup::default())
        .invoke_handler(tauri::generate_handler![
            pairing::pairing,
            inbox::notifications,
            mirror::open_mirror,
            mirror::mirror_signal,
            popup::popup_notification,
            popup::popup_action
        ])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) && window.label() == popup::LABEL {
                popup::closed(window.app_handle());
            } else if matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(hub) = window.try_state::<pairing::Shared>()
            {
                let mut hub = hub.lock().unwrap();
                if window.label() == "dashboard" {
                    hub.cancel();
                } else if let Some(id) = mirror::window_session(window.label())
                    && let Some(s) = hub.session_mut(id)
                {
                    s.mirror.stop();
                }
            }
        })
}

fn main() -> tauri::Result<()> {
    let app = builder()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            dashboard::open(app);
        }))
        .setup(|app| {
            tray::install(app)?;
            let handle = app.handle().clone();
            let hub = pairing::Hub::new(
                app.path().app_local_data_dir()?.join("wifi.dpapi"),
                move |_| {
                    let _ = handle.emit("pairing-changed", ());
                },
            )?;
            hub.lock().unwrap().notify_toast = Some(toast::worker(app.handle().clone()));
            pairing::Hub::resume(&hub);
            usb::start(&hub);
            relay::start(&hub);
            app.manage(hub);
            Ok(())
        })
        .build(tauri::generate_context!())?;

    app.run(|app, event| match event {
        // Menutup jendela terakhir tidak boleh menghentikan tray.
        // Perintah Keluar memanggil app.exit(0), sehingga code berisi Some(0).
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            tauri::async_runtime::block_on(usb::cleanup(&app.state::<pairing::Shared>()))
        }
        _ => {}
    });
    Ok(())
}
