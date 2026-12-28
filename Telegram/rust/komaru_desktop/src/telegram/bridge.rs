//! "Telegram over WebSocket", by `ayu/features/komaru/komaru_ws_proxy.cpp`: a
//! local MTProto proxy that goes to the servers of Telegram for web clients.

use crate::http::{Handle, Request};
use komaru_core::proxy::{Kind, Proxy};
use komaru_core::ws::{HEADER, Session, hosts};
use ring::rand::{SecureRandom, SystemRandom};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Networking::WinHttp::*;

const DOMAIN: &str = "web.telegram.org";
const PATH: &str = "/apiws";
/// The servers that worked last time, by data centers and for media.
static GOOD: Mutex<[[Option<String>; 2]; 5]> = Mutex::new([const { [None, None] }; 5]);

const FIRST_ANSWER: Duration = Duration::from_secs(5);
const MAX_CHUNK: usize = 32 * 1024;
const MAX_WAITING: usize = 16 * 1024 * 1024;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn random<const N: usize>() -> [u8; N] {
    let mut result = [0; N];
    // Windows always has them.
    SystemRandom::new().fill(&mut result).expect("random bytes");
    result
}

pub struct Bridge {
    port: u16,
    secret: [u8; 16],
    stop: Arc<AtomicBool>,
}

impl Bridge {
    /// Takes the same place as the last time, if it is known and free.
    pub fn start(last: Option<&Proxy>) -> io::Result<Self> {
        let known = last.and_then(|proxy| match &proxy.kind {
            Kind::Mtproto { secret } => {
                let bytes = komaru_core::proxy::secret(&secret.encode_utf16().collect::<Vec<_>>());
                Some((proxy.port, <[u8; 16]>::try_from(bytes.get(1..)?).ok()?))
            }
            _ => None,
        });
        let listen = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let (listener, secret) = match known {
            Some((port, secret)) => (listen(port).or_else(|_| listen(0))?, secret),
            None => (listen(0)?, random()),
        };
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::Builder::new().name("ws bridge".into()).spawn(move || {
            for client in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(client) = client else {
                    // Out of sockets, for example.
                    thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let _ = thread::Builder::new()
                    .name("ws client".into())
                    .spawn(move || serve(client, &secret));
            }
        })?;
        Ok(Self { port, secret, stop })
    }

