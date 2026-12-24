use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DISCOVERY_PORT: u16 = 38471;
const MAGIC: &str = "DBAR1";
const FILE_MAGIC: &[u8; 8] = b"DBARFL2!";
const SHARE_MAGIC: &[u8; 8] = b"DBARTD1!";
const UPDATE_MAGIC: &[u8; 8] = b"DBARUP1!";
const SHARE_LIMIT: u32 = 256 * 1024;
const CONFIRM_WAIT: Duration = Duration::from_secs(60);
const PEER_ONLINE: Duration = Duration::from_secs(45);
const PEER_KEEP: Duration = Duration::from_secs(600);
const CONFIRM_AFTER: Duration = Duration::from_secs(30);
const CONFIRM_EVERY: Duration = Duration::from_secs(45);
const BEACON_EVERY: Duration = Duration::from_secs(8);
const PROBE_EVERY: Duration = Duration::from_secs(180);
const REPLY_EVERY: Duration = Duration::from_secs(8);
const MAX_NAME: usize = 24;
const PEER_CAP: usize = 64;
const CONFIRM_BATCH: usize = 3;
const INBOUND_LIMIT: usize = 24;
const UPDATE_SERVE_LIMIT: usize = 2;
const MAGIC_WAIT: Duration = Duration::from_secs(3);

static INBOUND: AtomicUsize = AtomicUsize::new(0);
static UPDATE_SERVING: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub version: String,
    pub seen: u64,
    pub online_at: u64,
    pub online: bool,
}

struct Inner {
    id: String,
    name: String,
    tcp_port: u16,
    inbox: PathBuf,
    peers: Vec<(Peer, Instant)>,
    replied: std::collections::HashMap<String, Instant>,
    checked: std::collections::HashMap<String, Instant>,
    probed: std::collections::HashMap<String, Instant>,
    status: String,
    generation: u64,
    sending: bool,
    pumping: bool,
    receiving: bool,
    queue: Vec<(String, PathBuf)>,
    confirm: Option<Arc<dyn Fn(Incoming) -> Option<PathBuf> + Send + Sync>>,
    sync: Option<Arc<dyn Fn(String) -> String + Send + Sync>>,
}

#[derive(Clone)]
pub struct Incoming {
    pub from: String,
    pub name: String,
    pub size: u64,
    pub files: u32,
    pub folder: bool,
    pub inbox: PathBuf,
}

#[derive(Clone)]
pub struct Lan {
    inner: Arc<Mutex<Inner>>,
}

impl Lan {
    pub fn start(
        id: String,
        name: String,
        inbox: PathBuf,
        confirm: Arc<dyn Fn(Incoming) -> Option<PathBuf> + Send + Sync>,
        sync: Arc<dyn Fn(String) -> String + Send + Sync>,
    ) -> Self {
        let _ = fs::create_dir_all(&inbox);
        let inner = Arc::new(Mutex::new(Inner {
            id,
            name: clean_name(&name),
            tcp_port: 0,
            inbox,
            peers: Vec::new(),
            replied: std::collections::HashMap::new(),
            checked: std::collections::HashMap::new(),
            probed: std::collections::HashMap::new(),
            status: "正在上线".into(),
            generation: 1,
            sending: false,
            pumping: false,
            receiving: false,
            queue: Vec::new(),
            confirm: Some(confirm),
            sync: Some(sync),
        }));
        let lan = Self { inner: inner.clone() };
        match TcpListener::bind("0.0.0.0:0") {
            Ok(listener) => {
                let port = listener.local_addr().map(|addr| addr.port()).unwrap_or(0);
                if let Ok(mut guard) = inner.lock() {
                    guard.tcp_port = port;
                    guard.status = format!("已上线 · {}", guard.name);
                }
                let accept_inner = inner.clone();
                thread::spawn(move || accept_loop(listener, accept_inner));
            }
            Err(err) => {
                if let Ok(mut guard) = inner.lock() {
                    guard.status = format!("接收端口打开失败：{err}");
                }
            }
        }
        match bind_discovery() {
            Ok(socket) => {
                let recv = socket.try_clone().ok();
                let send_inner = inner.clone();
                let send_sock = socket;
                thread::spawn(move || beacon_loop(send_sock, send_inner));
                if let Some(recv_sock) = recv {
                    let recv_inner = inner.clone();
                    thread::spawn(move || listen_loop(recv_sock, recv_inner));
                }
                let confirm_inner = inner.clone();
                thread::spawn(move || confirm_loop(confirm_inner));
            }
            Err(err) => {
                if let Ok(mut guard) = inner.lock() {
                    guard.status = format!("发现端口打开失败：{err}");
                }
            }
        }
        lan
    }

    pub fn snapshot(&self) -> (String, Vec<Peer>, u64) {
        let Ok(mut guard) = self.inner.lock() else {
            return ("局域网状态不可用".into(), Vec::new(), 0);
        };
        let now = Instant::now();
        guard.peers.retain(|(_, seen)| now.duration_since(*seen) <= PEER_KEEP);
        let peers = guard
            .peers
            .iter()
            .map(|(peer, seen)| {
                let mut peer = peer.clone();
                peer.online = now.duration_since(*seen) <= PEER_ONLINE;
                peer
            })
            .collect();
        (guard.status.clone(), peers, guard.generation)
    }

    pub fn tcp_port(&self) -> u16 {
        self.inner.lock().map(|guard| guard.tcp_port).unwrap_or(0)
    }

    pub fn busy(&self) -> bool {
        self.inner
            .lock()
            .map(|guard| guard.sending || guard.pumping || guard.receiving || !guard.queue.is_empty())
            .unwrap_or(true)
    }

    pub fn newer_peers(&self, local: &str) -> Vec<Peer> {
        let Ok(guard) = self.inner.lock() else { return Vec::new() };
        let now = Instant::now();
        let mut best = String::new();
        let mut found = Vec::new();
        for (peer, seen) in &guard.peers {
            if now.duration_since(*seen) > PEER_ONLINE || !crate::update::strictly_newer(&peer.version, local) {
                continue;
            }
            if best.is_empty() || crate::update::strictly_newer(&peer.version, &best) {
                best = peer.version.clone();
                found.clear();
                found.push(peer.clone());
            } else if peer.version == best {
                found.push(peer.clone());
            }
        }
        found
    }

    pub fn local_id(&self) -> String {
        self.inner.lock().map(|guard| guard.id.clone()).unwrap_or_default()
    }

