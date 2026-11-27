//! Read-only IPv4 Link observer. Discovery describes the session timeline in
//! the peer's shared clock. A unicast measurement maps that clock to Instant.
//! Packet definitions: Ableton/link, tag Link-3.1.5, include/ableton/{discovery,link}/v1.
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 76, 78, 75);
const PORT: u16 = 20808;
const DISCOVERY: &[u8; 8] = b"_asdp_v\x01";
const MEASUREMENT: &[u8; 8] = b"_link_v\x01";
type Id = [u8; 8];

#[derive(Debug, Copy, Clone)]
pub struct LinkBeat {
    pub bpm: f64,
    pub beat: f64,
    pub phase: f64,
    pub peers: usize,
    pub via_carabiner: bool,
}

#[derive(Debug, Copy, Clone)]
struct Timeline {
    period: i64,
    microbeats: i64,
    origin: i64,
}

impl Timeline {
    fn at(self, ghost_micros: f64, peers: usize) -> LinkBeat {
        let beat =
            self.microbeats as f64 / 1e6 + (ghost_micros - self.origin as f64) / self.period as f64;
        LinkBeat {
            bpm: 60e6 / self.period as f64,
            beat,
            phase: beat.rem_euclid(1.0),
            peers,
            via_carabiner: false,
        }
    }
}

#[derive(Copy, Clone)]
struct Peer {
    session: Id,
    timeline: Timeline,
    endpoint: SocketAddrV4,
    expires: Instant,
}

type Peers = BTreeMap<Id, Peer>;
type Snapshot = Option<(Timeline, f64, usize, Instant, bool)>;

pub struct Link {
    epoch: Instant,
    snapshot: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Link {
    pub fn open() -> Result<Self, String> {
        let listener = multicast_socket()
            .or_else(|_| UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| tr_format!("Link discovery on UDP {PORT}: {e}", "Découverte Link UDP {PORT} : {e}"))?;
        let gateway = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 17000);
        Self::with_listener(listener, Some(gateway.into()))
            .map_err(|e| tr_format!("Link phase measurement: {e}", "Mesure de phase Link : {e}"))
    }

    fn with_listener(listener: UdpSocket, gateway: Option<SocketAddr>) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_read_timeout(Some(Duration::from_millis(25)))?;
        listener.set_nonblocking(true)?;
        let snapshot = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let epoch = Instant::now();
        let worker = {
            let stop = Arc::clone(&stop);
            let snapshot = Arc::clone(&snapshot);
            thread::Builder::new()
                .name("Horloge Link".into())
                .spawn(move || observe(listener, socket, epoch, snapshot, stop, gateway))?
        };
        Ok(Self {
            epoch,
            snapshot,
            stop,
            worker: Some(worker),
        })
    }

    pub fn sample(&self) -> Option<LinkBeat> {
        let (timeline, offset, peers, valid_until, via_carabiner) =
            (*self.snapshot.lock().ok()?)?;
        (Instant::now() < valid_until).then(|| {
            let mut beat = timeline.at(self.epoch.elapsed().as_secs_f64() * 1e6 + offset, peers);
            beat.via_carabiner = via_carabiner;
            beat
        })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.worker.take() {
            let _ = thread.join();
        }
    }
}

fn field<'a>(mut payload: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    while !payload.is_empty() {
        let length = u32::from_be_bytes(payload.get(4..8)?.try_into().ok()?) as usize;
        let body = payload.get(8..)?;
        let value = body.get(..length)?;
        if payload.get(..4)? == tag {
            return Some(value);
        }
        payload = body.get(length..)?;
    }
    None
}

fn number(bytes: &[u8]) -> Option<i64> {
    Some(i64::from_be_bytes(bytes.try_into().ok()?))
}

