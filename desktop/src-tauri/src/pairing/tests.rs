use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fs;

#[test]
fn one_use_expiry_replacement_and_denial() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let mut h = shared.lock().unwrap();
    let ip = Ipv4Addr::LOCALHOST;
    let (_, pin) = h.identity.server(ip.to_string())?;
    h.issue(ip, &pin)?;
    let old = h.invite.as_ref().unwrap().token.clone();
    h.issue(ip, &pin)?;
    assert!(h.claim(&old, "A".into()).is_err());
    let token = h.invite.as_ref().unwrap().token.clone();
    let (id, code, _, answer) = h.claim(&token, "B".into())?;
    assert_eq!(code.len(), 6);
    assert!(h.claim(&token, "A".into()).is_err());
    assert!(h.identity.devices.is_empty());
    assert!(h.finish(&id, "device").is_err());
    h.apply(
        &shared,
        Action::Decide {
            id: id.clone(),
            approve: false,
        },
    )?;
    assert!(answer.has_changed().is_err());
    assert!(h.finish(&id, "device").is_err());
    h.issue(ip, &pin)?;
    let invite = h.invite.as_mut().unwrap();
    invite.deadline = Instant::now();
    let expired = invite.token.clone();
    assert!(h.claim(&expired, "C".into()).is_err());
    assert!(Identity::load(&h.path)?.devices.is_empty());
    Ok(())
}

#[test]
fn protected_storage_and_revocation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test");
    let shared = Hub::new(path.clone(), |_| {})?;
    let mut h = shared.lock().unwrap();
    let (_, pin) = h.identity.server("192.168.1.1".into())?;
    h.persist(|store| {
        store.devices.insert("id".into(), "Phone".into());
    })?;
    assert!(!fs::read(&path)?.windows(5).any(|w| w == b"Phone"));
    let stored = Identity::load(&path)?;
    assert_eq!(stored.server("192.168.1.2".into())?.1, pin);
    assert_eq!(stored.devices["id"], "Phone");
    h.revoke("id")?;
    assert!(Identity::load(&path)?.devices.is_empty());
    // Away from home nothing listens on the saved address. Other changes must not erase it.
    let home = Some(Ipv4Addr::new(192, 168, 1, 5));
    h.persist(|store| store.address = home)?;
    h.apply(
        &shared,
        Action::Relay {
            url: "relay.contoh.com".into(),
        },
    )?;
    let stored = Identity::load(&path)?;
    assert_eq!(stored.address, home);
    assert!(stored.relay.is_some());
    Ok(())
}