    pub fn fetch_update(&self, peer_id: &str, dest: &Path) -> Result<(String, u64, [u8; 32]), String> {
        let (local_id, peer) = {
            let Ok(guard) = self.inner.lock() else {
                return Err("局域网状态不可用".into());
            };
            let peer = guard
                .peers
                .iter()
                .find(|(peer, seen)| peer.id == peer_id && seen.elapsed() <= PEER_ONLINE)
                .map(|(peer, _)| peer.clone());
            (guard.id.clone(), peer)
        };
        let Some(peer) = peer else {
            return Err("对方已离线".into());
        };
        if !crate::update::strictly_newer(&peer.version, env!("CARGO_PKG_VERSION")) {
            return Err("对方版本没有更高".into());
        }
        pull_update(&peer, &local_id, dest)
    }

    pub fn set_name(&self, name: &str) -> String {
        let cleaned = clean_name(name);
        if let Ok(mut guard) = self.inner.lock() {
            guard.name = cleaned.clone();
            guard.status = format!("已上线 · {cleaned}");
            guard.generation = guard.generation.wrapping_add(1);
        }
        cleaned
    }

    pub fn set_status(&self, status: String) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.status = status;
            guard.generation = guard.generation.wrapping_add(1);
        }
    }

    pub fn send_file(&self, peer_id: &str, path: PathBuf) {
        self.send_paths(peer_id, vec![path]);
    }

    pub fn sync_share(&self, peer_id: &str, body: &str) -> Result<String, String> {
        let peer = {
            let Ok(guard) = self.inner.lock() else {
                return Err("局域网状态不可用".into());
            };
            guard
                .peers
                .iter()
                .find(|(peer, seen)| peer.id == peer_id && seen.elapsed() <= PEER_ONLINE)
                .map(|(peer, _)| peer.clone())
        };
        let Some(peer) = peer else {
            return Err("对方已离线".into());
        };
        let reply = exchange_share(&peer, body)?;
        absorb_share(&self.inner, Some(&peer.ip), &reply);
        if let Ok(mut guard) = self.inner.lock() {
            remember_peer(&mut guard, peer);
        }
        Ok(reply)
    }

    pub fn send_paths(&self, peer_id: &str, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|path| path.exists()).collect();
        if paths.is_empty() {
            self.set_status("没有可发送的文件或文件夹。".into());
            return;
        }
        let start = {
            let Ok(mut guard) = self.inner.lock() else { return };
            if !guard.peers.iter().any(|(peer, seen)| peer.id == peer_id && seen.elapsed() <= PEER_ONLINE) {
                guard.status = "对方已离线，请重新选择。".into();
                guard.generation = guard.generation.wrapping_add(1);
                return;
            }
            for path in paths {
                guard.queue.push((peer_id.to_string(), path));
            }
            if guard.pumping {
                guard.status = "已加入发送队列。".into();
                guard.generation = guard.generation.wrapping_add(1);
                false
            } else {
                guard.pumping = true;
                true
            }
        };
        if start {
            let inner = self.inner.clone();
            thread::spawn(move || pump_send(inner));
        }
    }
}

pub fn clean_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch == '\t' || ch == '\n' || ch == '\r' || ch == '|' {
            continue;
        }
        out.push(ch);
        if out.chars().count() >= MAX_NAME {
            break;
        }
    }
    if out.is_empty() {
        host_name()
    } else {
        out
    }
}

pub fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "电脑".into())
}

pub fn new_peer_id() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    format!("{n:x}")
}

fn bind_discovery() -> std::io::Result<UdpSocket> {
    unsafe {
        let mut data: windows_sys::Win32::Networking::WinSock::WSADATA = std::mem::zeroed();
        let started = windows_sys::Win32::Networking::WinSock::WSAStartup(0x0202, &mut data);
        if started != 0 {
            return Err(std::io::Error::from_raw_os_error(started));
        }
        let raw = windows_sys::Win32::Networking::WinSock::socket(
            windows_sys::Win32::Networking::WinSock::AF_INET as i32,
            windows_sys::Win32::Networking::WinSock::SOCK_DGRAM,
            windows_sys::Win32::Networking::WinSock::IPPROTO_UDP,
        );
        if raw == windows_sys::Win32::Networking::WinSock::INVALID_SOCKET {
            return Err(std::io::Error::last_os_error());
        }
        let yes: i32 = 1;
        let _ = windows_sys::Win32::Networking::WinSock::setsockopt(
            raw,
            windows_sys::Win32::Networking::WinSock::SOL_SOCKET,
            windows_sys::Win32::Networking::WinSock::SO_REUSEADDR,
            &yes as *const i32 as *const u8,
            4,
        );
        let _ = windows_sys::Win32::Networking::WinSock::setsockopt(
            raw,
            windows_sys::Win32::Networking::WinSock::SOL_SOCKET,
            windows_sys::Win32::Networking::WinSock::SO_BROADCAST,
            &yes as *const i32 as *const u8,
            4,
        );
        let mut addr: windows_sys::Win32::Networking::WinSock::SOCKADDR_IN = std::mem::zeroed();
        addr.sin_family = windows_sys::Win32::Networking::WinSock::AF_INET;
        addr.sin_port = DISCOVERY_PORT.to_be();
        addr.sin_addr.S_un.S_addr = 0;
        let bound = windows_sys::Win32::Networking::WinSock::bind(
            raw,
            &addr as *const _ as *const windows_sys::Win32::Networking::WinSock::SOCKADDR,
            std::mem::size_of_val(&addr) as i32,
        );
        if bound != 0 {
            windows_sys::Win32::Networking::WinSock::closesocket(raw);
            return Err(std::io::Error::last_os_error());
        }
        let socket = UdpSocket::from_raw_socket(raw as _);
        let _ = socket.set_broadcast(true);
        let group = Ipv4Addr::new(239, 255, 77, 77);
        let nets = local_nets();
        if nets.is_empty() {
            let _ = socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
        } else {
            for net in &nets {
                let _ = socket.join_multicast_v4(&group, &net.ip);
            }
        }
        let _ = socket.set_read_timeout(Some(Duration::from_millis(800)));
        Ok(socket)
    }
}

fn beacon_text(guard: &Inner) -> String {
    format!("{MAGIC}\t{}\t{}\t{}\t{}\n", guard.id, guard.name, guard.tcp_port, env!("CARGO_PKG_VERSION"))
}

fn reply_text(guard: &Inner) -> String {
    format!("{MAGIC}\t{}\t{}\t{}\t{}\tR\n", guard.id, guard.name, guard.tcp_port, env!("CARGO_PKG_VERSION"))
}