fn receive_announcement(
    packet: &[u8],
    sender: SocketAddr,
    now: Instant,
    peers: &mut Peers,
) -> Option<()> {
    if packet.get(..8)? != DISCOVERY || packet.get(10..12)? != [0, 0] {
        return None;
    }
    let id: Id = packet.get(12..20)?.try_into().ok()?;
    if packet[8] == 3 {
        if peers
            .get(&id)
            .is_some_and(|p| sender.ip() == std::net::IpAddr::V4(*p.endpoint.ip()))
        {
            peers.remove(&id);
        }
        return Some(());
    }
    if !matches!(packet[8], 1 | 2) || packet[9] == 0 {
        return None;
    }
    let payload = packet.get(20..)?;
    let session = field(payload, b"sess")?.try_into().ok()?;
    let data = field(payload, b"tmln")?;
    let period = number(data.get(..8)?)?;
    if !(10_000..=60_000_000).contains(&period) {
        return None;
    }
    let timeline = Timeline {
        period,
        microbeats: number(data.get(8..16)?)?,
        origin: number(data.get(16..)?)?,
    };
    let endpoint = field(payload, b"mep4")?;
    let ip = Ipv4Addr::from(<[u8; 4]>::try_from(endpoint.get(..4)?).ok()?);
    let port = u16::from_be_bytes(endpoint.get(4..)?.try_into().ok()?);
    if sender.ip() != std::net::IpAddr::V4(ip)
        || port == 0
        || ip.is_multicast()
        || ip.is_unspecified()
    {
        return None;
    }
    let expires = now + Duration::from_secs(u64::from(packet[9]));
    if peers.len() < 64 || peers.contains_key(&id) {
        peers.insert(
            id,
            Peer {
                session,
                timeline,
                endpoint: SocketAddrV4::new(ip, port),
                expires,
            },
        );
    }
    Some(())
}

fn append_field(message: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]) {
    message.extend_from_slice(tag);
    message.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    message.extend_from_slice(bytes);
}

fn measure(socket: &UdpSocket, peer: Peer, epoch: Instant) -> Option<(i64, f64)> {
    let sent = epoch.elapsed().as_micros() as i64;
    let mut ping = MEASUREMENT.to_vec();
    ping.push(1);
    append_field(&mut ping, b"__ht", &sent.to_be_bytes());
    socket.send_to(&ping, peer.endpoint).ok()?;
    let mut buffer = [0u8; 512];
    let (len, sender) = socket.recv_from(&mut buffer).ok()?;
    let received = epoch.elapsed().as_micros() as i64;
    let pong = &buffer[..len];
    if sender != SocketAddr::V4(peer.endpoint)
        || pong.get(..8)? != MEASUREMENT
        || pong.get(8)? != &2
    {
        return None;
    }
    let body = pong.get(9..)?;
    if field(body, b"sess")? != peer.session || number(field(body, b"__ht")?)? != sent {
        return None;
    }
    let shared = number(field(body, b"__gt")?)?;
    Some((
        received - sent,
        shared as f64 - (sent as f64 + received as f64) * 0.5,
    ))
}

// The optional local Carabiner daemon embeds the Ableton SDK. Query its
// current status without changing the session tempo or transport.
struct Gateway {
    address: SocketAddr,
    reader: Option<BufReader<TcpStream>>,
    next: Instant,
    latest: Snapshot,
}

