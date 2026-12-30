//! The only way out in `hosts` mode. It runs outside, resolves names itself and lets a
//! connection through only to a listed host. It cannot see what the connection carries.
use crate::policy::{Host, Mode, Policy, Store};
use crate::{Res, clean, relay, tls};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream, ToSocketAddrs};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

const CONNECTIONS: usize = 256;
const LOGGED: usize = 1000;
const HEADER: usize = 8192;
const HELLO: usize = 1 << 16;
const PATIENCE: Duration = Duration::from_secs(20);

type Dial = dyn Fn(&Host) -> io::Result<TcpStream> + Send + Sync;

pub struct Proxy {
    store: Store,
    /// The client's own hosts, from the catalog.
    model: Vec<Host>,
    dial: Box<Dial>,
    log: Mutex<(File, HashSet<String>)>,
    open: Mutex<Vec<(u64, Host, UnixStream, TcpStream)>>,
    next: AtomicU64,
}

pub struct Refusal {
    /// The policy allows the host, but it did not answer.
    pub allowed: bool,
}

pub fn allowed(policy: &Policy, model: &[Host], host: &Host) -> bool {
    policy.network.mode == Mode::Hosts
        && !policy.network.denied.contains(host)
        && (policy.network.hosts.contains(host) || model.contains(host))
}

impl Proxy {
    pub fn new(store: &Store, model: Vec<Host>) -> Res<Arc<Self>> {
        Self::with_dial(store, model, Box::new(dial))
    }

    fn with_dial(store: &Store, model: Vec<Host>, dial: Box<Dial>) -> Res<Arc<Self>> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let log = options.open(store.root.join("network.log"))?;
        Ok(Arc::new(Self {
            store: store.clone(),
            model,
            dial,
            log: Mutex::new((log, HashSet::new())),
            open: Mutex::default(),
            next: AtomicU64::new(0),
        }))
    }

    pub fn listen(self: &Arc<Self>, listener: UnixListener) {
        let (proxy, active) = (self.clone(), Arc::new(()));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if Arc::strong_count(&active) > CONNECTIONS {
                    continue;
                }
                let (proxy, held) = (proxy.clone(), active.clone());
                thread::spawn(move || {
                    let _ = proxy.serve(stream);
                    drop(held);
                });
            }
        });
    }

    /// Reads the policy for every decision, so a change applies at once. A policy that
    /// cannot be read allows nothing.
    fn allows(&self, host: &Host) -> bool {
        let policy = self.store.load();
        policy.is_ok_and(|policy| allowed(&policy, &self.model, host))
    }

    /// Closes connections to hosts that are no longer allowed.
    pub fn recheck(&self) {
        for (_, host, inside, outside) in self.open.lock().unwrap().iter() {
            if !self.allows(host) {
                let _ = inside.shutdown(Shutdown::Both);
                let _ = outside.shutdown(Shutdown::Both);
            }
        }
    }

    /// Records each host once per run. Paths and contents never get here.
    fn note(&self, decision: &str, target: &str) {
        let line = format!("{decision} {}", clean(target, 260));
        let mut log = self.log.lock().unwrap();
        if log.1.len() < LOGGED && log.1.insert(line.clone()) {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            let _ = writeln!(log.0, "{} {line}", now.unwrap_or_default().as_secs());
        }
    }

    fn serve(&self, mut stream: UnixStream) -> io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let refuse = |stream: &mut UnixStream, status: &str| {
            // In one piece, because some clients look only at the first one.
            let end = "Content-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(format!("HTTP/1.1 {status}\r\n{end}").as_bytes())
        };
        let header = read_header(&mut stream)?;
        let mut words = header.lines().next().unwrap_or_default().split(' ');
        let (method, target) = (words.next(), words.next().unwrap_or_default());
        if method != Some("CONNECT") {
            return refuse(&mut stream, "405 Only CONNECT is supported");
        }
        let host = match Host::parse(target) {
            Ok(host) if target.contains(':') => host,
            _ => {
                self.note("refused", target);
                return refuse(&mut stream, "403 Use a full DNS name");
            }
        };
        let outside = match self.admit(&host) {
            Ok(outside) => outside,
            Err(refusal) if refusal.allowed => {
                return refuse(&mut stream, "502 Host not reachable");
            }
            Err(_) => return refuse(&mut stream, "403 Blocked by the A5OS sandbox"),
        };
        stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        self.carry(stream, outside, &host)
    }

    /// Decides about one host and connects to it.
    pub fn admit(&self, host: &Host) -> Result<TcpStream, Refusal> {
        if !self.allows(host) {
            self.note("blocked", &host.to_string());
            return Err(Refusal { allowed: false });
        }
        (self.dial)(host).map_err(|_| {
            self.note("unreachable", &host.to_string());
            Refusal { allowed: true }
        })
    }

    /// Copies both ways, once the client has asked the server for the expected name.
    pub fn carry(
        &self,
        mut stream: UnixStream,
        mut outside: TcpStream,
        host: &Host,
    ) -> io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        let Ok(hello) = read_hello(&mut stream, &host.name) else {
            // Another name on the same address could be a different service.
            self.note("mismatched", &host.to_string());
            return stream.shutdown(Shutdown::Both);
        };
        outside.write_all(&hello)?;
        self.note("allowed", &host.to_string());
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(None)?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let entry = (id, host.clone(), stream.try_clone()?, outside.try_clone()?);
        self.open.lock().unwrap().push(entry);
        // The host may have been denied between the check and this list.
        let result = if self.allows(host) {
            relay::join(stream, outside)
        } else {
            stream.shutdown(Shutdown::Both)
        };
        self.open.lock().unwrap().retain(|(other, ..)| *other != id);
        result
    }
}