fn id_slot(id: &str, span: u64) -> u64 {
    let mut hash = 2166136261u64;
    for byte in id.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(16777619);
    }
    if span == 0 { 0 } else { hash % span }
}

fn beacon_loop(socket: UdpSocket, inner: Arc<Mutex<Inner>>) {
    let mut last_probe = Instant::now() - PROBE_EVERY;
    let mut primed = false;
    loop {
        let (packet, known, id) = {
            let Ok(guard) = inner.lock() else { break };
            if guard.tcp_port == 0 {
                (None, Vec::new(), String::new())
            } else {
                let known = guard.peers.iter().map(|(peer, _)| peer.ip.clone()).collect::<Vec<_>>();
                (Some(beacon_text(&guard)), known, guard.id.clone())
            }
        };
        if let Some(packet) = packet {
            if !primed {
                thread::sleep(Duration::from_millis(id_slot(&id, 1500)));
                primed = true;
            }
            announce(&socket, packet.as_bytes());
            let wait = PROBE_EVERY + Duration::from_millis(id_slot(&id, 20_000));
            if last_probe.elapsed() >= wait {
                probe_hosts(packet.as_bytes(), &known);
                last_probe = Instant::now();
            }
        }
        thread::sleep(BEACON_EVERY);
    }
}

fn announce(fallback: &UdpSocket, packet: &[u8]) {
    let nets = local_nets();
    let group = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(239, 255, 77, 77), DISCOVERY_PORT));
    let mut sent = false;
    for net in &nets {
        let Ok(sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(net.ip, 0))) else { continue };
        let _ = sock.set_broadcast(true);
        set_multicast_if(&sock, net.ip);
        let directed = SocketAddr::V4(SocketAddrV4::new(broadcast_addr(net.ip, net.prefix), DISCOVERY_PORT));
        let _ = sock.send_to(packet, directed);
        let _ = sock.send_to(packet, group);
        sent = true;
    }
    let _ = fallback.send_to(packet, SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT)));
    if !sent {
        let _ = fallback.send_to(packet, group);
        let _ = fallback.send_to(packet, SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT)));
    }
}

fn listen_loop(socket: UdpSocket, inner: Arc<Mutex<Inner>>) {
    let mut buf = [0u8; 512];
    loop {
        let Ok((len, from)) = socket.recv_from(&mut buf) else { continue };
        let SocketAddr::V4(v4) = from else { continue };
        if !lan_ip(*v4.ip()) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&buf[..len]) else { continue };
        let mut parts = text.trim().split('\t');
        if parts.next() != Some(MAGIC) {
            continue;
        }
        let (Some(id), Some(name), Some(port)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(port) = port.parse::<u16>() else { continue };
        let version_field = parts.next().unwrap_or("");
        let flag = parts.next().unwrap_or("");
        let is_reply = version_field == "R" || flag == "R";
        let version = if version_field == "R" {
            String::new()
        } else {
            crate::update::clean_version(version_field)
        };
        if id.is_empty() || port == 0 {
            continue;
        }
        let Ok(mut guard) = inner.lock() else { break };
        if guard.id == id {
            continue;
        }
        let reply = if !is_reply && !v4.ip().is_loopback() && guard.tcp_port != 0 {
            let due = guard
                .replied
                .get(id)
                .map(|seen| seen.elapsed() >= REPLY_EVERY)
                .unwrap_or(true);
            if due {
                guard.replied.insert(id.to_string(), Instant::now());
                Some(reply_text(&guard))
            } else {
                None
            }
        } else {
            None
        };
        remember_peer(
            &mut guard,
            Peer {
                id: id.to_string(),
                name: clean_name(name),
                ip: v4.ip().to_string(),
                port,
                version,
                seen: 0,
                online_at: 0,
                online: true,
            },
        );
        drop(guard);
        if let Some(packet) = reply {
            let dest = SocketAddr::V4(SocketAddrV4::new(*v4.ip(), DISCOVERY_PORT));
            let _ = socket.send_to(packet.as_bytes(), dest);
            if v4.port() != DISCOVERY_PORT {
                let _ = socket.send_to(
                    packet.as_bytes(),
                    SocketAddr::V4(SocketAddrV4::new(*v4.ip(), v4.port())),
                );
            }
        }
    }
}