#[test]
fn reconnect_and_revocation_keep_the_other_phone_and_its_inbox() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let mut hub = shared.lock().unwrap();
    hub.persist(|identity| {
        identity
            .devices
            .extend([("a".into(), "A".into()), ("b".into(), "B".into())]);
    })?;
    let cleared = Arc::new(Mutex::new(Vec::new()));
    let recorded = cleared.clone();
    hub.notify_toast = Some(Arc::new(move |device, action| {
        if matches!(action, crate::toast::Toast::Clear) {
            recorded.lock().unwrap().push(device.to_owned());
        }
    }));

    let phone = |device: &str, id: &str| {
        let (stop, stopped) = oneshot::channel();
        let (signals, _) = tokio::sync::mpsc::channel(1);
        let ip = Ipv4Addr::LOCALHOST.into();
        (
            Session {
                device: device.into(),
                id: id.into(),
                ip,
                transport: Transport::Wifi,
                _stop: stop,
                battery: None,
                capabilities: Value::Null,
                mirror: crate::mirror::Mirror::new(signals, ip, false),
            },
            stopped,
        )
    };
    let (a, mut a_stopped) = phone("a", "a1");
    let (b, mut b_stopped) = phone("b", "b1");
    assert!(hub.connect(a) && hub.connect(b));
    for (device, session, sequence) in [("a", "a1", 1), ("b", "b1", 2)] {
        hub.inboxes.get_mut(device).unwrap().receive(session, serde_json::from_value(json!({
            "v":1, "type":"notification.snapshot", "session_id":session, "epoch":"epoch",
            "sequence":sequence, "snapshot_id":"initial", "part":0, "parts":1,
            "enabled":true, "access":true, "items":[{"notification_key":"same-key",
            "package":"test.app", "app":"Test", "title":"Uji", "body":device, "chat":false, "posted_at_ms":sequence}]
        }))?)?;
    }
    let view = Inbox::combined(hub.inboxes.values());
    assert_eq!(view["items"].as_array().unwrap().len(), 2);
    assert_eq!(view["items"][0]["device"], "b");
    assert_eq!(view["items"][1]["device"], "a");
    cleared.lock().unwrap().clear();

    assert!(hub.connect(phone("a", "a2").0));
    assert!(
        a_stopped
            .try_recv()
            .is_err_and(|error| error == oneshot::error::TryRecvError::Closed)
    );
    hub.disconnect("a", "a1");
    assert_eq!(hub.session("a2").unwrap().device, "a");
    assert_eq!(
        hub.inboxes["a"].cursor("session.resume", "a2")["sequence"],
        1
    );
    hub.revoke("a")?;
    assert!(hub.session("a2").is_none());
    assert!(
        b_stopped
            .try_recv()
            .is_err_and(|error| error == oneshot::error::TryRecvError::Empty)
    );
    assert_eq!(*cleared.lock().unwrap(), ["a", "a"]);
    let view = Inbox::combined(hub.inboxes.values());
    assert_eq!(view["items"].as_array().unwrap().len(), 1);
    assert_eq!(view["items"][0]["device"], "b");
    assert!(hub.identity.devices.contains_key("b"));
    assert!(!hub.connect(phone("a", "a3").0));
    Ok(())
}

/// A TLS client with its own P-256 key, like an Android Keystore holds, and its device ID.
fn phone_tls() -> Result<(tokio_rustls::TlsConnector, String)> {
    use tokio_rustls::rustls;

    #[derive(Debug)]
    struct AnyServer;
    impl rustls::client::danger::ServerCertVerifier for AnyServer {
        fn verify_server_cert(
            &self,
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &[rustls::pki_types::CertificateDer<'_>],
            _: &rustls::pki_types::ServerName<'_>,
            _: &[u8],
            _: rustls::pki_types::UnixTime,
        ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            vec![rustls::SignatureScheme::ECDSA_NISTP384_SHA384]
        }
    }

    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
    let cert = rcgen::CertificateParams::new(vec!["phone".into()])?.self_signed(&key)?;
    let device = crate::identity::fingerprint(cert.der());
    let config = rustls::ClientConfig::builder_with_provider(crate::identity::provider())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyServer))
        .with_client_auth_cert(
            vec![cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )?;
    Ok((Arc::new(config).into(), device))
}

// The phone reconnects after a close with a code and stays disconnected after one without.
#[tokio::test]
async fn only_a_failed_session_closes_with_a_code() -> Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let (connector, device) = phone_tls()?;
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let tls = {
        let mut hub = shared.lock().unwrap();
        hub.persist(|identity| {
            identity.devices.insert(device.clone(), "Phone".into());
        })?;
        hub.identity.server(address.ip().to_string())?.0
    };
    let (_stop, stopped) = oneshot::channel();
    tokio::spawn(server::listen(
        listener,
        tls,
        shared.clone(),
        stopped,
        Transport::Wifi,
    ));

    for deliberate in [true, false] {
        let tcp = tokio::net::TcpStream::connect(address).await?;
        let tls = connector.connect(address.ip().into(), tcp).await?;
        let (mut ws, _) = tokio_tungstenite::client_async("wss://desktop/v1", tls).await?;
        let hello = json!({"v":1,"type":"hello","device_id":device});
        ws.send(Message::text(hello.to_string())).await?;
        let ready: Value =
            serde_json::from_str(ws.next().await.context("no session")??.to_text()?)?;
        assert_eq!(ready["type"], "session.ready");
        if deliberate {
            let session = ready["session_id"].as_str().unwrap().into();
            shared
                .lock()
                .unwrap()
                .apply(&shared, Action::Disconnect { session })?;
        } else {
            ws.send(Message::text("{}")).await?;
        }
        let code = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Message::Close(frame) = ws.next().await.context("no close frame")?? {
                    return anyhow::Ok(frame.map(|frame| u16::from(frame.code)));
                }
            }
        })
        .await??;
        assert_eq!(code, (!deliberate).then_some(1011));
        assert!(shared.lock().unwrap().sessions.is_empty());
    }
    Ok(())
}