impl Gateway {
    fn read_status_line(reader: &mut BufReader<TcpStream>, deadline: Instant) -> io::Result<String> {
        let mut line = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if reader.buffer().is_empty() {
                reader.get_ref().set_read_timeout(Some(remaining))?;
            }
            let chunk = reader.fill_buf()?;
            let end = chunk.iter().position(|&b| b == b'\n');
            let count = end.map_or(chunk.len(), |i| i + 1);
            if count == 0 || line.len() + count > 1024 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            line.extend_from_slice(&chunk[..count]);
            reader.consume(count);
            if end.is_some() {
                return String::from_utf8(line).map_err(|_| io::ErrorKind::InvalidData.into());
            }
        }
    }

    fn poll(&mut self, epoch: Instant) -> Snapshot {
        let now = Instant::now();
        if now >= self.next {
            match self.read_status(epoch) {
                Ok(s) => {
                    self.latest = s;
                    self.next = now + Duration::from_millis(240);
                }
                Err(_) => {
                    self.reader = None;
                    self.latest = None;
                    self.next = now + Duration::from_secs(2);
                }
            }
        }
        self.latest
    }

    fn read_status(&mut self, epoch: Instant) -> io::Result<Snapshot> {
        if let Some(reader) = &mut self.reader {
            reader.get_mut().write_all(b"status\n")?;
        } else {
            let stream = TcpStream::connect_timeout(&self.address, Duration::from_millis(45))?;
            stream.set_write_timeout(Some(Duration::from_millis(50)))?;
            self.reader = Some(BufReader::new(stream));
        }
        let line = Self::read_status_line(
            self.reader.as_mut().unwrap(),
            Instant::now() + Duration::from_millis(75),
        )?;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, tr!("Invalid Carabiner response", "Réponse Carabiner invalide"));
        if !line.starts_with("status {") || !line.ends_with('\n') {
            return Err(invalid());
        }
        let tokens: Vec<_> = line.split_whitespace().collect();
        let value = |key: &str| tokens.windows(2).find(|w| w[0] == key).map(|w| w[1]);
        let count: usize = value(":peers")
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
        if count == 0 {
            return Ok(None);
        }
        let bpm: f64 = value(":bpm")
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
        let beat: f64 = value(":beat")
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
        if !(1.0..=6000.0).contains(&bpm) || !beat.is_finite() {
            return Err(invalid());
        }
        let now = Instant::now();
        let age = now.duration_since(epoch).as_secs_f64() * 1e6;
        let period = (60e6 / bpm).round() as i64;
        // On Windows the SDK's :start is the QPC timestamp of beat zero.
        // Use that anchor only if it agrees with the current SDK beat.
        let start: i64 = value(":start")
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
        let clock =
            qpc_micros().filter(|t| (((*t - start as f64) * bpm / 60e6) - beat).abs() < 0.25);
        let beat_now = clock.map_or(beat, |t| (t - start as f64) * bpm / 60e6);
        let tl = Timeline {
            period,
            microbeats: (beat_now * 1e6).round() as i64,
            origin: age.round() as i64,
        };
        Ok(Some((
            tl,
            0.,
            count,
            now + Duration::from_millis(650),
            true,
        )))
    }
}

#[cfg(windows)]
fn qpc_micros() -> Option<f64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
    }
    let (mut count, mut freq) = (0i64, 0i64);
    unsafe {
        if QueryPerformanceFrequency(&mut freq) == 0
            || freq == 0
            || QueryPerformanceCounter(&mut count) == 0
        {
            return None;
        }
    }
    Some(count as f64 * 1e6 / freq as f64)
}
#[cfg(not(windows))]
fn qpc_micros() -> Option<f64> {
    None
}

fn observe(
    listener: UdpSocket,
    socket: UdpSocket,
    epoch: Instant,
    snapshot: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    gateway: Option<SocketAddr>,
) {
    let mut gateway = gateway.map(|address| Gateway {
        address,
        reader: None,
        next: epoch,
        latest: None,
    });
    let mut peers = Peers::new();
    let mut active = None;
    let mut measurements = VecDeque::new();
    let mut next_ping = epoch;
    let mut last_pong = epoch;
    let mut activated = epoch;
    let mut deferred = BTreeMap::<Id, Instant>::new();
    let mut buffer = [0u8; 512];
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        for _ in 0..64 {
            let Ok((n, sender)) = listener.recv_from(&mut buffer) else {
                break;
            };
            receive_announcement(&buffer[..n], sender, now, &mut peers);
        }
        peers.retain(|_, p| now < p.expires);
        deferred.retain(|id, until| peers.contains_key(id) && now < *until);
        let selected = active
            .map(|(id, _, _)| id)
            .filter(|id| peers.contains_key(id) && !deferred.contains_key(id))
            .or_else(|| peers.keys().find(|id| !deferred.contains_key(*id)).copied());
        let mut current = None;
        if let Some((id, peer)) = selected.and_then(|id| peers.get(&id).map(|p| (id, *p))) {
            let identity = Some((id, peer.session, peer.endpoint));
            if identity != active {
                measurements.clear();
                active = identity;
                next_ping = now;
                activated = now;
            }
            if now >= next_ping {
                if let Some(m) = measure(&socket, peer, epoch) {
                    measurements.push_back(m);
                    if measurements.len() > 12 {
                        measurements.pop_front();
                    }
                    last_pong = Instant::now();
                }
                next_ping =
                    now + Duration::from_millis(if measurements.len() < 4 { 45 } else { 250 });
            }
            // A peer can advertise on several interfaces. Its first route may
            // disappear while other nodes still publish a usable session clock.
            if peers.len() > 1
                && now.duration_since(activated.max(last_pong)) > Duration::from_secs(2)
            {
                deferred.insert(id, now + Duration::from_secs(4));
            }
            let valid_until = peer.expires.min(last_pong + Duration::from_secs(2));
            if now < valid_until {
                if let Some(&(_, offset)) = measurements.iter().min_by_key(|(rtt, _)| *rtt) {
                    let count = peers.values().filter(|p| p.session == peer.session).count();
                    current = Some((peer.timeline, offset, count, valid_until, false));
                }
            }
        } else {
            active = None;
        }
        if current.is_none() {
            current = gateway.as_mut().and_then(|g| g.poll(epoch));
        } else if let Some(g) = &mut gateway {
            g.reader = None; // discard pending status updates while multicast is authoritative
            g.latest = None;
        }
        if let Ok(mut guard) = snapshot.lock() {
            *guard = current;
        }
        thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(windows)]