fn probe_hosts(packet: &[u8], known: &[String]) {
    for net in local_nets() {
        if net.ip.is_link_local() || net.prefix < 24 || net.prefix >= 31 {
            continue;
        }
        let Ok(sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(net.ip, 0))) else { continue };
        let host_bits = 32 - net.prefix;
        let mask = !0u32 << host_bits;
        let base = u32::from(net.ip) & mask;
        let count = 1u32 << host_bits;
        let mut sent = 0u32;
        for host in 1..count.saturating_sub(1) {
            let ip = Ipv4Addr::from(base + host);
            if ip == net.ip || known.iter().any(|item| item == &ip.to_string()) {
                continue;
            }
            let _ = sock.send_to(packet, SocketAddr::V4(SocketAddrV4::new(ip, DISCOVERY_PORT)));
            sent += 1;
            if sent % 16 == 0 {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn pump_send(inner: Arc<Mutex<Inner>>) {
    loop {
        let job = {
            let Ok(mut guard) = inner.lock() else { return };
            let Some((peer_id, path)) = guard.queue.first().cloned() else {
                guard.pumping = false;
                guard.sending = false;
                return;
            };
            let peer = guard
                .peers
                .iter()
                .find(|(peer, seen)| peer.id == peer_id && seen.elapsed() <= PEER_ONLINE)
                .map(|(peer, _)| peer.clone());
            let Some(peer) = peer else {
                guard.queue.clear();
                guard.pumping = false;
                guard.sending = false;
                guard.status = "对方已离线，发送已取消。".into();
                guard.generation = guard.generation.wrapping_add(1);
                return;
            };
            guard.queue.remove(0);
            guard.sending = true;
            (peer, path)
        };
        let label = file_label(&job.1);
        let peer_name = job.0.name.clone();
        set_progress(&inner, format!("正在准备 {label}"));
        let result = send_one(&job.0, &job.1, &inner);
        if let Ok(mut guard) = inner.lock() {
            guard.sending = false;
            guard.status = match result {
                Ok(()) => format!("已发给 {peer_name}：{label}"),
                Err(err) => format!("发送失败：{err}"),
            };
            guard.generation = guard.generation.wrapping_add(1);
        }
    }
}

fn accept_loop(listener: TcpListener, inner: Arc<Mutex<Inner>>) {
    for stream in listener.incoming().flatten() {
        let peer_ip = stream.peer_addr().ok().and_then(|addr| match addr {
            SocketAddr::V4(v4) if lan_ip(*v4.ip()) => Some(v4.ip().to_string()),
            _ => None,
        });
        let Some(peer_ip) = peer_ip else { continue };
        if INBOUND.load(Ordering::SeqCst) >= INBOUND_LIMIT {
            continue;
        }
        INBOUND.fetch_add(1, Ordering::SeqCst);
        let inner = inner.clone();
        thread::spawn(move || {
            match receive_one(stream, &inner, &peer_ip) {
                Ok(name) if name.is_empty() => {}
                Ok(name) => set_idle_status(&inner, format!("收到 {peer_ip} 的文件：{name}")),
                Err(err) if err.is_empty() => {}
                Err(err) => set_idle_status(&inner, format!("接收失败：{err}")),
            }
            INBOUND.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

fn receive_one(mut stream: TcpStream, inner: &Arc<Mutex<Inner>>, peer_ip: &str) -> Result<String, String> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(MAGIC_WAIT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    let mut magic = [0u8; 8];
    match stream.read(&mut magic) {
        Ok(0) => return Err(String::new()),
        Ok(n) if n < magic.len() => {
            stream.read_exact(&mut magic[n..]).map_err(io_text)?;
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof || err.kind() == std::io::ErrorKind::ConnectionReset => {
            return Err(String::new());
        }
        Err(err) => return Err(io_text(err)),
    }
    if &magic == b"DBARFILE" {
        let _ = stream.write_all(b"NO\n");
        return Err("对方还是旧版本，请两边都换成新的桌面条".into());
    }
    if &magic == SHARE_MAGIC {
        handle_share(stream, inner, peer_ip)?;
        return Ok(String::new());
    }
    if &magic == UPDATE_MAGIC {
        handle_update(stream, inner, peer_ip)?;
        return Ok(String::new());
    }
    if &magic != FILE_MAGIC {
        let _ = stream.write_all(b"NO\n");
        return Err("不是桌面条的文件".into());
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(180)));
    if let Ok(mut guard) = inner.lock() {
        guard.receiving = true;
    }
    let result = receive_file(stream, inner, peer_ip);
    if let Ok(mut guard) = inner.lock() {
        guard.receiving = false;
    }
    result
}

fn receive_file(mut stream: TcpStream, inner: &Arc<Mutex<Inner>>, peer_ip: &str) -> Result<String, String> {
    let kind = read_u8(&mut stream)?;
    let name = read_name(&mut stream)?;
    let size = read_u64(&mut stream)?;
    let files = read_u32(&mut stream)?;
    if files == 0 || files > 20000 {
        let _ = stream.write_all(b"NO\n");
        return Err("项目数量无效".into());
    }
    let folder = kind == 1;
    let (confirm, inbox) = {
        let guard = inner.lock().map_err(|_| "收件箱不可用".to_string())?;
        (guard.confirm.clone(), guard.inbox.clone())
    };
    set_receive_progress(inner, format!("等待确认：{name}"));
    let Some(confirm) = confirm else {
        let _ = stream.write_all(b"NO\n");
        return Err("无法弹出确认".into());
    };
    let chosen = confirm(Incoming {
        from: peer_ip.to_string(),
        name: name.clone(),
        size,
        files,
        folder,
        inbox: inbox.clone(),
    });
    let Some(dir) = chosen else {
        let _ = stream.write_all(b"NO\n");
        return Err("已拒绝或对方取消".into());
    };
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    stream.write_all(b"YES\n").map_err(io_text)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    let dest_root = if folder {
        let root = unique_path(&dir, &name);
        fs::create_dir_all(&root).map_err(|err| err.to_string())?;
        root
    } else {
        dir
    };
    let mut done = 0u64;
    let mut last_note = Instant::now();
    let mut saved = name.clone();
    for _ in 0..files.max(1) {
        let entry_kind = read_u8(&mut stream)?;
        let rel = read_name(&mut stream)?;
        if entry_kind == 1 {
            let target = if folder { dest_root.join(safe_rel(&rel)?) } else { dest_root.clone() };
            fs::create_dir_all(&target).map_err(|err| err.to_string())?;
            continue;
        }
        let file_size = read_u64(&mut stream)?;
        let dest = if folder {
            let target = dest_root.join(safe_rel(&rel)?);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            }
            target
        } else {
            unique_path(&dest_root, &name)
        };
        saved = dest.file_name().and_then(|s| s.to_str()).unwrap_or(&name).to_string();
        let part = dest.with_extension("dbpart");
        let mut file = File::create(&part).map_err(|err| err.to_string())?;
        let mut left = file_size;
        let mut buf = [0u8; 64 * 1024];
        while left > 0 {
            let want = buf.len().min(left as usize);
            let got = stream.read(&mut buf[..want]).map_err(io_text)?;
            if got == 0 {
                let _ = fs::remove_file(&part);
                return Err("传送中断".into());
            }
            file.write_all(&buf[..got]).map_err(|err| err.to_string())?;
            left -= got as u64;
            done += got as u64;
            if last_note.elapsed() >= Duration::from_millis(400) || left == 0 {
                set_receive_progress(inner, format!("{} 正在接收 {name} {}", percent(done, size), human(done)));
                last_note = Instant::now();
            }
        }
        file.flush().map_err(|err| err.to_string())?;
        drop(file);
        if dest.exists() {
            let _ = fs::remove_file(&dest);
        }
        fs::rename(&part, &dest).map_err(|err| err.to_string())?;
        if !folder {
            break;
        }
    }
    stream.write_all(b"OK\n").map_err(io_text)?;
    Ok(if folder { name } else { saved })
}

fn send_one(peer: &Peer, path: &Path, inner: &Arc<Mutex<Inner>>) -> Result<(), String> {
    let folder = path.is_dir();
    if !folder && !path.is_file() {
        return Err("只能发送文件或文件夹".into());
    }
    let name = safe_filename(path.file_name().and_then(|s| s.to_str()).unwrap_or("file"));
    set_progress(inner, format!("正在统计 {name}"));
    let entries = collect_entries(path)?;
    let size = entries.iter().map(|entry| entry.size).sum::<u64>();
    let files = entries.len() as u32;
    let addr = format!("{}:{}", peer.ip, peer.port);
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|_| "对方地址无效".to_string())?,
        Duration::from_secs(4),
    )
    .map_err(io_text)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(CONFIRM_WAIT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(180)));
    stream.write_all(FILE_MAGIC).map_err(io_text)?;
    stream.write_all(&[if folder { 1 } else { 0 }]).map_err(io_text)?;
    write_name(&mut stream, &name)?;
    stream.write_all(&size.to_le_bytes()).map_err(io_text)?;
    stream.write_all(&files.to_le_bytes()).map_err(io_text)?;
    stream.flush().map_err(io_text)?;
    set_progress(inner, format!("等待 {} 确认接收 {}，1 分钟内无响应将取消", peer.name, name));
    let reply = read_reply(&mut stream).map_err(|err| {
        if err.contains("超时") { "对方1分钟没有确认，已取消".into() } else { err }
    })?;
    if reply.starts_with("NO") {
        return Err("对方拒绝了，或1分钟内没有确认".into());
    }
    if !reply.starts_with("YES") {
        return Err("对方没有确认接收".into());
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    let mut done = 0u64;
    let mut last_note = Instant::now();
    let mut buf = [0u8; 64 * 1024];
    for entry in &entries {
        stream.write_all(&[if entry.dir { 1 } else { 0 }]).map_err(io_text)?;
        write_name(&mut stream, &entry.rel)?;
        if entry.dir {
            continue;
        }
        stream.write_all(&entry.size.to_le_bytes()).map_err(io_text)?;
        let mut file = File::open(&entry.path).map_err(|err| err.to_string())?;
        let mut left = entry.size;
        while left > 0 {
            let want = buf.len().min(left as usize);
            let got = file.read(&mut buf[..want]).map_err(|err| err.to_string())?;
            if got == 0 {
                return Err("文件读取中断".into());
            }
            stream.write_all(&buf[..got]).map_err(io_text)?;
            left -= got as u64;
            done += got as u64;
            if last_note.elapsed() >= Duration::from_millis(400) || done == size {
                set_progress(inner, format!("{} 正在发给 {} {} {}", percent(done, size), peer.name, name, human(done)));
                last_note = Instant::now();
            }
        }
    }
    stream.flush().map_err(io_text)?;
    set_progress(inner, format!("已发完 {name}，等待对方写入磁盘"));
    let ack_secs = (size / (2 * 1024 * 1024)).clamp(90, 7200);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(ack_secs)));
    let reply = read_reply(&mut stream)?;
    if reply.starts_with("OK") {
        Ok(())
    } else {
        Err("对方没有确认收到".into())
    }
}

struct Entry {
    rel: String,
    path: PathBuf,
    dir: bool,
    size: u64,
}

fn collect_entries(path: &Path) -> Result<Vec<Entry>, String> {
    if path.is_file() {
        let size = path.metadata().map_err(|err| err.to_string())?.len();
        let rel = safe_filename(path.file_name().and_then(|s| s.to_str()).unwrap_or("file"));
        return Ok(vec![Entry { rel, path: path.to_path_buf(), dir: false, size }]);
    }
    let mut entries = Vec::new();
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let reader = fs::read_dir(&dir).map_err(|err| err.to_string())?;
        for item in reader.flatten() {
            let child = item.path();
            let meta = fs::symlink_metadata(&child).map_err(|err| err.to_string())?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = child.strip_prefix(path).map_err(|err| err.to_string())?;
            let rel = rel_text(rel)?;
            if meta.is_dir() {
                entries.push(Entry { rel, path: child.clone(), dir: true, size: 0 });
                stack.push(child);
            } else if meta.is_file() {
                entries.push(Entry { rel, path: child, dir: false, size: meta.len() });
            }
        }
    }
    if entries.is_empty() {
        entries.push(Entry { rel: ".".into(), path: path.to_path_buf(), dir: true, size: 0 });
    }
    if entries.len() > 20000 {
        return Err("文件夹里的项目太多".into());
    }
    Ok(entries)
}

fn rel_text(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for part in path.components() {
        let text = part.as_os_str().to_str().ok_or_else(|| "路径无效".to_string())?;
        if text == "." || text == ".." || text.contains(':') {
            return Err("路径无效".into());
        }
        parts.push(text.to_string());
    }
    if parts.is_empty() {
        return Err("路径无效".into());
    }
    Ok(parts.join("/"))
}

fn safe_rel(rel: &str) -> Result<PathBuf, String> {
    if rel == "." {
        return Ok(PathBuf::new());
    }
    let mut out = PathBuf::new();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return Err("路径无效".into());
        }
        out.push(safe_filename(part));
    }
    if out.as_os_str().is_empty() {
        return Err("路径无效".into());
    }
    Ok(out)
}