// Another network: phone and PC only reach the relay. The session inside is the usual one.
#[tokio::test]
async fn a_paired_phone_gets_the_same_session_through_the_relay() -> Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_tungstenite::tungstenite::Message;

    // The phone's end of the tunnel, which RelayBridge.kt provides on Android
    async fn call(access: &Value) -> Result<tokio::io::DuplexStream> {
        let (mut ws, _) = tokio_tungstenite::connect_async(access["url"].as_str().unwrap()).await?;
        let dial = json!({"v":1,"type":"dial","room":access["room"],"dial":access["dial"]});
        ws.send(Message::text(dial.to_string())).await?;
        let (near, far) = tokio::io::duplex(4096);
        let (mut sink, mut source) = ws.split();
        let (mut reader, mut writer) = tokio::io::split(far);
        tokio::spawn(async move {
            // Each direction ends by itself, so the other one still passes on its last bytes.
            let up = async {
                let mut bytes = vec![0; 1024];
                while let Ok(size @ 1..) = reader.read(&mut bytes).await {
                    let _ = sink.send(Message::binary(bytes[..size].to_vec())).await;
                }
                let _ = sink.close().await;
            };
            let down = async {
                while let Some(Ok(Message::Binary(bytes))) = source.next().await {
                    assert!(!bytes.windows(7).any(|w| w == b"session"));
                    if writer.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown().await;
            };
            tokio::join!(up, down);
        });
        Ok(near)
    }

    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let url = format!("ws://{}", listener.local_addr()?);
    tokio::spawn(hibiki_relay::serve(listener));

    let (connector, device) = phone_tls()?;
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let access = {
        let mut hub = shared.lock().unwrap();
        hub.persist(|identity| {
            identity.devices.insert(device.clone(), "Phone".into());
        })?;
        assert!(hub.relay_access(&device)?.is_null());
        hub.apply(&shared, Action::Relay { url: url.clone() })?;
        hub.relay_access(&device)?
    };
    assert_eq!(access["url"], url);
    // Saved with the identity, and not renewed by saving the same address again
    let stored = Hub::new(dir.path().join("test"), |_| {})?;
    assert_eq!(stored.lock().unwrap().relay_access(&device)?, access);
    shared
        .lock()
        .unwrap()
        .apply(&shared, Action::Relay { url })?;
    assert_eq!(shared.lock().unwrap().relay_access(&device)?, access);
    tokio::spawn(crate::relay::run(shared.clone()));

    let connect = async |access: &Value, hello: &Value| -> Result<_> {
        let tunnel = call(access).await?;
        let tls = connector
            .connect(Ipv4Addr::LOCALHOST.into(), tunnel)
            .await?;
        let (mut ws, _) = tokio_tungstenite::client_async("wss://desktop/v1", tls).await?;
        ws.send(Message::text(hello.to_string())).await?;
        Ok(ws)
    };
    // The PC opens its room, and updates the list of phones, in the background.
    let eventually = async |access: &Value, hello: &Value, works: bool| -> Result<_> {
        for _ in 0..250 {
            let result = connect(access, hello).await;
            if result.is_ok() == works {
                return Ok(result.ok());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        anyhow::bail!(
            "expected the relay to {} the phone",
            if works { "accept" } else { "refuse" }
        )
    };
    let hello = json!({"v":1,"type":"hello","device_id":device});
    let mut ws = eventually(&access, &hello, true).await?.unwrap();
    let ready: Value = serde_json::from_str(ws.next().await.context("no session")??.to_text()?)?;
    assert_eq!(ready["type"], "session.ready");
    assert_eq!(ready["transport"], "relay");
    assert_eq!(ready["mirror"], false);
    assert_eq!(ready["relay"], access);

    // Pairing needs the local network or the cable, even with a valid invitation.
    let token = {
        let mut hub = shared.lock().unwrap();
        hub.issue(Ipv4Addr::LOCALHOST, &"0".repeat(64))?;
        hub.invite.as_ref().unwrap().token.clone()
    };
    let start = json!({"v":1,"type":"pair.start","device_id":device,"token":token,"name":"HP"});
    let mut stranger = connect(&access, &start).await?;
    assert!(!matches!(stranger.next().await, Some(Ok(Message::Text(_)))));
    assert!(shared.lock().unwrap().invite.is_some());

    // Revoking ends the session on purpose, which a phone must learn even while it is sending:
    // without the close frame it would keep trying. It also closes the room to this phone.
    let (mut sink, mut source) = ws.split();
    tokio::spawn(
        async move { while sink.send(Message::Ping(vec![0; 64].into())).await.is_ok() {} },
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    shared.lock().unwrap().revoke(&device)?;
    let frame = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Message::Close(frame) = source.next().await.context("no close frame")?? {
                return anyhow::Ok(frame);
            }
        }
    })
    .await??;
    assert!(frame.is_none());
    eventually(&access, &hello, false).await?;
    // A session that was still starting gets no new code.
    assert!(shared.lock().unwrap().relay_access(&device).is_err());
    let relay = shared.lock().unwrap().identity.relay.clone();
    assert!(relay.unwrap().dials.is_empty());

    // Paired again, the phone gets a new code. Turning the relay off fails the session, so the
    // phone reconnects another way.
    let renewed = {
        let mut hub = shared.lock().unwrap();
        hub.persist(|identity| {
            identity.devices.insert(device.clone(), "Phone".into());
        })?;
        hub.relay_access(&device)?
    };
    assert_eq!(renewed["room"], access["room"]);
    assert_ne!(renewed["dial"], access["dial"]);
    let mut ws = eventually(&renewed, &hello, true).await?.unwrap();
    assert!(ws.next().await.context("no session")??.is_text());
    let off = Action::Relay { url: String::new() };
    shared.lock().unwrap().apply(&shared, off)?;
    let code = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Message::Close(frame) = ws.next().await.context("no close frame")?? {
                return anyhow::Ok(frame.map(|frame| u16::from(frame.code)));
            }
        }
    })
    .await??;
    assert_eq!(code, Some(1011));
    assert!(shared.lock().unwrap().relay_access(&device)?.is_null());
    eventually(&renewed, &hello, false).await?;
    Ok(())
}