fn multicast_socket() -> io::Result<UdpSocket> {
    use std::os::windows::io::{AsRawSocket, FromRawSocket};
    #[repr(C)]
    struct Address {
        family: u16,
        port: u16,
        addr: u32,
        padding: [u8; 8],
    }
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn socket(af: i32, ty: i32, protocol: i32) -> usize;
        fn setsockopt(s: usize, level: i32, opt: i32, val: *const i32, len: i32) -> i32;
        fn bind(s: usize, addr: *const Address, len: i32) -> i32;
        fn WSAGetLastError() -> i32;
    }
    // Let std initialize Winsock. SO_REUSEADDR must precede bind because
    // rekordbox shares this exact multicast port on the same Windows PC.
    let _winsock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let socket = unsafe {
        let raw = socket(2, 2, 17);
        if raw == usize::MAX {
            return Err(io::Error::from_raw_os_error(WSAGetLastError()));
        }
        let owner = UdpSocket::from_raw_socket(raw as _);
        let address = Address {
            family: 2,
            port: PORT.to_be(),
            addr: 0,
            padding: [0; 8],
        };
        if setsockopt(owner.as_raw_socket() as usize, 0xffff, 4, &1, 4) != 0
            || bind(raw, &address, std::mem::size_of::<Address>() as i32) != 0
        {
            return Err(io::Error::from_raw_os_error(WSAGetLastError()));
        }
        owner
    };
    let mut joined = false;
    let mut last_error = None;
    for ip in interface_addresses() {
        match socket.join_multicast_v4(&GROUP, &ip) {
            Ok(()) => joined = true,
            Err(e) => last_error = Some(e),
        }
    }
    if joined {
        Ok(socket)
    } else {
        Err(last_error.unwrap_or(io::ErrorKind::AddrNotAvailable.into()))
    }
}

#[cfg(windows)]
fn interface_addresses() -> Vec<Ipv4Addr> {
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetIpAddrTable(table: *mut u32, size: *mut u32, order: i32) -> u32;
    }
    let mut result = vec![Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST];
    let mut size = 0;
    unsafe {
        GetIpAddrTable(std::ptr::null_mut(), &mut size, 0);
    }
    if !(4..=1_000_000).contains(&size) {
        return result;
    }
    let mut rows = vec![0u32; (size as usize).div_ceil(4)];
    if unsafe { GetIpAddrTable(rows.as_mut_ptr(), &mut size, 0) } == 0 {
        // MIB_IPADDRTABLE starts with a DWORD count and 24-byte MIB_IPADDRROW records.
        for row in rows[1..].chunks_exact(6).take(rows[0] as usize) {
            let ip = Ipv4Addr::from(row[0].to_ne_bytes());
            if !result.contains(&ip) {
                result.push(ip);
            }
        }
    }
    result
}