fn peer_online(inner: &Arc<Mutex<Inner>>, id: &str, peer_ip: &str) -> bool {
    let Ok(guard) = inner.lock() else { return false };
    guard.peers.iter().any(|(peer, seen)| peer.id == id && peer.ip == peer_ip && seen.elapsed() <= PEER_ONLINE)
}

fn handle_update(mut stream: TcpStream, inner: &Arc<Mutex<Inner>>, peer_ip: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let id = read_name(&mut stream)?;
    let _their_version = read_name(&mut stream).unwrap_or_default();
    if !peer_online(inner, &id, peer_ip) {
        let _ = stream.write_all(b"NO\n");
        return Ok(());
    }
    let slot = UPDATE_SERVING.fetch_add(1, Ordering::SeqCst);
    if slot >= UPDATE_SERVE_LIMIT {
        UPDATE_SERVING.fetch_sub(1, Ordering::SeqCst);
        let _ = stream.write_all(b"BUSY\n");
        return Ok(());
    }
    let served = serve_update(&mut stream);
    UPDATE_SERVING.fetch_sub(1, Ordering::SeqCst);
    served
}

fn serve_update(mut stream: &mut TcpStream) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "程序读不到".to_string())?;
    let bytes = fs::read(&exe).map_err(|_| "程序读不到".to_string())?;
    let size = bytes.len() as u64;
    if size == 0 || size > crate::update::UPDATE_LIMIT || !crate::update::looks_like_exe(&bytes) {
        let _ = stream.write_all(b"NO\n");
        return Ok(());
    }
    let hash = crate::update::sha256_bytes(&bytes);
    stream.write_all(b"OK\n").map_err(io_text)?;
    write_name(&mut stream, env!("CARGO_PKG_VERSION"))?;
    stream.write_all(&size.to_le_bytes()).map_err(io_text)?;
    stream.write_all(&hash).map_err(io_text)?;
    stream.write_all(&bytes).map_err(io_text)?;
    stream.flush().map_err(io_text)
}