// Test fixture only. The emulator maps 10.0.2.2 to the host's loopback.
#[tokio::test]
#[ignore = "run with mobile/integration_test/wifi_test.dart on a disposable emulator"]
async fn emulator_pairing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let shared = Hub::new(dir.path().join("test"), |_| {})?;
    let ip = Ipv4Addr::new(10, 0, 2, 2);
    let (tls, pin) = shared.lock().unwrap().identity.server(ip.to_string())?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))?;
    listener.set_nonblocking(true)?;
    let (stop, rx) = oneshot::channel();
    let mut wifi = Some(stop);
    tokio::spawn(server::listen(
        listener,
        tls,
        shared.clone(),
        rx,
        server::Transport::Wifi,
    ));
    let fixture = "target/emulator-qr.json";
    let check_notifications = std::env::var_os("HIBIKI_TEST_NOTIFICATIONS").is_some();
    let check_mirror = std::env::var_os("HIBIKI_TEST_MIRROR").is_some();
    let check_adb = check_mirror && std::env::var_os("HIBIKI_TEST_ADB").is_some();
    let check_audio =
        check_adb || (check_mirror && std::env::var_os("HIBIKI_TEST_AUDIO").is_some());
    let check_control = check_mirror && std::env::var_os("HIBIKI_TEST_CONTROL").is_some();
    let check_battery = std::env::var_os("HIBIKI_TEST_BATTERY").is_some();
    // The same run over ADB reverse: the app tries the cable before 10.0.2.2.
    let check_usb = std::env::var_os("HIBIKI_TEST_USB").is_some();
    if check_usb {
        crate::usb::start(&shared);
    }
    // After pairing the PC closes its Wi-Fi port, as if the phone had left that network.
    let check_relay = std::env::var_os("HIBIKI_TEST_RELAY").is_some();
    if check_relay {
        let relay = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 8787)).await?;
        tokio::spawn(hibiki_relay::serve(relay));
        let url = "ws://10.0.2.2:8787".into();
        shared
            .lock()
            .unwrap()
            .apply(&shared, Action::Relay { url })?;
        tokio::spawn(crate::relay::run(shared.clone()));
    }
    let mut local_since = None;
    let mut viewer = None;
    let checkpoint = "target/notification-checkpoint.txt";
    let mut stage = 0;
    // Alerts for the notification posted during the outage, and for chat messages
    let missed = Arc::new(Mutex::new(0));
    let chats = Arc::new(Mutex::new(0));
    if check_notifications {
        fs::write(checkpoint, "start")?;
        let (missed, chats) = (missed.clone(), chats.clone());
        shared.lock().unwrap().notify_toast = Some(Arc::new(move |_, action| {
            if let crate::toast::Toast::Show { key, chat, .. } = action {
                *missed.lock().unwrap() += i32::from(key.contains("|missed|"));
                *chats.lock().unwrap() += i32::from(chat);
            }
        }));
    }
    {
        let mut h = shared.lock().unwrap();
        h.issue(ip, &pin)?;
        let bits = h.invite.as_ref().unwrap().qr.as_bytes();
        let side = bits.len().isqrt();
        let size = (side + 8) * 6;
        let mut pixels = vec![255; size * size];
        for y in 0..side * 6 {
            for x in 0..side * 6 {
                if bits[y / 6 * side + x / 6] == b'1' {
                    pixels[(y + 24) * size + x + 24] = 0;
                }
            }
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, size as u32, size as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.write_header()?.write_image_data(&pixels)?;
        fs::write(
            fixture,
            json!({"TEST_QR":STANDARD.encode(bytes),"NOTIFY_TEST":check_notifications,
                "MIRROR_TEST":check_mirror,"CONTROL_TEST":check_control,"AUDIO_TEST":check_audio,"ADB_TEST":check_adb,
                "RELAY_TEST":check_relay})
            .to_string(),
        )?;
    }
    // The QR code's limit covers installing the app. The checks get the same time again.
    let mut start = Instant::now();
    let mut sessions = std::collections::HashSet::new();
    let mut battery_received = false;
    loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut h = shared.lock().unwrap();
        let waiting = h
            .pending
            .as_ref()
            .filter(|p| !*p.decision.borrow())
            .map(|p| p.id.clone());
        if let Some(id) = waiting {
            h.apply(&shared, Action::Decide { id, approve: true })?;
        }
        if let Some(s) = h.sessions.values().next() {
            ensure!(
                !check_usb || s.transport == server::Transport::Usb,
                "session did not use USB: {}",
                h.usb.status
            );
            if check_relay && s.transport == server::Transport::Wifi {
                ensure!(wifi.is_some(), "session did not use the relay");
                let since: &mut Instant = local_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(2) {
                    wifi = None;
                    let s = h.sessions.values_mut().next().unwrap();
                    s._stop = oneshot::channel().0;
                }
                continue;
            }
            if sessions.is_empty() {
                start = Instant::now();
            }
            sessions.insert(s.id.clone());
            battery_received |= s
                .battery
                .as_ref()
                .is_some_and(|battery| battery.level == 47 && battery.charging);
            if check_mirror && viewer.is_none() && !s.capabilities.is_null() {
                let shared = shared.clone();
                let id = s.id.clone();
                viewer = Some(tokio::task::spawn_blocking(move || {
                    check_viewer(shared, &id)
                }));
            }
        }
        if check_notifications {
            let view = Inbox::combined(h.inboxes.values());
            let items = view["items"].as_array().unwrap();
            let body = items.first().and_then(|item| item["body"].as_str());
            let chats = *chats.lock().unwrap();
            let done = match stage {
                0 => view["ready"] == true && view["enabled"] == true && view["access"] == true,
                1 => items.len() == 1 && body == Some("HibikiFirst"),
                2 => items.len() == 1 && body == Some("HibikiEdited"),
                3 => items.len() == 1 && body == Some("Isi disembunyikan"),
                4 => items.len() == 2 && body == Some("HibikiMissed"),
                // The phone stops sharing content after the first outage. The PC then learns
                // about a new message only from its time.
                5 => {
                    !items.is_empty()
                        && items.iter().all(|item| item["body"] == "Isi disembunyikan")
                }
                6 => chats == 1,
                7 => chats == 2,
                8 => chats == 3,
                // A second outage without new notifications
                9 => sessions.len() >= 3 && view["ready"] == true && chats == 3,
                10 => sessions.len() >= 4 && chats == 4,
                11 => view["ready"] == true && view["access"] == false && items.is_empty(),
                _ => false,
            };
            ensure!(
                !view.to_string().contains("HibikiChat"),
                "hidden text left the phone"
            );
            if done {
                stage += 1;
                fs::write(checkpoint, stage.to_string())?;
            }
        }
        if sessions.len() >= 2 && h.identity.devices.is_empty() {
            break;
        }
        if start.elapsed() > TTL {
            break;
        }
    }
    tokio::time::sleep(Duration::from_secs(4)).await; // keep the socket open for the replay check
    crate::usb::cleanup(&shared).await;
    fs::remove_file(fixture)?;
    if check_notifications {
        fs::remove_file(checkpoint)?;
        assert_eq!(stage, 12);
        assert_eq!(*missed.lock().unwrap(), 1);
        assert_eq!(*chats.lock().unwrap(), 4);
    }
    if check_mirror {
        viewer.context("no video capabilities")?.await??;
    }
    assert!(sessions.len() >= 2);
    ensure!(
        !check_battery || battery_received,
        "emulator battery telemetry did not arrive"
    );
    assert!(shared.lock().unwrap().identity.devices.is_empty());
    Ok(())
}

