use anyhow::{Context, Result, ensure};
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{oneshot, watch},
    time::Instant,
};

use crate::{
    identity::Identity,
    inbox::Inbox,
    server::{self, Transport},
    toast::Notify,
};

#[cfg(test)]
mod tests;

pub const PORT: u16 = 8443;
const TTL: Duration = Duration::from_secs(120);
pub type Shared = Arc<Mutex<Hub>>;
pub fn nonce() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

fn addresses() -> Vec<Ipv4Addr> {
    let mut list = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a.ip() {
            IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        .collect::<Vec<_>>();
    list.sort_by_key(|ip| (!ip.octets().starts_with(&[192, 168]), *ip));
    list.dedup();
    list
}

struct Listener {
    ip: Ipv4Addr,
    pin: String,
    _stop: oneshot::Sender<()>,
}

struct Invite {
    token: String,
    deadline: Instant,
    qr: String,
}

#[derive(Serialize)]
pub struct Challenge {
    pub id: String,
    pub code: String,
    name: String,
    #[serde(skip)]
    pub deadline: Instant,
    #[serde(skip)]
    decision: watch::Sender<bool>,
}

#[derive(Serialize)]
pub struct Session {
    pub device: String,
    pub id: String,
    pub ip: IpAddr,
    pub transport: Transport,
    #[serde(skip)]
    pub _stop: oneshot::Sender<()>,
    pub capabilities: Value,
    pub battery: Option<Battery>,
    #[serde(skip)]
    pub mirror: crate::mirror::Mirror,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Battery {
    pub level: u8,
    pub charging: bool,
}

pub struct Hub {
    path: PathBuf,
    pub identity: Identity,
    listener: Option<Listener>,
    invite: Option<Invite>,
    pub pending: Option<Challenge>,
    pub sessions: BTreeMap<String, Session>,
    pub inboxes: BTreeMap<String, Inbox>,
    pub message: String,
    pub usb: crate::usb::Usb,
    pub notify_toast: Option<Notify>,
    notify: Box<dyn Fn(usize) + Send + Sync>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Status,
    Invite { ip: Option<Ipv4Addr> },
    Cancel,
    Decide { id: String, approve: bool },
    Disconnect { session: String },
    Revoke { device: String },
}

impl Hub {
    pub fn new(path: PathBuf, notify: impl Fn(usize) + Send + Sync + 'static) -> Result<Shared> {
        let identity = Identity::load(&path)?;
        Ok(Arc::new(Mutex::new(Self {
            path,
            identity,
            notify: Box::new(notify),
            listener: None,
            invite: None,
            pending: None,
            sessions: BTreeMap::new(),
            inboxes: BTreeMap::new(),
            message: String::new(),
            usb: Default::default(),
            notify_toast: None,
        })))
    }

    pub fn resume(shared: &Shared) {
        let mut hub = shared.lock().unwrap();
        if let Some(ip) = hub.identity.address
            && !hub.identity.devices.is_empty()
            && let Err(e) = hub.listen(shared, ip)
        {
            hub.message = e.to_string();
        }
    }

    fn listen(&mut self, shared: &Shared, ip: Ipv4Addr) -> Result<()> {
        if self.listener.as_ref().is_some_and(|s| s.ip == ip) {
            return Ok(());
        }
        ensure!(
            !self
                .sessions
                .values()
                .any(|s| s.transport == Transport::Wifi),
            "Putuskan HP yang memakai Wi-Fi sebelum mengganti alamat."
        );
        let socket = TcpListener::bind((ip, PORT))
            .context("Alamat tidak tersedia atau port 8443 sedang digunakan.")?;
        socket.set_nonblocking(true)?;
        let (tls, pin) = self.identity.server(ip.to_string())?;
        let (tx, rx) = oneshot::channel();
        self.listener = Some(Listener { ip, pin, _stop: tx });
        tauri::async_runtime::spawn(server::listen(
            socket,
            tls,
            shared.clone(),
            rx,
            Transport::Wifi,
        ));
        Ok(())
    }

    pub fn changed(&self) {
        (self.notify)(self.sessions.len());
    }

    pub fn connect(&mut self, session: Session) -> bool {
        let device = &session.device;
        if !self.identity.devices.contains_key(device) {
            return false;
        }
        let inbox = self
            .inboxes
            .entry(device.clone())
            .or_insert_with(|| Inbox::new(device.clone(), self.notify_toast.clone()));
        inbox.offline();
        // A reconnect replaces only the previous connection for this phone.
        self.sessions.insert(device.clone(), session);
        self.changed();
        true
    }

    /// Whether this session was still the phone's current one.
    pub fn disconnect(&mut self, device: &str, id: &str) -> bool {
        let current = self.sessions.get(device).is_some_and(|s| s.id == id);
        if current {
            self.sessions.remove(device);
            if let Some(inbox) = self.inboxes.get_mut(device) {
                inbox.offline();
            }
            self.changed();
        }
        current
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.values().find(|s| s.id == id)
    }

    pub fn allows_popup(&self, device: &str) -> bool {
        self.sessions
            .get(device)
            .is_some_and(|s| !s.mirror.popups_muted())
    }

    pub fn session_mut(&mut self, id: &str) -> Option<&mut Session> {
        self.sessions.values_mut().find(|s| s.id == id)
    }

    pub fn cancel(&mut self) {
        self.invite = None;
        self.pending = None;
        self.stop_if_idle();
    }

    fn stop_if_idle(&mut self) {
        if self.identity.devices.is_empty() && self.deadline().is_none() {
            self.listener = None;
        }
    }

    fn deadline(&self) -> Option<Instant> {
        self.invite
            .as_ref()
            .map(|i| i.deadline)
            .or_else(|| self.pending.as_ref().map(|p| p.deadline))
    }

    pub fn issue(&mut self, ip: Ipv4Addr, pin: &str) -> Result<()> {
        self.pending = None;
        self.invite = None;
        let token = nonce();
        let expires = (SystemTime::now() + TTL)
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_millis() as u64;
        let payload = json!({"v":1,"desktop_id":&pin[..32],"pin":pin,"addresses":[ip],
            "port":PORT,"token":token,"expires_at_ms":expires});
        let qr = QrCode::new(payload.to_string())?
            .to_colors()
            .into_iter()
            .map(|c| if c == qrcode::Color::Dark { '1' } else { '0' })
            .collect();
        self.invite = Some(Invite {
            token,
            deadline: Instant::now() + TTL,
            qr,
        });
        self.message.clear();
        Ok(())
    }

    pub fn claim(
        &mut self,
        token: &str,
        name: String,
    ) -> Result<(String, String, Instant, watch::Receiver<bool>)> {
        let invite = self.invite.as_ref().context("invalid")?;
        ensure!(invite.deadline > Instant::now() && invite.token == token);
        let deadline = invite.deadline;
        self.invite = None;
        let (tx, rx) = watch::channel(false);
        let id = nonce();
        let code = format!("{:06}", rand::random_range(0..1_000_000u32));
        self.pending = Some(Challenge {
            id: id.clone(),
            code: code.clone(),
            name,
            deadline,
            decision: tx,
        });
        self.changed();
        Ok((id, code, deadline, rx))
    }

    pub fn finish(&mut self, id: &str, device: &str) -> Result<()> {
        let p = self.pending.as_ref().context("cancelled")?;
        ensure!(p.id == id && *p.decision.borrow() && p.deadline > Instant::now());
        let name = p.name.clone();
        self.persist(|identity| {
            identity.devices.insert(device.into(), name);
        })?;
        self.pending = None;
        self.message = "Pairing berhasil. HP tersimpan sebagai perangkat tepercaya.".into();
        self.changed();
        Ok(())
    }

    fn persist(&mut self, edit: impl FnOnce(&mut Identity)) -> Result<()> {
        let mut updated = Identity::load(&self.path)?;
        edit(&mut updated);
        updated.address = self.listener.as_ref().map(|s| s.ip);
        updated
            .save(&self.path)
            .context("Gagal menyimpan perangkat tepercaya.")?;
        self.identity = updated;
        Ok(())
    }

    pub fn revoke(&mut self, device: &str) -> Result<()> {
        self.persist(|identity| {
            identity.devices.remove(device);
        })?;
        self.sessions.remove(device);
        if let Some(mut inbox) = self.inboxes.remove(device) {
            inbox.offline();
        }
        self.message = "Akses perangkat dicabut.".into();
        self.stop_if_idle();
        self.changed();
        Ok(())
    }

    fn apply(&mut self, shared: &Shared, action: Action) -> Result<Value> {
        let ips = addresses();
        match action {
            Action::Status => {}
            Action::Invite { ip } => {
                let ip = ip
                    .or_else(|| {
                        self.listener
                            .as_ref()
                            .map(|l| l.ip)
                            .filter(|i| ips.contains(i))
                    })
                    .or_else(|| ips.first().copied())
                    .context("Hubungkan PC ke jaringan lokal dan buat ulang QR.")?;
                ensure!(
                    ips.contains(&ip),
                    "Alamat jaringan sudah berubah. Muat ulang halaman."
                );
                self.listen(shared, ip)?;
                let pin = self.listener.as_ref().unwrap().pin.clone();
                self.issue(ip, &pin)?;
            }
            Action::Cancel => self.cancel(),
            Action::Decide { id, approve } => {
                let p = self
                    .pending
                    .as_mut()
                    .filter(|p| p.id == id)
                    .context("Permintaan sudah berakhir.")?;
                if approve {
                    p.decision.send(true).context("HP sudah terputus.")?;
                } else {
                    self.cancel();
                    self.message = "Permintaan ditolak. Buat QR baru untuk mencoba lagi.".into();
                }
            }
            Action::Disconnect { session } => {
                let device = self
                    .session(&session)
                    .context("Sesi HP sudah berakhir.")?
                    .device
                    .clone();
                self.disconnect(&device, &session);
            }
            Action::Revoke { device } => self.revoke(&device)?,
        }
        let remaining = self
            .deadline()
            .map(|d| d.saturating_duration_since(Instant::now()).as_millis() as u64);
        if remaining == Some(0) {
            self.cancel();
            self.message = "QR kedaluwarsa. Buat ulang QR untuk melanjutkan.".into();
        }
        Ok(
            json!({"ips":ips,"ip":self.listener.as_ref().map(|l|l.ip),"port":PORT,
            "qr":self.invite.as_ref().map(|i|&i.qr),"remaining":remaining,
            "pending":self.pending,"waiting":self.pending.as_ref().is_some_and(|p|*p.decision.borrow()),
            "sessions":self.sessions.values().collect::<Vec<_>>(),"devices":self.identity.devices,"message":self.message,
            "usb":self.usb.status}),
        )
    }
}

#[tauri::command]
pub fn pairing(hub: tauri::State<'_, Shared>, request: Action) -> Result<Value, String> {
    hub.lock()
        .unwrap()
        .apply(&hub, request)
        .map_err(|e| e.to_string())
}