fn pull_update(peer: &Peer, local_id: &str, dest: &Path) -> Result<(String, u64, [u8; 32]), String> {
    let addr = format!("{}:{}", peer.ip, peer.port);
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|_| "对方地址无效".to_string())?,
        Duration::from_secs(4),
    )
    .map_err(io_text)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    stream.write_all(UPDATE_MAGIC).map_err(io_text)?;
    write_name(&mut stream, local_id)?;
    write_name(&mut stream, env!("CARGO_PKG_VERSION"))?;
    stream.flush().map_err(io_text)?;
    let reply = read_reply(&mut stream)?;
    if reply.starts_with("BUSY") {
        return Err("对方正忙".into());
    }
    if !reply.starts_with("OK") {
        return Err("对方没有给出新程序".into());
    }
    let version = read_name(&mut stream)?;
    let size = read_u64(&mut stream)?;
    let mut hash = [0u8; 32];
    stream.read_exact(&mut hash).map_err(io_text)?;
    if !crate::update::strictly_newer(&version, env!("CARGO_PKG_VERSION")) {
        return Err("对方版本没有更高".into());
    }
    if size == 0 || size > crate::update::UPDATE_LIMIT {
        return Err("文件大小对不上".into());
    }
    let mut file = File::create(dest).map_err(|_| "新程序写不进去".to_string())?;
    let mut left = size;
    let mut buf = [0u8; 64 * 1024];
    while left > 0 {
        let want = buf.len().min(left as usize);
        let got = stream.read(&mut buf[..want]).map_err(io_text)?;
        if got == 0 {
            let _ = fs::remove_file(dest);
            return Err("传送中断".into());
        }
        file.write_all(&buf[..got]).map_err(|_| "新程序写不进去".to_string())?;
        left -= got as u64;
    }
    file.flush().map_err(|_| "新程序写不进去".to_string())?;
    drop(file);
    if let Err(err) = crate::update::verify_exe(dest, size, &hash) {
        let _ = fs::remove_file(dest);
        return Err(err);
    }
    Ok((version, size, hash))
}

fn handle_share(mut stream: TcpStream, inner: &Arc<Mutex<Inner>>, peer_ip: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    let body = read_share_body(&mut stream)?;
    absorb_share(inner, Some(peer_ip), &body);
    let sync = {
        let guard = inner.lock().map_err(|_| "共享同步不可用".to_string())?;
        guard.sync.clone()
    };
    let reply = sync.map(|sync| sync(body)).unwrap_or_else(|| "{\"items\":[]}".into());
    write_share_body(&mut stream, &reply)
}

fn exchange_share(peer: &Peer, body: &str) -> Result<String, String> {
    let addr = format!("{}:{}", peer.ip, peer.port);
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|_| "对方地址无效".to_string())?,
        Duration::from_secs(3),
    )
    .map_err(io_text)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    stream.write_all(SHARE_MAGIC).map_err(io_text)?;
    write_share_body(&mut stream, body)?;
    read_share_body(&mut stream)
}

fn read_share_body(stream: &mut TcpStream) -> Result<String, String> {
    let len = read_u32(stream)?;
    if len == 0 || len > SHARE_LIMIT {
        return Err("共享内容无效".into());
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).map_err(io_text)?;
    String::from_utf8(buf).map_err(|_| "共享内容无效".to_string())
}

fn write_share_body(stream: &mut TcpStream, body: &str) -> Result<(), String> {
    let bytes = body.as_bytes();
    if bytes.is_empty() || bytes.len() > SHARE_LIMIT as usize {
        return Err("共享内容无效".into());
    }
    stream.write_all(&(bytes.len() as u32).to_le_bytes()).map_err(io_text)?;
    stream.write_all(bytes).map_err(io_text)?;
    stream.flush().map_err(io_text)
}

fn read_u8(stream: &mut TcpStream) -> Result<u8, String> {
    let mut buf = [0u8; 1];
    stream.read_exact(&mut buf).map_err(io_text)?;
    Ok(buf[0])
}

fn read_u32(stream: &mut TcpStream) -> Result<u32, String> {
    let mut buf = [0u8; 4];
    stream.read_exact(&mut buf).map_err(io_text)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_name(stream: &mut TcpStream) -> Result<String, String> {
    let len = read_u16(stream)?;
    if len == 0 || len > 400 {
        return Err("名称无效".into());
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).map_err(io_text)?;
    String::from_utf8(buf).map_err(|_| "名称无效".to_string())
}

fn write_name(stream: &mut TcpStream, name: &str) -> Result<(), String> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 400 {
        return Err("名称无效".into());
    }
    stream.write_all(&(bytes.len() as u16).to_le_bytes()).map_err(io_text)?;
    stream.write_all(bytes).map_err(io_text)
}

fn read_reply(stream: &mut TcpStream) -> Result<String, String> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while buf.len() < 16 {
        let got = stream.read(&mut byte).map_err(io_text)?;
        if got == 0 {
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        buf.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&buf).trim().to_string())
}

fn human(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.1}GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if n >= 1024 * 1024 {
        format!("{:.1}MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.0}KB", n as f64 / 1024.0)
    } else {
        format!("{n}B")
    }
}

fn read_u16(stream: &mut TcpStream) -> Result<u16, String> {
    let mut buf = [0u8; 2];
    stream.read_exact(&mut buf).map_err(io_text)?;
    Ok(u16::from_le_bytes(buf))
}

fn read_u64(stream: &mut TcpStream) -> Result<u64, String> {
    let mut buf = [0u8; 8];
    stream.read_exact(&mut buf).map_err(io_text)?;
    Ok(u64::from_le_bytes(buf))
}