    pub fn proxy(&self) -> Proxy {
        let secret = self.secret.iter().fold("dd".to_owned(), |s, byte| s + &format!("{byte:02x}"));
        Proxy {
            server: Ipv4Addr::LOCALHOST.to_string(),
            port: self.port,
            kind: Kind::Mtproto { secret },
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Lets the listener see it.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// Reading and writing go in different threads, closing stops both.
struct Socket {
    socket: usize,
    closed: AtomicBool,
    _request: Mutex<Keep>,
}

struct Keep(#[allow(dead_code)] Request);
// The handles of WinHTTP belong to the process, not to a thread.
unsafe impl Send for Keep {}

impl Socket {
    fn connect(host: &str) -> io::Result<Self> {
        let request = Request::new("GET", host, PATH)?;
        let raw = request.request.0;
        unsafe {
            if WinHttpSetOption(raw, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, null(), 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            let headers =
                "Sec-WebSocket-Protocol: binary\r\nOrigin: https://web.telegram.org\r\n";
            let code = request.send(headers)?;
            if code != 101 {
                return Err(io::Error::other(format!("HTTP {code}")));
            }
            let socket = Handle::new(WinHttpWebSocketCompleteUpgrade(raw, 0))?;
            // A connection can be silent for long.
            let wait = 0u32;
            WinHttpSetOption(
                socket.0,
                WINHTTP_OPTION_RECEIVE_TIMEOUT,
                (&raw const wait).cast(),
                size_of::<u32>() as u32,
            );
            let raw = socket.0 as usize;
            std::mem::forget(socket);
            Ok(Self {
                socket: raw,
                closed: AtomicBool::new(false),
                _request: Mutex::new(Keep(request)),
            })
        }
    }

    fn send(&self, data: &[u8]) -> bool {
        data.chunks(MAX_CHUNK).all(|part| {
            !self.closed.load(Ordering::Acquire)
                && unsafe {
                    WinHttpWebSocketSend(
                        self.socket as _,
                        WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE,
                        part.as_ptr().cast(),
                        part.len() as u32,
                    )
                } == 0
        })
    }

    /// Nothing when the connection is over.
    fn receive(&self, buffer: &mut [u8]) -> Option<usize> {
        let (mut count, mut kind) = (0, 0);
        let error = unsafe {
            WinHttpWebSocketReceive(
                self.socket as _,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
                &mut kind,
            )
        };
        let over = error != 0 || kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE;
        (!over).then_some(count as usize)
    }

    fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            unsafe {
                WinHttpCloseHandle(self.socket as _);
            }
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.close();
    }
}

struct State {
    session: Session,
    upstream: Option<Arc<Socket>>,
    /// What was sent before the first answer, for the next server.
    waiting: Vec<u8>,
    sent: Option<Instant>,
    answered: bool,
    over: bool,
}

struct Relay {
    state: Mutex<State>,
    /// Taken for encrypting and sending, so that the order is kept.
    sending: Mutex<()>,
}

impl Relay {
    fn from_client(&self, mut client: TcpStream) {
        let mut buffer = vec![0; MAX_CHUNK];
        while let Ok(count @ 1..) = client.read(&mut buffer) {
            let data = &mut buffer[..count];
            let _order = lock(&self.sending);
            let mut state = lock(&self.state);
            state.session.from_client(data);
            if !state.answered {
                if state.waiting.len() + count > MAX_WAITING {
                    break;
                }
                state.waiting.extend_from_slice(data);
            }
            let Some(upstream) = state.upstream.clone() else {
                continue;
            };
            state.session.to_upstream(data);
            state.sent.get_or_insert_with(Instant::now);
            drop(state);
            if !upstream.send(data) {
                upstream.close();
            }
        }
        let mut state = lock(&self.state);
        state.over = true;
        if let Some(upstream) = state.upstream.take() {
            upstream.close();
        }
    }

    /// Whether the server has answered.
    fn from_upstream(
        &self,
        host: &str,
        (dc, media): (usize, usize),
        upstream: Arc<Socket>,
        client: &mut TcpStream,
    ) -> bool {
        {
            let _order = lock(&self.sending);
            let mut state = lock(&self.state);
            if state.over {
                return true;
            }
            let header = loop {
                if let Some(header) = state.session.connect(&random::<HEADER>()) {
                    break header;
                }
            };
            let mut waiting = state.waiting.clone();
            state.session.to_upstream(&mut waiting);
            state.sent = (!waiting.is_empty()).then(Instant::now);
            state.upstream = Some(upstream.clone());
            drop(state);
            if !upstream.send(&header) || !upstream.send(&waiting) {
                upstream.close();
            }
        }
        let mut buffer = vec![0; MAX_CHUNK];
        while let Some(count) = upstream.receive(&mut buffer) {
            if count == 0 {
                continue;
            }
            let data = &mut buffer[..count];
            {
                let mut state = lock(&self.state);
                if !state.answered {
                    state.answered = true;
                    state.waiting = Vec::new();
                    lock(&GOOD)[dc][media] = Some(host.to_owned());
                }
                state.session.to_client(data);
            }
            if client.write_all(data).is_err() {
                break;
            }
        }
        upstream.close();
        let mut state = lock(&self.state);
        state.upstream = None;
        state.answered || state.over
    }

    /// Whether nothing else is needed for this client.
    fn run(
        self: &Arc<Self>,
        host: String,
        upstream: Socket,
        (dc, media): (usize, usize),
        client: &mut TcpStream,
    ) -> bool {
        let upstream = Arc::new(upstream);
        self.watch(&upstream);
        let done = self.from_upstream(&host, (dc, media), upstream, client);
        let answered = lock(&self.state).answered;
        if !answered && !lock(&self.state).over {
            let mut good = lock(&GOOD);
            if good[dc][media].as_ref() == Some(&host) {
                good[dc][media] = None;
            }
        }
        done
    }

    /// Closes a server that does not answer.
    fn watch(self: &Arc<Self>, upstream: &Arc<Socket>) {
        let (relay, upstream) = (Arc::downgrade(self), Arc::downgrade(upstream));
        let _ = thread::Builder::new().name("ws watch".into()).spawn(move || {
            loop {
                thread::sleep(Duration::from_millis(500));
                let (Some(relay), Some(upstream)) = (relay.upgrade(), upstream.upgrade()) else {
                    return;
                };
                let state = lock(&relay.state);
                if state.answered || state.over {
                    return;
                }
                if state.sent.is_some_and(|sent| sent.elapsed() > FIRST_ANSWER) {
                    return upstream.close();
                }
            }
        });
    }
}

fn serve(mut client: TcpStream, secret: &[u8; 16]) {
    let _ = client.set_nodelay(true);
    let mut header = [0; HEADER];
    if client.read_exact(&mut header).is_err() {
        return;
    }
    let session = Session::accept(secret, &header);
    let (dc, media) = (session.dc(), session.media());
    let mut hosts = hosts(dc, media, "kws", "-1", DOMAIN, "");
    let place = (dc.clamp(1, 5) as usize - 1, usize::from(media));
    let good = lock(&GOOD)[place.0][place.1].clone();
    let state = State {
        session,
        upstream: None,
        waiting: Vec::new(),
        sent: None,
        answered: false,
        over: false,
    };
    let relay = Arc::new(Relay { state: Mutex::new(state), sending: Mutex::new(()) });
    let Ok(reader) = client.try_clone() else {
        return;
    };
    let from = relay.clone();
    if thread::Builder::new().name("ws reader".into()).spawn(move || from.from_client(reader)).is_err() {
        return;
    }
    if let Some(good) = good {
        hosts.retain(|host| *host != good);
        let found = first(vec![good.clone()], Socket::connect);
        if found.is_some_and(|(_, upstream)| relay.run(good.clone(), upstream, place, &mut client)) {
            hosts.clear();
        }
    }
    while !hosts.is_empty() && !lock(&relay.state).over {
        // Some of them can be out of reach, the others do not wait for that.
        let Some((host, upstream)) = first(hosts.clone(), Socket::connect) else {
            break;
        };
        hosts.retain(|other| *other != host);
        if relay.run(host, upstream, place, &mut client) {
            break;
        }
    }
    // The reader stops after this.
    let _ = client.shutdown(Shutdown::Both);
}

/// The first of the servers that works.
fn first<T: Send + 'static>(
    hosts: Vec<String>,
    connect: fn(&str) -> io::Result<T>,
) -> Option<(String, T)> {
    let (tx, rx) = mpsc::channel();
    for host in hosts {
        let tx = tx.clone();
        let _ = thread::Builder::new().name("ws connect".into()).spawn(move || {
            if let Ok(result) = connect(&host) {
                let _ = tx.send((host, result));
            }
        });
    }
    drop(tx);
    rx.recv().ok()
}

/// Milliseconds to the servers for web clients.
pub fn ping() -> Option<u64> {
    let started = Instant::now();
    first(hosts(2, false, "kws", "-1", DOMAIN, ""), |host| {
        Request::new("HEAD", host, PATH)?.send("")
    })?;
    Some((started.elapsed().as_millis() as u64).max(1))
}

/// The proxy from the settings of Windows.
pub fn system() -> Option<Proxy> {
    let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG {
        fAutoDetect: 0,
        lpszAutoConfigUrl: null_mut(),
        lpszProxy: null_mut(),
        lpszProxyBypass: null_mut(),
    };
    unsafe {
        if WinHttpGetIEProxyConfigForCurrentUser(&mut config) == 0 {
            return None;
        }
        let text = (!config.lpszProxy.is_null()).then(|| {
            let count = (0..).take_while(|&i| *config.lpszProxy.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(config.lpszProxy, count))
        });
        for part in [config.lpszAutoConfigUrl, config.lpszProxy, config.lpszProxyBypass] {
            if !part.is_null() {
                GlobalFree(part.cast());
            }
        }
        super::system_proxy(&text?)
    }
}

#[test]
fn starts_again_in_the_same_place() {
    let bridge = Bridge::start(None).unwrap();
    let proxy = bridge.proxy();
    assert!(TcpStream::connect(("127.0.0.1", proxy.port)).is_ok());
    let other = Bridge::start(Some(&proxy)).unwrap();
    assert_ne!(other.proxy().port, proxy.port);
    assert_eq!(other.proxy().kind, proxy.kind);
}

#[test]
#[ignore = "connects to Telegram"]
fn answers_through_the_bridge() {
    let bridge = Bridge::start(None).unwrap();
    assert!(ping().is_some());
    let mut client = TcpStream::connect(("127.0.0.1", bridge.port)).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    // The padded transport to the second data center.
    let mut header = random::<HEADER>();
    header[0] = 1;
    let [mut send, mut receive] = komaru_core::ws::materials(&header, Some(&bridge.secret))
        .map(|material| Box::new(komaru_core::ws::stream(material)));
    let mut plain = header;
    send(&mut plain);
    for (i, byte) in [0xdd, 0xdd, 0xdd, 0xdd, 2, 0].into_iter().enumerate() {
        header[56 + i] ^= plain[56 + i] ^ byte;
    }
    client.write_all(&header).unwrap();
    // req_pq_multi, any data center answers it with resPQ.
    let nonce = random::<16>();
    let mut message = vec![0; 8];
    message.extend(((std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()) << 32).to_le_bytes());
    message.extend(20u32.to_le_bytes());
    message.extend(0xbe7e8ef1u32.to_le_bytes());
    message.extend(nonce);
    let mut data = (message.len() as u32).to_le_bytes().to_vec();
    data.extend(message);
    send(&mut data);
    client.write_all(&data).unwrap();
    let mut answer = [0; 4 + 20 + 4 + 16];
    client.read_exact(&mut answer).unwrap();
    receive(&mut answer);
    assert_eq!(answer[24..28], 0x05162463u32.to_le_bytes());
    assert_eq!(answer[28..], nonce);
}