fn read_header(stream: &mut impl Read) -> io::Result<String> {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        // One byte at a time, because what follows belongs to the connection.
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
        if header.len() > HEADER {
            return Err(io::Error::other("Oversized request"));
        }
    }
    String::from_utf8(header).map_err(io::Error::other)
}

/// The client's first TLS message, if it asks for the expected server.
fn read_hello(stream: &mut impl Read, name: &str) -> io::Result<Vec<u8>> {
    let (mut data, mut buffer) = (Vec::new(), [0; 4096]);
    loop {
        match tls::server_name(&data) {
            tls::Hello::Name(found) if found.eq_ignore_ascii_case(name) => return Ok(data),
            tls::Hello::Partial if data.len() < HELLO => {}
            _ => return Err(io::Error::other("Unexpected server name")),
        }
        match stream.read(&mut buffer)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            count => data.extend(&buffer[..count]),
        }
    }
}

fn dial(host: &Host) -> io::Result<TcpStream> {
    let mut last = io::Error::other("The name leads to a private address");
    for address in (host.name.as_str(), host.port).to_socket_addrs()? {
        if is_public(address.ip()) && !is_nearby(address.ip()) {
            match TcpStream::connect_timeout(&address, Duration::from_secs(10)) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error,
            }
        }
    }
    Err(last)
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, ..)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(ip) => {
            // Only global unicast, without prefixes that wrap an IPv4 address.
            let [a, b, ..] = ip.segments();
            a & 0xe000 == 0x2000
                && a != 0x2002
                && !(a == 0x2001 && (b == 0 || b == 0xdb8))
                && !(a == 0x3fff && b < 0x1000)
        }
    }
}

