//! Hue bridge control runs in a worker. Send only the latest rendered frame, at 25 Hz.
#[path = "hue/dtls.rs"]
mod dtls;
pub mod ambient;
use crate::effect_output::Capabilities;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    io::Write,
    net::{Ipv4Addr, UdpSocket},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Lamp {
    pub id: String,
    pub name: String,
    pub renderer: bool,
    pub ambient_capabilities: Capabilities,
}
#[derive(Clone, Debug)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub busy: bool,
    pub lamps: Vec<Lamp>,
    channels: BTreeMap<u8, Vec<String>>,
}

fn ipv4(ip: &str) -> Result<Ipv4Addr, String> {
    ip.trim()
        .parse()
        .map_err(|_| tr!("Invalid saved Hue Bridge address.", "Adresse du pont Hue enregistrée invalide.").into())
}

/// mDNS replies can contain compressed names, including in their answer section.
fn dns_name(buf: &[u8], offset: &mut usize) -> Option<String> {
    let mut p = *offset;
    let mut jumped = false;
    let mut labels = Vec::new();
    for _ in 0..64 {
        let n = *buf.get(p)?;
        p += 1;
        if n == 0 {
            if !jumped {
                *offset = p;
            }
            return Some(labels.join("."));
        }
        if n & 0xc0 == 0xc0 {
            let next = (((n & 63) as usize) << 8) | (*buf.get(p)? as usize);
            if next >= p - 1 {
                return None;
            }
            if !jumped {
                *offset = p + 1;
            }
            jumped = true;
            p = next;
        } else {
            if n > 63 {
                return None;
            }
            let bytes = buf.get(p..p + n as usize)?;
            labels.push(String::from_utf8_lossy(bytes).to_ascii_lowercase());
            p += n as usize;
        }
    }
    None
}
fn hue_answer(buf: &[u8]) -> bool {
    let word = |i: usize| {
        buf.get(i..i + 2)
            .map(|s| u16::from_be_bytes([s[0], s[1]]) as usize)
    };
    let parse = || -> Option<bool> {
        if word(2)? & 0x800f != 0x8000 {
            return Some(false);
        }
        let mut p = 12;
        for _ in 0..word(4)? {
            dns_name(buf, &mut p)?;
            p += 4;
        }
        for _ in 0..word(6)? {
            let name = dns_name(buf, &mut p)?;
            let kind = word(p)?;
            let len = word(p + 8)?;
            p += 10;
            buf.get(p..p + len)?;
            if name == "_hue._tcp.local" && kind == 12 {
                return Some(true);
            }
            p += len;
        }
        Some(false)
    };
    parse().unwrap_or(false)
}

fn recoverable_discovery_error(error: &std::io::Error) -> bool {
    // Winsock discards an oversized datagram and keeps the socket usable.
    const WSAEMSGSIZE: i32 = 10040;
    error.raw_os_error() == Some(WSAEMSGSIZE)
        || matches!(error.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)
}

pub fn discover() -> Result<Vec<String>, String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_millis(150)))
        .map_err(|e| e.to_string())?;
    let query = b"\0\0\0\0\0\x01\0\0\0\0\0\0\x04_hue\x04_tcp\x05local\0\0\x0c\x80\x01";
    let ssdp=b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: upnp:rootdevice\r\n\r\n";
    let mdns = socket.send_to(query, ("224.0.0.251", 5353));
    let upnp = socket.send_to(ssdp, ("239.255.255.250", 1900));
    if mdns.is_err() && upnp.is_err() {
        return Err(tr!("Discovery is unavailable. Check the Wi-Fi connection.", "Recherche indisponible. Vérifiez la connexion Wi-Fi.").into());
    }
    let mut ips = BTreeSet::new();
    let mut buf = [0; 8192];
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((n, addr)) => {
                let packet = &buf[..n];
                let candidate = hue_answer(packet)
                    || (packet.starts_with(b"HTTP/1.1 200")
                        && String::from_utf8_lossy(packet)
                            .lines()
                            .any(|l| l.to_ascii_lowercase().starts_with("hue-bridgeid:")));
                if candidate {
                    ips.insert(addr.ip().to_string());
                }
            }
            Err(e) if recoverable_discovery_error(&e) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(ips.into_iter().collect())
}