#[allow(deprecated)]
fn check_viewer(shared: Shared, id: &str) -> Result<()> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    ensure!(
        cfg!(feature = "custom-protocol"),
        "build frontend and enable custom-protocol"
    );
    let mut app = crate::builder()
        .any_thread()
        .manage(shared)
        .build(tauri::generate_context!())?;
    let dashboard = WebviewWindowBuilder::new(&app, "dashboard", WebviewUrl::default())
        .visible(false)
        .build()?;
    let start = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    let rotate = std::env::var_os("HIBIKI_TEST_ROTATION").is_some();
    let control = std::env::var_os("HIBIKI_TEST_CONTROL").is_some();
    let adb = std::env::var_os("HIBIKI_TEST_ADB").is_some();
    let audio = adb || std::env::var_os("HIBIKI_TEST_AUDIO").is_some();
    // USB has no WebRTC stats: the phone reports its encoder, and audio arrives as PCM.
    let (latency_line, audio_line) = if adb && std::env::var_os("HIBIKI_TEST_ADB_NETWORK").is_some()
    {
        ("ADB Wi-Fi", "audio pcm · diterima")
    } else if adb {
        ("scrcpy", "audio pcm · diterima")
    } else if std::env::var_os("HIBIKI_TEST_USB").is_some() {
        ("Encoder", "audio pcm · diterima")
    } else {
        ("antrian kirim", "audio opus · diterima")
    };
    let mode = if control { "remote" } else { "view" };
    let mut touched = false;
    let mut typed = false;
    let mut step = 0;
    let mut sample = Instant::now();
    let mut last = String::new();
    let label = crate::mirror::window_label(id);
    while start.elapsed() < Duration::from_secs(85) {
        app.run_iteration(|_, _| {});
        std::thread::sleep(Duration::from_millis(12));
        if sample.elapsed() < Duration::from_millis(450) {
            continue;
        }
        sample = Instant::now();
        let Some(window) = app.get_webview_window(&label) else {
            if step == 3 {
                break;
            }
            if step == 0 {
                dashboard.eval(format!("location.hash='mirror'; document.querySelector('[data-mode={mode}]:enabled')?.click(); document.querySelector('#qualities button')?.click(); document.querySelector('#open-mirror:enabled')?.click()"))?;
            }
            continue;
        };
        if step == 0 {
            step = 1;
        }
        let tx = tx.clone();
        window.eval_with_callback(r##"(()=> {
            const v=document.querySelector("video"), audio=document.querySelector("#pc-audio");
            const sound=document.querySelector("#sound"), volume=document.querySelector("#volume");
            if (v && !audio.hidden && !sound.dataset.checked) {
              const audioKey = "mirror.audio", previous = localStorage.getItem(audioKey);
              const saved = () => JSON.parse(localStorage.getItem(audioKey) ?? "{}");
              const adjust = level => {
                volume.valueAsNumber = level;
                volume.dispatchEvent(new Event("input"));
              };
              adjust(35);
              const adjusted = v.volume === 0.35 && !v.muted &&
                document.querySelector("#volume-value").textContent === "35%" &&
                saved().level === 35 && saved().muted === false;
              sound.click();
              const muted = v.muted && volume.valueAsNumber === 0 && saved().muted === true;
              sound.click();
              const restored = !v.muted && v.volume === 0.35 && volume.valueAsNumber === 35;
              adjust(0);
              const silent = v.muted && saved().level === 35 && saved().muted === true;
              sound.click();
              sound.dataset.checked = String(adjusted && muted && restored && silent &&
                !v.muted && v.volume === 0.35 && volume.getAttribute("aria-valuetext") === "35%" &&
                saved().level === 35 && saved().muted === false);
              if (previous === null) localStorage.removeItem(audioKey);
              else localStorage.setItem(audioKey, previous);
            }
            return v ? [v.videoWidth, v.videoHeight, v.getVideoPlaybackQuality().totalVideoFrames,
              document.querySelector("#notice").hidden ? "live" : document.querySelector("#hint").textContent,
              document.querySelector("#stats").textContent, document.body.dataset.control,
              document.querySelector("#stats").title, !document.querySelector("#typing").disabled,
              !audio.hidden, sound.dataset.checked, v.muted] : [];
        })()"##, move |value| {let _ = tx.send(value);})?;
        for value in rx.try_iter() {
            if last != value {
                println!("WebView2 {value}");
                last = value.clone();
            }
            let row: Value = serde_json::from_str(&value)?;
            let edge = row[0]
                .as_u64()
                .unwrap_or(0)
                .min(row[1].as_u64().unwrap_or(0));
            let live = edge > 480 && row[2].as_u64().unwrap_or(0) > 0 && row[3] == "live";
            // scrcpy rounds the long edge and aligns the frame for the codec
            // (e.g. 478 x 1066 for a 1080 x 2400 display at the 480p preset).
            let low_quality = edge == 480 || (adb && (472..480).contains(&edge));
            if step == 1 && live {
                ensure!(row[8] == audio, "unexpected audio track");
                if audio {
                    ensure!(
                        row[9] == "true" && row[10] == false,
                        "PC playback volume controls failed"
                    );
                    if !value.to_lowercase().contains(audio_line) {
                        continue;
                    }
                }
            }
            if step == 1 && live && control && !touched && row[5] == "active" {
                // Mouse input on the letterboxed image. The phone checks where each touch lands.
                window.eval(r##"(()=> {
                    const v=document.querySelector("video"), r=v.getBoundingClientRect();
                    const s=Math.min(r.width/v.videoWidth, r.height/v.videoHeight), w=v.videoWidth*s, h=v.videoHeight*s;
                    const send=(type,x,y,ms)=>setTimeout(()=>v.dispatchEvent(new PointerEvent(type, {bubbles:true,
                      pointerId:1, button:0, clientX:r.left+(r.width-w)/2+x*w, clientY:r.top+(r.height-h)/2+y*h})), ms);
                    send("pointerdown",.25,.75,0); send("pointerup",.25,.75,80);
                    send("pointerdown",.5,.7,1000); send("pointermove",.5,.5,1200); send("pointerup",.5,.3,1400);
                    setTimeout(()=>document.querySelector("[data-key=back]").click(), 2500);
                })()"##)?;
                touched = true;
            } else if step == 1 && control && touched && !typed && row[7] == true {
                // The hidden WebView simulates focus, a disabled keyboard, editing and IME composition.
                window.eval(r##"(()=> {
                    const field=document.querySelector("#typing"), toggle=document.querySelector("#keyboard");
                    const type=text=>{field.value=text;field.dispatchEvent(new InputEvent("input"))};
                    const press=(key,shiftKey=false)=>field.dispatchEvent(new KeyboardEvent("keydown",{key,shiftKey}));
                    field.focus();
                    document.hasFocus=()=>false;
                    type("ignore");
                    document.hasFocus=()=>true;
                    toggle.click(); type("ignore"); toggle.click();
                    type("Hai 😊x");
                    setTimeout(()=>press("Backspace"), 200);
                    setTimeout(()=>{
                        press("Enter",true);
                        field.dispatchEvent(new CompositionEvent("compositionstart"));
                        type("nihon");
                        type("日本語");
                        field.dispatchEvent(new CompositionEvent("compositionend"));
                    }, 450);
                    setTimeout(()=>press("Enter"), 700);
                })()"##)?;
                typed = true;
            } else if step == 1
                && live
                && (!control
                    || (typed && row[7] == false)
                    || (adb && touched && row[5] == "denied"))
            {
                dashboard.eval("document.querySelector('#qualities button:last-child').click()")?;
                step = 2;
            } else if step == 2
                && low_quality
                && value.contains("Mbps")
                // The latency line is filled from both sides; "?" means the phone sent no value.
                && row[6]
                    .as_str()
                    .and_then(|t| t.lines().nth(1))
                    .is_some_and(|line| line.contains(latency_line) && !line.contains('?'))
            {
                if rotate {
                    println!("Rotate the emulator to landscape");
                    step = 4;
                } else {
                    window.eval("document.querySelector('#stop').click()")?;
                    step = 3;
                }
            } else if step == 4 && low_quality && row[0].as_u64() > row[1].as_u64() {
                println!("Turn off the emulator display");
                step = 5;
            } else if step == 5 && edge == 0 && value.contains("dihentikan") {
                window.close()?;
                step = 3;
            }
        }
    }
    app.cleanup_before_exit();
    ensure!(
        step == 3,
        "expected decoded video and quality change, stage {step}"
    );
    Ok(())
}