#[cfg(not(windows))]
fn multicast_socket() -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
    socket.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcement(port: u16, period: i64) -> Vec<u8> {
        let mut packet = DISCOVERY.to_vec();
        packet.extend_from_slice(&[1, 3, 0, 0]);
        packet.extend_from_slice(b"testnode");
        append_field(&mut packet, b"sess", b"showtime");
        let mut endpoint = Ipv4Addr::LOCALHOST.octets().to_vec();
        endpoint.extend_from_slice(&port.to_be_bytes());
        append_field(&mut packet, b"mep4", &endpoint);
        let timeline: Vec<_> = [period, 3_000_000, 42_000_000]
            .into_iter()
            .flat_map(i64::to_be_bytes)
            .collect();
        append_field(&mut packet, b"tmln", &timeline);
        packet
    }

    #[test]
    fn phase_tempo_and_departure_over_udp() {
        let listener = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let observer = Link::with_listener(listener, None).unwrap();
        assert!(observer.sample().is_none());
        let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let port = peer.local_addr().unwrap().port();
        let epoch = Instant::now();
        peer.send_to(&announcement(port, 468_750), address).unwrap();
        let mut bytes = [0u8; 512];
        let (n, client) = peer.recv_from(&mut bytes).unwrap();
        assert_eq!(&bytes[..9], b"_link_v\x01\x01");
        let mut pong = b"_link_v\x01\x02".to_vec();
        append_field(&mut pong, b"sess", b"showtime");
        let remote_us = 42_000_000i64 + epoch.elapsed().as_micros() as i64;
        append_field(&mut pong, b"__gt", &remote_us.to_be_bytes());
        pong.extend_from_slice(&bytes[9..n]); // opaque host-time echo in the Link protocol
        peer.send_to(&pong, client).unwrap();
        for (period, expected_bpm) in [(468_750i64, 128.), (500_000, 120.)] {
            peer.send_to(&announcement(port, period), address).unwrap();
            let deadline = Instant::now() + Duration::from_secs(1);
            let result = loop {
                if let Some(sample) = observer.sample() {
                    if (sample.bpm - expected_bpm).abs() < 0.001 {
                        break sample;
                    }
                }
                assert!(Instant::now() < deadline, "Link tempo missing");
                thread::sleep(Duration::from_millis(2));
            };
            assert_eq!(result.peers, 1);
            let expected = 3. + epoch.elapsed().as_secs_f64() * 1e6 / period as f64;
            assert!((result.beat - expected).abs() < 0.07);
            assert!((result.phase - result.beat.rem_euclid(1.)).abs() < 1e-9);
        }
        let mut goodbye = announcement(port, 500_000);
        goodbye.truncate(20);
        goodbye[8] = 3;
        peer.send_to(&goodbye, address).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while observer.sample().is_some() {
            assert!(Instant::now() < deadline, "peer departure ignored");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn gateway_preserves_buffered_lines_and_honors_the_request_deadline() {
        let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let stream = TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let (mut writer, _) = server.accept().unwrap();
        writer.write_all(b"first\nsecond\n").unwrap();
        let mut reader = BufReader::new(stream);
        let future = Instant::now() + Duration::from_secs(2);
        assert_eq!(Gateway::read_status_line(&mut reader, future).unwrap(), "first\n");
        let error = Gateway::read_status_line(&mut reader, Instant::now()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(Gateway::read_status_line(&mut reader, future).unwrap(), "second\n");
    }

    #[test]
    fn local_gateway_requires_external_peer_and_only_reads_status() {
        let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut g = Gateway {
            address: server.local_addr().unwrap(),
            reader: None,
            next: Instant::now(),
            latest: None,
        };
        let serve = thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            conn.write_all(b"status { :peers 0 :bpm 120.000 :start 42 :beat 9.5 }\n")
                .unwrap();
            let mut request = String::new();
            BufReader::new(conn.try_clone().unwrap())
                .read_line(&mut request)
                .unwrap();
            assert_eq!(request, "status\n");
            conn.write_all(b"status { :peers 1 :bpm 125.000 :start 42 :beat 15.750 }\n")
                .unwrap();
        });
        let epoch = Instant::now();
        assert!(g.read_status(epoch).unwrap().is_none());
        let (timeline, _, n, _, via_gateway) = g.read_status(epoch).unwrap().unwrap();
        let beat = timeline.at(timeline.origin as f64, n);
        assert!(via_gateway);
        assert_eq!(beat.peers, 1);
        assert_eq!(beat.bpm, 125.);
        assert!((beat.phase - 0.75).abs() < 0.000001);
        serve.join().unwrap();
    }
}