fn control(ip: &str, op: &str, zone: &str) -> Result<String, String> {
    let address = ipv4(ip)?;
    let exe = crate::powershell::executable().ok_or(tr!("Windows installation not found", "Windows introuvable"))?;
    let mut child=Command::new(exe)
        .env(crate::i18n::ENV, crate::i18n::language().code())
        .args(["-NoLogo","-NoProfile","-NonInteractive","-Command",
            "[Console]::InputEncoding=[Text.Encoding]::UTF8; & ([ScriptBlock]::Create([Console]::In.ReadToEnd()))"])
        .env("LS_HUE_IP",address.to_string()).env("LS_HUE_OP",op).env("LS_HUE_ZONE",zone)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e|e.to_string())?;
    let written = child
        .stdin
        .take()
        .unwrap()
        .write_all(include_bytes!("hue/control.ps1"));
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(tr_format!("Bridge {}: {}", "Pont {} : {}",
            address,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|_| tr!("Invalid Hue response", "Réponse Hue invalide").into())
}
pub fn save_area(ip: &str, area: &str, members: &BTreeSet<String>, original: &BTreeSet<String>) -> Result<String, String> {
    let data = serde_json::json!({"area": area, "members": members, "original": original});
    control(ip, "save_area", &data.to_string()).map(|s| s.trim().to_owned())
}
pub fn paired(ip: &str) -> bool {
    let (Ok(ip), Some(base)) = (ipv4(ip), env::var_os("LOCALAPPDATA")) else {
        return false;
    };
    PathBuf::from(base)
        .join("Lightshow/Hue")
        .join(format!("{ip}.dpapi"))
        .is_file()
}
pub fn pair(ip: &str) -> Result<(), String> {
    control(ip, "pair", "").map(|_| ())
}
pub fn zones(ip: &str) -> Result<(Vec<Zone>, Vec<Lamp>), String> {
    decode_inventory(&control(ip, "zones", "")?)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
pub(crate) fn decode_inventory(input: &str) -> Result<(Vec<Zone>, Vec<Lamp>), String> {
    let mut result: Vec<Zone> = Vec::new();
    let mut inventory = Vec::new();
    for line in input.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        match fields.as_slice() {
            [kind @ ("L" | "A"), id, name, rgb @ ("0" | "1"), dimmer @ ("0" | "1")]
                if uuid(id) => {
                    inventory.push(Lamp {
                        id: id.to_string(),
                        renderer: *kind == "L",
                        name: name.to_string(),
                        ambient_capabilities: Capabilities {
                            rgb: *rgb == "1",
                            dimmer: *dimmer == "1",
                            ..Default::default()
                        },
                    });
                }
            ["Z", id, busy, name] if uuid(id) => result.push(Zone {
                id: id.to_string(),
                name: name.to_string(),
                busy: *busy == "1",
                lamps: Vec::new(),
                channels: BTreeMap::new(),
            }),
            ["C", channel, id, name] if uuid(id) => {
                let zone = result.last_mut().ok_or(tr!("Missing Hue area", "Zone Hue manquante"))?;
                let channel = channel
                    .parse()
                    .map_err(|_| tr!("Invalid Hue channel number", "Numéro de canal Hue invalide"))?;
                let ids = zone.channels.entry(channel).or_default();
                if !ids.iter().any(|item| item == id) {
                    ids.push(id.to_string());
                }
                if !zone.lamps.iter().any(|lamp| lamp.id == *id) {
                    zone.lamps.push(Lamp {
                        renderer: true,
                        id: id.to_string(),
                        name: name.to_string(),
                        ambient_capabilities: inventory.iter().find(|lamp| lamp.id == *id)
                            .map(|lamp| lamp.ambient_capabilities.clone()).unwrap_or_default(),
                    });
                }
            }
            _ => return Err(tr!("Invalid Hue area description", "Description de zone Hue invalide").into()),
        }
    }
    inventory.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok((result, inventory))
}

fn frames(zone: &Zone, colors: &[(String, [u8; 3])], sequence: &mut u8) -> Vec<Vec<u8>> {
    let channels: Vec<_> = zone.channels.iter().collect();
    channels
        .chunks(20)
        .map(|chunk| {
            let mut packet = Vec::with_capacity(52 + 7 * chunk.len());
            packet.extend_from_slice(b"HueStream");
            packet.extend_from_slice(&[2, 0, *sequence, 0, 0, 0, 0]);
            *sequence = sequence.wrapping_add(1);
            packet.extend_from_slice(zone.id.as_bytes());
            for (channel, ids) in chunk {
                packet.push(**channel);
                // When Hue groups several devices into one channel, average their rendered colours.
                let mut sum = [0u32; 3];
                for id in ids.iter() {
                    if let Some((_, c)) = colors.iter().find(|(lamp, _)| lamp == id) {
                        for i in 0..3 {
                            sum[i] += u32::from(c[i]);
                        }
                    }
                }
                for value in sum {
                    packet.extend_from_slice(
                        &((value * 257 / ids.len() as u32) as u16).to_be_bytes(),
                    );
                }
            }
            packet
        })
        .collect()
}