fn io_text(err: std::io::Error) -> String {
    match err.kind() {
        std::io::ErrorKind::UnexpectedEof => "连接中断".into(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => "等待超时".into(),
        std::io::ErrorKind::ConnectionReset
        | std::io::ErrorKind::ConnectionAborted
        | std::io::ErrorKind::BrokenPipe => "对方断开了连接".into(),
        std::io::ErrorKind::ConnectionRefused => "对方没有打开接收".into(),
        _ => err.to_string(),
    }
}

fn lan_ip(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private() || ip.is_link_local()
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn remember_peer(guard: &mut Inner, peer: Peer) {
    if peer.id.is_empty() || peer.port == 0 || guard.id == peer.id {
        return;
    }
    let now = Instant::now();
    let seen = unix_now();
    if let Some(existing) = guard.peers.iter_mut().find(|(item, _)| item.id == peer.id) {
        let keep_ip = prefer_peer_ip(&existing.0.ip, &peer.ip);
        let next_ip = if keep_ip { existing.0.ip.clone() } else { peer.ip };
        let returning = !existing.0.online || existing.1.elapsed() > PEER_ONLINE;
        let version_changed = !peer.version.is_empty() && existing.0.version != peer.version;
        let changed = existing.0.name != peer.name || existing.0.ip != next_ip || existing.0.port != peer.port || returning || version_changed;
        existing.0.name = peer.name;
        existing.0.ip = next_ip;
        existing.0.port = peer.port;
        if !peer.version.is_empty() {
            existing.0.version = peer.version;
        }
        existing.0.seen = seen;
        if returning || existing.0.online_at == 0 {
            existing.0.online_at = seen;
        }
        existing.0.online = true;
        existing.1 = now;
        if changed {
            guard.generation = guard.generation.wrapping_add(1);
        }
    } else {
        if guard.peers.len() >= PEER_CAP {
            if let Some(index) = guard.peers.iter().position(|(item, seen_at)| !item.online || seen_at.elapsed() > PEER_ONLINE) {
                guard.peers.remove(index);
            } else {
                return;
            }
        }
        guard.peers.push((
            Peer {
                id: peer.id,
                name: peer.name,
                ip: peer.ip,
                port: peer.port,
                version: peer.version,
                seen,
                online_at: seen,
                online: true,
            },
            now,
        ));
        guard.generation = guard.generation.wrapping_add(1);
    }
}

fn remember_hint(guard: &mut Inner, peer: Peer) {
    if peer.id.is_empty() || peer.port == 0 || guard.id == peer.id {
        return;
    }
    if guard.peers.iter().any(|(item, _)| item.id == peer.id) {
        return;
    }
    if guard.peers.len() >= PEER_CAP {
        return;
    }
    let past = Instant::now().checked_sub(PEER_ONLINE + Duration::from_secs(1)).unwrap_or_else(Instant::now);
    guard.peers.push((
        Peer {
            id: peer.id,
            name: peer.name,
            ip: peer.ip,
            port: peer.port,
            version: peer.version,
            seen: 0,
            online_at: 0,
            online: false,
        },
        past,
    ));
    guard.generation = guard.generation.wrapping_add(1);
}

fn json_str_field(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = body.find(&pat)? + pat.len();
    let rest = &body[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn json_u16_field(body: &str, key: &str) -> Option<u16> {
    let pat = format!("\"{key}\":");
    let start = body.find(&pat)? + pat.len();
    let digits: String = body[start..].chars().skip_while(|ch| ch.is_whitespace()).take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn absorb_share(inner: &Arc<Mutex<Inner>>, peer_ip: Option<&str>, body: &str) {
    if let Some(peer_ip) = peer_ip {
        learn_share_peer(inner, peer_ip, body);
    }
    let Some(json) = crate::json::parse(body) else { return };
    let Some(peers) = json.get("peers").and_then(crate::json::Json::as_arr) else { return };
    let Ok(mut guard) = inner.lock() else { return };
    for peer in peers {
        let id = peer.str_or("id", "");
        let ip = peer.str_or("ip", "");
        let port = peer.get("port").and_then(crate::json::Json::as_i64).unwrap_or(0);
        if id.is_empty() || ip.is_empty() || port <= 0 || port > u16::MAX as i64 {
            continue;
        }
        let Ok(parsed) = ip.parse::<Ipv4Addr>() else { continue };
        if !lan_ip(parsed) {
            continue;
        }
        if guard.peers.iter().any(|(known, _)| known.id == id) {
            continue;
        }
        remember_hint(
            &mut guard,
            Peer {
                id,
                name: clean_name(&peer.str_or("name", "")),
                ip,
                port: port as u16,
                version: String::new(),
                seen: 0,
                online_at: 0,
                online: false,
            },
        );
    }
}

fn learn_share_peer(inner: &Arc<Mutex<Inner>>, peer_ip: &str, body: &str) {
    let Some(id) = json_str_field(body, "from") else { return };
    let port = json_u16_field(body, "port").unwrap_or(0);
    let name = json_str_field(body, "host").filter(|name| !name.is_empty()).unwrap_or_else(|| peer_ip.to_string());
    if port == 0 {
        if let Ok(ip) = peer_ip.parse::<Ipv4Addr>() {
            let due = inner
                .lock()
                .ok()
                .map(|mut guard| {
                    let ready = guard
                        .probed
                        .get(peer_ip)
                        .map(|seen| seen.elapsed() >= PROBE_EVERY)
                        .unwrap_or(true);
                    if ready {
                        guard.probed.insert(peer_ip.to_string(), Instant::now());
                    }
                    ready
                })
                .unwrap_or(false);
            if due {
                probe_one(inner, ip);
            }
        }
        return;
    }
    let Ok(mut guard) = inner.lock() else { return };
    remember_peer(
        &mut guard,
        Peer {
            id,
            name: clean_name(&name),
            ip: peer_ip.to_string(),
            port,
            version: String::new(),
            seen: 0,
            online_at: 0,
            online: true,
        },
    );
}

fn probe_one(inner: &Arc<Mutex<Inner>>, ip: Ipv4Addr) {
    let packet = {
        let Ok(guard) = inner.lock() else { return };
        if guard.tcp_port == 0 {
            return;
        }
        beacon_text(&guard)
    };
    for net in local_nets() {
        let Ok(sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(net.ip, 0))) else { continue };
        let _ = sock.send_to(packet.as_bytes(), SocketAddr::V4(SocketAddrV4::new(ip, DISCOVERY_PORT)));
    }
}

fn confirm_loop(inner: Arc<Mutex<Inner>>) {
    loop {
        thread::sleep(Duration::from_secs(8));
        let due = {
            let Ok(mut guard) = inner.lock() else { break };
            let now = Instant::now();
            let mut due = Vec::new();
            for (peer, seen) in &guard.peers {
                if now.duration_since(*seen) < CONFIRM_AFTER || peer.port == 0 {
                    continue;
                }
                let checked = guard.checked.get(&peer.id).copied();
                if checked.map(|at| now.duration_since(at) < CONFIRM_EVERY).unwrap_or(false) {
                    continue;
                }
                due.push(peer.clone());
                if due.len() >= CONFIRM_BATCH {
                    break;
                }
            }
            for peer in &due {
                guard.checked.insert(peer.id.clone(), now);
            }
            due
        };
        for peer in due {
            let addr = format!("{}:{}", peer.ip, peer.port);
            let online = addr
                .parse()
                .ok()
                .and_then(|addr| TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok())
                .is_some();
            if online {
                if let Ok(mut guard) = inner.lock() {
                    remember_peer(&mut guard, peer);
                }
            } else if let Ok(mut guard) = inner.lock() {
                if let Some(existing) = guard.peers.iter_mut().find(|(item, _)| item.id == peer.id) {
                    if existing.1.elapsed() >= CONFIRM_AFTER {
                        if let Some(past) = Instant::now().checked_sub(PEER_ONLINE + Duration::from_secs(1)) {
                            existing.1 = past;
                        }
                        if existing.0.online {
                            existing.0.online = false;
                            guard.generation = guard.generation.wrapping_add(1);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct LocalNet {
    ip: Ipv4Addr,
    prefix: u8,
}

fn local_nets() -> Vec<LocalNet> {
    unsafe {
        let mut size = 16 * 1024u32;
        let mut buf = vec![0u8; size as usize];
        let flags = windows_sys::Win32::NetworkManagement::IpHelper::GAA_FLAG_SKIP_ANYCAST
            | windows_sys::Win32::NetworkManagement::IpHelper::GAA_FLAG_SKIP_MULTICAST
            | windows_sys::Win32::NetworkManagement::IpHelper::GAA_FLAG_SKIP_DNS_SERVER;
        let mut ret = windows_sys::Win32::NetworkManagement::IpHelper::GetAdaptersAddresses(
            windows_sys::Win32::Networking::WinSock::AF_INET as u32,
            flags,
            std::ptr::null(),
            buf.as_mut_ptr() as *mut _,
            &mut size,
        );
        if ret == 111 {
            buf.resize(size as usize, 0);
            ret = windows_sys::Win32::NetworkManagement::IpHelper::GetAdaptersAddresses(
                windows_sys::Win32::Networking::WinSock::AF_INET as u32,
                flags,
                std::ptr::null(),
                buf.as_mut_ptr() as *mut _,
                &mut size,
            );
        }
        if ret != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut adapter = buf.as_ptr() as *const windows_sys::Win32::NetworkManagement::IpHelper::IP_ADAPTER_ADDRESSES_LH;
        while !adapter.is_null() {
            let item = &*adapter;
            if item.OperStatus == windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp {
                let mut uni = item.FirstUnicastAddress;
                while !uni.is_null() {
                    let addr = &*uni;
                    if !addr.Address.lpSockaddr.is_null()
                        && addr.Address.iSockaddrLength >= std::mem::size_of::<windows_sys::Win32::Networking::WinSock::SOCKADDR_IN>() as i32
                    {
                        let sa = &*(addr.Address.lpSockaddr as *const windows_sys::Win32::Networking::WinSock::SOCKADDR_IN);
                        if sa.sin_family == windows_sys::Win32::Networking::WinSock::AF_INET {
                            let ip = Ipv4Addr::from(u32::from_be(sa.sin_addr.S_un.S_addr));
                            let prefix = addr.OnLinkPrefixLength;
                            if lan_ip(ip) && !ip.is_loopback() && prefix > 0 && prefix < 31 && !out.iter().any(|net: &LocalNet| net.ip == ip) {
                                out.push(LocalNet { ip, prefix });
                            }
                        }
                    }
                    uni = addr.Next;
                }
            }
            adapter = item.Next;
        }
        out
    }
}

fn broadcast_addr(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let mask = if prefix == 0 { 0 } else { !0u32 << (32 - prefix) };
    Ipv4Addr::from(u32::from(ip) | !mask)
}

fn same_subnet(ip: Ipv4Addr, net: &LocalNet) -> bool {
    if net.prefix == 0 || net.prefix >= 32 {
        return false;
    }
    let mask = !0u32 << (32 - net.prefix);
    (u32::from(ip) & mask) == (u32::from(net.ip) & mask)
}

fn ip_rank(ip: Ipv4Addr, nets: &[LocalNet]) -> u8 {
    let on_lan = nets.iter().any(|net| same_subnet(ip, net));
    if on_lan && !ip.is_link_local() {
        3
    } else if on_lan {
        2
    } else if ip.is_private() {
        1
    } else {
        0
    }
}

fn prefer_peer_ip(current: &str, incoming: &str) -> bool {
    let Ok(current) = current.parse::<Ipv4Addr>() else { return false };
    let Ok(incoming) = incoming.parse::<Ipv4Addr>() else { return true };
    let nets = local_nets();
    ip_rank(current, &nets) > ip_rank(incoming, &nets)
}

fn set_multicast_if(socket: &UdpSocket, ip: Ipv4Addr) {
    unsafe {
        let addr = u32::from(ip).to_be();
        let _ = windows_sys::Win32::Networking::WinSock::setsockopt(
            socket.as_raw_socket() as _,
            windows_sys::Win32::Networking::WinSock::IPPROTO_IP,
            windows_sys::Win32::Networking::WinSock::IP_MULTICAST_IF,
            &addr as *const u32 as *const u8,
            4,
        );
    }
}

fn safe_filename(name: &str) -> String {
    let base = Path::new(name).file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let mut out = String::new();
    for ch in base.chars() {
        if ch.is_control() || "<>:\"/\\|?*".contains(ch) {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let out = out.trim().trim_matches('.').to_string();
    if out.is_empty() { "file".into() } else { out }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str());
    for n in 2..1000 {
        let next = match ext {
            Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
            None => dir.join(format!("{stem} ({n})")),
        };
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", new_peer_id()))
}

fn file_label(path: &Path) -> String {
    path.file_name().and_then(|s| s.to_str()).unwrap_or("文件").to_string()
}

fn percent(done: u64, size: u64) -> String {
    if size == 0 {
        "100%".into()
    } else {
        format!("{}%", done.saturating_mul(100) / size)
    }
}

fn set_progress(inner: &Arc<Mutex<Inner>>, status: String) {
    if let Ok(mut guard) = inner.lock() {
        guard.status = status;
        guard.generation = guard.generation.wrapping_add(1);
    }
}

fn set_receive_progress(inner: &Arc<Mutex<Inner>>, status: String) {
    if let Ok(mut guard) = inner.lock() {
        if guard.sending {
            return;
        }
        guard.status = status;
        guard.generation = guard.generation.wrapping_add(1);
    }
}

fn set_idle_status(inner: &Arc<Mutex<Inner>>, status: String) {
    set_receive_progress(inner, status);
}
