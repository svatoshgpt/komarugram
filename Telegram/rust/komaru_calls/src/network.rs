use crate::peer::{Action, Peer, Result};
use std::net::{SocketAddr, UdpSocket};
use std::time::Instant;
use turn_client_proto::{
    api::{Transmit, TurnClientApi, TurnConfig, TurnEvent, TurnRecvRet},
    stun::Instant as Clock,
    udp::TurnClientUdp,
};
use turn_types::{TransportType::Udp, TurnCredentials};
use zeroize::Zeroizing;

const NETWORK: &str = "Нет доступного маршрута WebRTC";

pub struct Network {
    pub peer: Peer,
    socket: UdpSocket,
    local: SocketAddr,
    direct: bool,
    started: Instant,
    turns: Vec<(TurnClientUdp, Option<SocketAddr>)>,
}

impl Network {
    pub fn new(
        key: Zeroizing<[u8; 256]>,
        outgoing: bool,
        direct: bool,
        route: SocketAddr,
        servers: Vec<(SocketAddr, String, String)>,
    ) -> Result<Self> {
        if !direct && servers.is_empty() {
            return Err(NETWORK);
        }
        let probe = UdpSocket::bind("0.0.0.0:0").map_err(|_| NETWORK)?;
        probe.connect(route).map_err(|_| NETWORK)?;
        let socket = UdpSocket::bind(SocketAddr::new(
            probe.local_addr().map_err(|_| NETWORK)?.ip(),
            0,
        ))
        .map_err(|_| NETWORK)?;
        socket.set_nonblocking(true).map_err(|_| NETWORK)?;
        let local = socket.local_addr().map_err(|_| NETWORK)?;
        let started = Instant::now();
        let mut peer = Peer::new(key, outgoing, direct, started)?;
        if direct {
            peer.add_route(local, false)?;
        }
        let turns = servers
            .into_iter()
            .take(4)
            .map(|(addr, user, password)| {
                let config = TurnConfig::new(TurnCredentials::new(&user, &password));
                (TurnClientUdp::allocate(local, addr, config), None)
            })
            .collect();
        Ok(Self {
            peer,
            socket,
            local,
            direct,
            started,
            turns,
        })
    }

    pub fn poll(&mut self, now: Instant) -> Result<Vec<Action>> {
        let time = Clock::from_nanos(now.saturating_duration_since(self.started).as_nanos() as i64);
        let mut buf = [0u8; 4096];
        for _ in 0..64 {
            let Ok((n, src)) = self.socket.recv_from(&mut buf) else {
                break;
            };
            if let Some((turn, route)) = self.turns.iter_mut().find(|(t, _)| t.remote_addr() == src)
            {
                let rx = Transmit {
                    from: src,
                    to: self.local,
                    data: &buf[..n],
                    transport: Udp,
                };
                if let TurnRecvRet::PeerData(packet) = turn.recv(rx, time)
                    && let Some(local) = route
                {
                    self.peer.input(now, packet.peer, *local, packet.data())?;
                }
            } else if self.direct {
                self.peer.input(now, src, self.local, &buf[..n])?;
            }
        }
        for (turn, route) in &mut self.turns {
            let _ = turn.poll(time);
            while let Some(e) = turn.poll_event() {
                if let TurnEvent::AllocationCreated(Udp, addr) = e
                    && addr.is_ipv4()
                    && route.is_none()
                {
                    self.peer.add_route(addr, true)?;
                    *route = Some(addr);
                }
            }
            while let Some(t) = turn.poll_transmit(time) {
                let _ = self.socket.send_to(t.data.as_ref(), t.to);
            }
            while let Some(packet) = turn.poll_recv(time) {
                if let Some(local) = route {
                    self.peer.input(now, packet.peer, *local, packet.data())?;
                }
            }
        }
        let mut result = Vec::new();
        for action in self.peer.poll(now)? {
            if let Action::Datagram(source, to, data) = action {
                self.transmit(source, to, data, time);
            } else {
                result.push(action)
            }
        }
        Ok(result)
    }
    fn transmit(&mut self, source: SocketAddr, to: SocketAddr, data: Vec<u8>, time: Clock) {
        if source == self.local && self.direct {
            let _ = self.socket.send_to(&data, to);
        } else if let Some((turn, _)) = self.turns.iter_mut().find(|(_, a)| *a == Some(source)) {
            if !turn.have_permission(Udp, to.ip()) {
                let _ = turn.create_permission(Udp, to.ip(), time);
            } else if let Ok(Some(out)) = turn.send_to(Udp, to, data, time) {
                let packet = out.build();
                let _ = self.socket.send_to(&packet.data, packet.to);
            }
        }
    }
}

#[test]
fn relay_only_never_transmits_to_host() {
    let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
    listener
        .set_read_timeout(Some(std::time::Duration::from_millis(100)))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let make = |direct, servers| Network::new([45; 256].into(), true, direct, addr, servers);
    assert!(make(false, vec![]).is_err());
    let mut restricted = make(false, vec![(addr, "user".into(), "pass".into())]).unwrap();
    restricted.transmit(restricted.local, addr, vec![1], Clock::from_nanos(0));
    let mut buf = [0; 16];
    let error = listener.recv_from(&mut buf).unwrap_err();
    assert!(matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    let mut allowed = make(true, vec![]).unwrap();
    allowed.transmit(allowed.local, addr, vec![2], Clock::from_nanos(0));
    assert_eq!(listener.recv_from(&mut buf).unwrap().0, 1);
    assert_eq!(buf[0], 2);
}

#[test]
fn localhost_voice_without_devices() {
    local_voice(None);
}
#[test]
#[ignore = "requires a loopback TURN server with user/pass"]
fn localhost_relay_only_voice() {
    let addr: SocketAddr = std::env::var("KOMARU_TEST_TURN").unwrap().parse().unwrap();
    assert!(addr.ip().is_loopback() && addr.is_ipv4());
    local_voice(Some(addr));
}

#[cfg(test)]
fn local_voice(relay: Option<SocketAddr>) {
    let start = Instant::now();
    let make = |out| {
        Network::new(
            Zeroizing::new([45; 256]),
            out,
            relay.is_none(),
            relay.unwrap_or_else(|| "127.0.0.1:5000".parse().unwrap()),
            relay
                .into_iter()
                .map(|addr| (addr, "user".into(), "pass".into()))
                .collect(),
        )
        .unwrap()
    };
    let mut a = make(true);
    let mut b = make(false);
    let mut heard = [false; 2];
    while start.elapsed().as_secs() < 5 {
        for i in [0, 1] {
            let (p, q) = if i == 0 {
                (&mut a, &mut b)
            } else {
                (&mut b, &mut a)
            };
            let now = Instant::now();
            p.peer.audio(now, vec![0xf8, 0xff, 0xfe]).unwrap();
            for action in p.poll(now).unwrap() {
                match action {
                    Action::Signal(data) => q.peer.signaling(now, &data).unwrap(),
                    Action::Audio(_, _) => heard[i] = true,
                    _ => {}
                }
            }
        }
        if heard == [true, true] {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(heard, [true, true]);
}