pub struct Stream {
    ip: String,
    zone: Zone,
    connection: Option<dtls::Connection>,
    sequence: u8,
    active: bool,
}
impl Stream {
    #[cfg(test)]
    pub(crate) fn loopback(zone: Zone) -> (Self, std::thread::JoinHandle<Result<Vec<u8>,String>>) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let receiver = std::thread::spawn(move || dtls::tests::receive_one(socket));
        let connection = dtls::Connection::connect(Ipv4Addr::LOCALHOST,port,"lightshow-test",&"ab".repeat(16)).unwrap();
        (Self {ip: String::new(), zone, connection:Some(connection),sequence:0,active:false},receiver)
    }
    pub fn start(ip: &str, zone: &Zone) -> Result<Self, String> {
        if zone.busy {
            return Err(tr!("Area busy. Close Hue Sync and refresh.", "Zone occupée. Fermez Hue Sync et actualisez.").into());
        }
        if zone.channels.is_empty() {
            return Err(tr!("This Entertainment area has no channels.", "Aucun canal dans cette zone de loisirs.").into());
        }
        let address = ipv4(ip)?;
        let secret = control(ip, "start", &zone.id)?;
        let mut lines = secret.lines();
        let connect = || -> Result<dtls::Connection, String> {
            dtls::Connection::connect(
                address,
                2100,
                lines.next().ok_or(tr!("Missing DTLS identity", "Identité DTLS absente"))?,
                lines.next().ok_or(tr!("Missing DTLS key", "Clé DTLS absente"))?,
            )
        };
        let mut connect = connect;
        match connect() {
            Ok(connection) => Ok(Self {
                ip: ip.to_string(),
                zone: zone.clone(),
                connection: Some(connection),
                sequence: 0,
                active: true,
            }),
            Err(e) => match control(ip, "stop", &zone.id) {
                Ok(_) => Err(e),
                Err(stop) => Err(tr_format!("{e}. Release: {stop}", "{e}. Libération : {stop}")),
            },
        }
    }
    pub fn send(&mut self, colors: &[(String, [u8; 3])]) -> Result<(), String> {
        let connection = self.connection.as_mut().ok_or(tr!("Hue stream closed", "Flux Hue fermé"))?;
        for packet in frames(&self.zone, colors, &mut self.sequence) {
            connection.send(&packet)?;
        }
        Ok(())
    }
    pub fn stop(&mut self) -> Result<(), String> {
        drop(self.connection.take());
        if self.active {
            control(&self.ip, "stop", &self.zone.id)?;
            self.active = false;
        }
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: &str = "00000000-0000-0000-0000-000000000001";
    const LIGHT: &str = "00000000-0000-0000-0000-000000000002";
    #[test]
    fn gradient_has_one_point_and_multiple_channels() {
        let extra = "00000000-0000-0000-0000-000000000003";
        let rows = format!(
            "L\t{LIGHT}\tStrip\t1\t1\nL\t{extra}\tLight\t1\t1\nZ\t{AREA}\t0\tLiving room\nC\t0\t{LIGHT}\tStrip\nC\t5\t{LIGHT}\tStrip\n"
        );
        let (mut zones, inventory) = decode_inventory(&rows).unwrap();
        assert_eq!(inventory.len(), 2);
        assert_eq!(inventory[0].id, extra);
        let zone = zones.remove(0);
        assert_eq!(zone.lamps.len(), 1);
        let packet = &frames(&zone, &[(LIGHT.into(), [128, 255, 0])], &mut 255)[0];
        assert_eq!(&packet[..16], b"HueStream\x02\x00\xff\x00\x00\x00\x00");
        assert_eq!(&packet[16..52], AREA.as_bytes());
        assert_eq!(
            &packet[52..],
            &[0, 128, 128, 255, 255, 0, 0, 5, 128, 128, 255, 255, 0, 0]
        );
    }
    #[test]
    fn invalid_dns_and_ips_are_rejected() {
        assert!(!hue_answer(&[0xff; 128]));
        assert!(ipv4("127.0.0.1/test").is_err());
    }

    #[test]
    fn discovery_recovers_from_oversized_datagrams_and_timeouts() {
        use std::io::{Error, ErrorKind};
        assert!(recoverable_discovery_error(&Error::from_raw_os_error(10040)));
        assert!(recoverable_discovery_error(&Error::from(ErrorKind::TimedOut)));
        assert!(!recoverable_discovery_error(&Error::from(ErrorKind::PermissionDenied)));
    }
}