/// Whether this computer or its local network owns a public address.
fn is_nearby(address: IpAddr) -> bool {
    let bytes = |ip: IpAddr| match ip {
        IpAddr::V4(ip) => ip.octets().to_vec(),
        IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    let wanted = bytes(address);
    interfaces().iter().any(|(own, mask)| {
        let (own, mask) = (bytes(*own), bytes(*mask));
        let same = |((a, b), m): ((&u8, &u8), &u8)| a & m == b & m;
        own.len() == wanted.len()
            && mask.iter().any(|m| *m != 0)
            && own.iter().zip(&wanted).zip(&mask).all(same)
    })
}

fn interfaces() -> Vec<(IpAddr, IpAddr)> {
    // SAFETY: called only on addresses from getifaddrs, whose family says which type
    // they have.
    unsafe fn read(address: *const libc::sockaddr) -> Option<IpAddr> {
        unsafe {
            match i32::from(address.as_ref()?.sa_family) {
                libc::AF_INET => {
                    let ip = (*address.cast::<libc::sockaddr_in>()).sin_addr.s_addr;
                    Some(IpAddr::from(ip.to_ne_bytes()))
                }
                libc::AF_INET6 => {
                    let ip = (*address.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr;
                    Some(IpAddr::from(ip))
                }
                _ => None,
            }
        }
    }
    let mut found = Vec::new();
    // SAFETY: the list stays valid until it is freed, after the last use.
    unsafe {
        let mut list = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return found;
        }
        let mut entry = list;
        while let Some(item) = entry.as_ref() {
            if let (Some(own), Some(mask)) = (read(item.ifa_addr), read(item.ifa_netmask)) {
                found.push((own, mask));
            }
            entry = item.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Network, VERSION};
    use std::net::TcpListener;

    #[test]
    fn private_and_wrapped_addresses_are_refused() {
        for text in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.31.0.1",
            "100.100.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd7a::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
            "2001::1",
            "2001:db8::1",
            "ff02::1",
        ] {
            assert!(!is_public(text.parse().unwrap()), "{text}");
        }
        for text in [
            "1.1.1.1",
            "172.32.0.1",
            "100.63.0.1",
            "2606:4700::1",
            "2a00::1",
        ] {
            assert!(is_public(text.parse().unwrap()), "{text}");
        }
        assert!(is_nearby("127.0.0.1".parse().unwrap()));
        assert!(!is_nearby("1.1.1.1".parse().unwrap()));
        for (own, _) in interfaces() {
            assert!(is_nearby(own), "{own}");
        }
    }

    struct Setup {
        store: Store,
        policy: Policy,
        proxy: Arc<Proxy>,
        server: TcpListener,
    }

    /// The real proxy, except that every allowed host leads to a local listener.
    fn setup(name: &str) -> Setup {
        let home = std::env::temp_dir().join(format!("a5os-proxy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let store = Store::new(&home, name).unwrap();
        store.create().unwrap();
        let policy = Policy {
            version: VERSION,
            name: name.into(),
            client: None,
            read: vec![],
            write: vec![],
            caches: false,
            actions: false,
            project: None,
            network: Network {
                mode: Mode::Hosts,
                hosts: vec![Host::parse("good.example.com").unwrap()],
                denied: vec![],
                local: vec![],
                publish: vec![],
            },
        };
        store.save(&policy).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let model = vec![Host::parse("model.example.com").unwrap()];
        let dial = Box::new(move |_: &Host| TcpStream::connect(address));
        let proxy = Proxy::with_dial(&store, model, dial).unwrap();
        Setup {
            store,
            policy,
            proxy,
            server,
        }
    }

    impl Setup {
        fn connect(&self, request: &str) -> (UnixStream, String) {
            let (mut client, served) = UnixStream::pair().unwrap();
            let proxy = self.proxy.clone();
            thread::spawn(move || proxy.serve(served));
            client.write_all(request.as_bytes()).unwrap();
            let header = read_header(&mut client).unwrap();
            (client, header[9..12].into())
        }

        fn open(&self, host: &str, name: &str) -> (UnixStream, TcpStream) {
            let request = format!("CONNECT {host}:443 HTTP/1.1\r\nHost: x\r\n\r\n");
            let (mut client, status) = self.connect(&request);
            assert_eq!(status, "200");
            client.write_all(&tls::tests::hello(Some(name))).unwrap();
            (client, self.server.accept().unwrap().0)
        }
    }

    #[test]
    fn only_listed_hosts_with_a_matching_name_pass() {
        let setup = setup("pass");
        for (target, status) in [
            ("GET http://good.example.com/ HTTP/1.1", "405"),
            ("CONNECT other.example.com:443 HTTP/1.1", "403"),
            ("CONNECT good.example.com:80 HTTP/1.1", "403"),
            ("CONNECT good.example.com HTTP/1.1", "403"),
            ("CONNECT 127.0.0.1:443 HTTP/1.1", "403"),
            ("CONNECT [::1]:443 HTTP/1.1", "403"),
            (
                "CONNECT good.example.com@evil.example.com:443 HTTP/1.1",
                "403",
            ),
        ] {
            assert_eq!(
                setup.connect(&format!("{target}\r\n\r\n")).1,
                status,
                "{target}"
            );
        }
        for host in ["good.example.com", "model.example.com", "GOOD.example.com"] {
            let (mut client, mut server) = setup.open(host, &host.to_lowercase());
            let mut hello = vec![0; tls::tests::hello(Some(host)).len()];
            server.read_exact(&mut hello).unwrap();
            assert_eq!(hello, tls::tests::hello(Some(&host.to_lowercase())));
            server.write_all(b"reply").unwrap();
            let mut reply = [0; 5];
            client.read_exact(&mut reply).unwrap();
            assert_eq!(&reply, b"reply");
        }
        for name in [Some("other.example.com"), None] {
            let (mut client, status) =
                setup.connect("CONNECT good.example.com:443 HTTP/1.1\r\n\r\n");
            assert_eq!(status, "200");
            client.write_all(&tls::tests::hello(name)).unwrap();
            let (mut server, _) = setup.server.accept().unwrap();
            let mut received = Vec::new();
            server.read_to_end(&mut received).unwrap();
            assert!(received.is_empty(), "Sent data under another name");
        }
        let log = std::fs::read_to_string(setup.store.root.join("network.log")).unwrap();
        assert!(log.contains("blocked other.example.com:443") && log.contains("mismatched good"));
        std::fs::remove_dir_all(setup.store.root).unwrap();
    }

    #[test]
    fn denying_a_host_closes_its_connections() {
        let mut setup = setup("deny");
        let (mut client, server) = setup.open("good.example.com", "good.example.com");
        let (mut other, _server) = setup.open("model.example.com", "model.example.com");
        setup.policy.network.hosts.clear();
        setup.store.save(&setup.policy).unwrap();
        setup.proxy.recheck();
        assert_eq!(client.read(&mut [0; 9]).unwrap_or(0), 0);
        drop(server);
        other
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let waiting = other.read(&mut [0; 9]).unwrap_err().kind();
        assert_eq!(waiting, io::ErrorKind::WouldBlock);
        let request = "CONNECT good.example.com:443 HTTP/1.1\r\n\r\n";
        assert_eq!(setup.connect(request).1, "403");
        std::fs::write(setup.store.root.join("policy.json"), "{}").unwrap();
        assert_eq!(setup.connect(&request.replace("good", "model")).1, "403");
        std::fs::remove_dir_all(setup.store.root).unwrap();
    }
}
