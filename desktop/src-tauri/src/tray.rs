use tauri::{
    App, AppHandle, Manager,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{dashboard, mirror, pairing, popup, server::Transport};

mod draw;
mod native;

enum Row {
    Header(usize),
    Section,
    Devices,
    Phone {
        name: String,
        transport: &'static str,
        battery: Option<(u8, bool)>,
        session: Option<String>,
        active: bool,
    },
    Quiet(bool),
    Dashboard,
    Pair,
    Settings,
    Quit,
}

impl Row {
    fn label(&self) -> &str {
        match self {
            Self::Header(_) => "Hibiki Link",
            Self::Section => "PERANGKAT TERHUBUNG",
            Self::Devices => "HP belum terhubung · Lihat perangkat",
            Self::Phone { name, .. } => name,
            Self::Quiet(_) => "Jangan Ganggu",
            Self::Dashboard => "Buka Hibiki Link",
            Self::Pair => "Pairing Perangkat Baru",
            Self::Settings => "Pengaturan",
            Self::Quit => "Keluar dari Hibiki Link",
        }
    }

    fn enabled(&self) -> bool {
        !matches!(
            self,
            Self::Header(_) | Self::Section | Self::Phone { session: None, .. }
        )
    }
}

fn rows(hub: &pairing::Hub, quiet: bool) -> Vec<Row> {
    let mut rows = vec![Row::Header(hub.sessions.len()), Row::Section];
    if hub.sessions.is_empty() {
        rows.push(Row::Devices);
    }
    for phone in hub.sessions.values() {
        rows.push(Row::Phone {
            name: hub
                .identity
                .devices
                .get(&phone.device)
                .cloned()
                .unwrap_or_else(|| "HP".into()),
            transport: match phone.transport {
                Transport::Usb => "USB",
                Transport::Relay => "Internet",
                _ => "Wi-Fi",
            },
            battery: phone.battery.as_ref().map(|b| (b.level, b.charging)),
            session: (!phone.capabilities.is_null()).then(|| phone.id.clone()),
            active: phone.mirror.active(),
        });
    }
    rows.extend([
        Row::Quiet(quiet),
        Row::Dashboard,
        Row::Pair,
        Row::Settings,
        Row::Quit,
    ]);
    rows
}

fn show(app: &AppHandle, x: i32, y: i32) {
    let quiet = app.state::<popup::Popup>().quiet();
    let hub = app.state::<pairing::Shared>();
    let rows = rows(&hub.lock().unwrap(), quiet);
    match native::show(&rows, x, y) {
        Some(Row::Dashboard) => dashboard::open(app),
        Some(Row::Pair) => dashboard::open_page(app, "perangkat"),
        Some(Row::Settings) => dashboard::open_page(app, "pengaturan"),
        Some(Row::Devices) => dashboard::open_page(app, "daftar-perangkat"),
        Some(Row::Phone {
            session: Some(id), ..
        }) => {
            if mirror::open(app, id).is_err() {
                dashboard::open_page(app, "daftar-perangkat");
            }
        }
        Some(Row::Quiet(on)) => popup::set_quiet(app, !on),
        Some(Row::Quit) => app.exit(0),
        _ => {}
    }
}

pub fn install(app: &App) -> tauri::Result<()> {
    let icon = app
        .default_window_icon()
        .expect("Ikon Hibiki Link wajib tersedia");
    TrayIconBuilder::new()
        .icon(icon.clone())
        .tooltip("Hibiki Link")
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                let app = tray.app_handle();
                match button {
                    MouseButton::Left => dashboard::open(app),
                    MouseButton::Right => {
                        // TrackPopupMenu runs its own loop. Leave the Tauri event loop free.
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            show(&app, position.x as i32, position.y as i32)
                        });
                    }
                    _ => {}
                }
            }
        })
        .build(app)?;
    Ok(())
}

#[test]
fn menu_tracks_connected_phones_and_mirror_readiness() -> anyhow::Result<()> {
    use pairing::{Battery, Hub, Session};
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let mut hub = shared.lock().unwrap();
    assert!(matches!(
        rows(&hub, false).as_slice(),
        [
            Row::Header(0),
            Row::Section,
            Row::Devices,
            Row::Quiet(false),
            ..
        ]
    ));

    for (id, transport) in [("a", Transport::Usb), ("b", Transport::Wifi)] {
        let ip = std::net::Ipv4Addr::LOCALHOST.into();
        let usb = transport == Transport::Usb;
        hub.identity.devices.insert(id.into(), format!("HP {id}"));
        assert!(hub.connect(Session {
            device: id.into(),
            id: format!("{id}1"),
            ip,
            transport,
            _stop: tokio::sync::oneshot::channel().0,
            capabilities: if usb {
                serde_json::json!({})
            } else {
                serde_json::Value::Null
            },
            battery: usb.then_some(Battery {
                level: 84,
                charging: true
            }),
            mirror: mirror::Mirror::new(tokio::sync::mpsc::channel(1).0, ip, usb),
        }));
    }
    let menu = rows(&hub, true);
    assert!(matches!(menu.as_slice(), [
        Row::Header(2), Row::Section,
        Row::Phone {session: Some(id), transport: "USB", battery: Some((84, true)), ..},
        Row::Phone {session: None, transport: "Wi-Fi", battery: None, ..},
        Row::Quiet(true), ..
    ] if id == "a1"));
    assert!(menu[2].enabled() && !menu[3].enabled());
    hub.disconnect("a", "a1");
    assert_eq!(rows(&hub, true)[2].label(), "HP b");
    Ok(())
}
