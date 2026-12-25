//! scrcpy 5.1 input packets. Only a phone grant for the current request may
//! enable the socket. No queued input survives a mode or stream change.
use serde_json::Value;
use std::{io::Write, net::TcpStream};

#[derive(Default, PartialEq)]
enum Grant {
    #[default]
    Off,
    Pending,
    Active,
    Unavailable(&'static str),
}

#[derive(Default)]
pub(super) struct Control {
    socket: Option<TcpStream>,
    grant: Grant,
    geometry: Option<u64>,
    finger: Option<[u8; 32]>,
}

impl Control {
    #[cfg(test)]
    pub fn test_peer(&mut self) -> TcpStream {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        peer.set_read_timeout(Some(std::time::Duration::from_secs(1)))
            .unwrap();
        self.connect(Some(listener.accept().unwrap().0));
        peer
    }

    pub fn connect(&mut self, socket: Option<TcpStream>) {
        self.cancel();
        self.socket = socket;
    }

    pub fn request(&mut self) -> bool {
        if self.socket.is_some() && self.grant == Grant::Off {
            self.grant = Grant::Pending;
        }
        self.grant == Grant::Pending
    }

    pub fn receive(&mut self, frame: &Value) {
        match frame["type"].as_str() {
            Some("control.granted") if self.grant == Grant::Pending => {
                self.grant = if frame["native"] == true {
                    Grant::Active
                } else {
                    Grant::Off
                };
            }
            Some("control.revoke" | "control.fallback")
                if !matches!(self.grant, Grant::Unavailable(_)) =>
            {
                self.cancel();
                self.grant = Grant::Off;
            }
            Some("mirror.configured" | "mirror.geometry") => {
                self.cancel();
                self.geometry = frame["geometry_id"].as_u64();
            }
            _ => {}
        }
    }

    pub fn disable(&mut self, reason: &'static str) -> bool {
        if self.grant != Grant::Active {
            return false;
        }
        self.cancel();
        self.grant = Grant::Unavailable(reason);
        true
    }

    pub fn fallback_reason(&self) -> Option<&'static str> {
        match self.grant {
            Grant::Unavailable(reason) => Some(reason),
            _ => None,
        }
    }

    fn cancel(&mut self) {
        if let (Some(socket), Some(mut touch)) = (&mut self.socket, self.finger.take()) {
            touch[1] = 3; // ACTION_CANCEL
            touch[22..24].fill(0);
            let _ = socket.write_all(&touch);
        }
    }

    // The socket is nonblocking. Never wait for ADB while holding the session lock.
    pub fn input(&mut self, frame: &Value) -> std::io::Result<()> {
        if self.grant != Grant::Active
            || self.geometry.is_none()
            || frame["geometry_id"].as_u64() != self.geometry
        {
            return Ok(());
        }
        let Some(socket) = &mut self.socket else {
            return Ok(());
        };
        if frame["type"] == "input.native_key" {
            if let Some(keys) = key_pair(&frame["action"]) {
                socket.write_all(&keys)?;
            }
        } else if frame["type"] == "input.scroll" {
            if let Some(scroll) = scroll(frame) {
                socket.write_all(&scroll)?;
            }
        } else if let Some(touch) = touch(frame) {
            // A down starts a new gesture. All other actions need an existing finger.
            if (touch[1] == 0) != self.finger.is_none() {
                return Ok(());
            }
            socket.write_all(&touch)?;
            self.finger = matches!(touch[1], 0 | 2).then_some(touch);
        }
        Ok(())
    }
}

// Positions must name the decoded video size, not the physical screen.
// scrcpy rejects a stale frame size during rotation or encoder changes.
fn position(frame: &Value) -> Option<[u8; 12]> {
    let mut pos = [0; 12];
    for (i, (axis, edge)) in [("x", "width"), ("y", "height")].into_iter().enumerate() {
        let length = u16::try_from(frame[edge].as_u64()?).ok()?;
        let fraction = frame[axis].as_f64()?;
        if length == 0 || !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        let pixel = (fraction * f64::from(length - 1)).round() as u32;
        pos[i * 4..i * 4 + 4].copy_from_slice(&pixel.to_be_bytes());
        pos[8 + i * 2..10 + i * 2].copy_from_slice(&length.to_be_bytes());
    }
    Some(pos)
}

fn touch(frame: &Value) -> Option<[u8; 32]> {
    let mut packet = [0; 32];
    packet[0] = 2; // INJECT_TOUCH_EVENT, pointer 0, no mouse buttons
    packet[1] = match frame["action"].as_str()? {
        "down" => 0,
        "up" => 1,
        "move" => 2,
        "cancel" => 3,
        _ => return None,
    };
    packet[10..22].copy_from_slice(&position(frame)?);
    if matches!(packet[1], 0 | 2) {
        packet[22..24].fill(0xff);
    }
    Some(packet)
}

fn scroll(frame: &Value) -> Option<[u8; 21]> {
    let mut packet = [0; 21];
    packet[0] = 3; // INJECT_SCROLL_EVENT, signed 16-bit fixed point
    packet[1..13].copy_from_slice(&position(frame)?);
    for (i, axis) in ["dx", "dy"].into_iter().enumerate() {
        let delta = (-frame[axis].as_f64()? * 2048.0) as i16;
        packet[13 + i * 2..15 + i * 2].copy_from_slice(&delta.to_be_bytes());
    }
    Some(packet)
}

fn key_pair(action: &Value) -> Option<[u8; 28]> {
    let code = match action.as_str()? {
        "home" => 3,
        "back" => 4,
        "volume_up" => 24,
        "volume_down" => 25,
        "recents" => 187,
        _ => return None,
    };
    let mut pair = [0; 28]; // INJECT_KEYCODE, down then up, no repeat or modifiers
    pair[5] = code;
    pair[15] = 1;
    pair[19] = code;
    Some(pair)
}
