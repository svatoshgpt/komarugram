use crate::signaling::Signaling;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::time::Instant;
use str0m::channel::{ChannelConfig, ChannelId};
use str0m::config::Fingerprint;
use str0m::media::MediaKind;
use str0m::net::{Protocol, Receive};
use str0m::rtp::{RtpWrite, Ssrc};
use str0m::{Candidate, Event, IceCreds, Input, Output, Rtc};
use zeroize::Zeroizing;

pub type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Некорректное согласование параметров звонка";
const CONNECTION: &str = "Соединение WebRTC прервано";
const AUDIO_PT: u8 = 111;

pub enum Action {
    Signal(Vec<u8>),
    Datagram(SocketAddr, SocketAddr, Vec<u8>),
    Audio(u64, std::sync::Arc<[u8]>),
    Video(Vec<u8>),
    RemoteCamera(bool),
    Rotation(i32),
    Connected,
    RemoteMuted(bool),
}

pub struct Peer {
    video_tx: Option<Ssrc>,
    video_rx: Option<(Ssrc, u8)>,
    video_accepted: bool,
    camera: bool,
    video_seq: u64,
    receiver: crate::h264::Receiver,
    channel: Option<ChannelId>,
    dirty: bool,
    rtc: Rtc,
    signal: Signaling,
    outgoing: bool,
    local: Ssrc,
    remote: Option<(Ssrc, u8)>,
    offered: bool,
    answered: bool,
    setup: bool,
    connected: bool,
    ready: bool,
    muted: bool,
    seq: u64,
    timestamp: u32,
    candidates: Vec<Candidate>,
    actions: Vec<Action>,
    direct: bool,
    count: usize,
}

impl Peer {
    pub fn new(
        key: Zeroizing<[u8; 256]>,
        outgoing: bool,
        direct: bool,
        now: Instant,
    ) -> Result<Self> {
        let signal = Signaling::new(key, outgoing).map_err(|_| INVALID)?;
        let mut rtc = Rtc::builder()
            .set_rtp_mode(true)
            .clear_codecs()
            .enable_opus(true, false)
            .enable_h264(true)
            .build(now);
        let mut api = rtc.direct_api();
        api.set_ice_controlling(outgoing);
        let local = api.new_ssrc();
        let mid = "audio".into();
        api.declare_media(mid, MediaKind::Audio);
        api.declare_stream_tx(local, None, mid, None);
        let mut peer = Self {
            video_tx: None,
            video_rx: None,
            video_accepted: false,
            camera: false,
            video_seq: 1,
            receiver: Default::default(),
            channel: None,
            dirty: true,
            rtc,
            signal,
            outgoing,
            local,
            remote: None,
            offered: false,
            answered: false,
            setup: false,
            connected: false,
            ready: false,
            muted: false,
            seq: 1,
            timestamp: 0,
            candidates: vec![],
            actions: vec![],
            direct,
            count: 0,
        };
        if outgoing {
            peer.setup_message()?;
        }
        Ok(peer)
    }

    fn send(&mut self, message: Value) -> Result<()> {
        self.signal.send(&message).map_err(|_| INVALID)
    }

    fn setup_message(&mut self) -> Result<()> {
        let api = self.rtc.direct_api();
        let creds = api.local_ice_credentials();
        let fingerprint = api.local_dtls_fingerprint().to_string();
        let (hash, cert) = fingerprint.split_once(' ').ok_or(INVALID)?;
        self.send(
            json!({"@type":"InitialSetup","ufrag":creds.ufrag,"pwd":creds.pass,
            "renomination":false,"fingerprints":[{"hash":hash,"fingerprint":cert,
            "setup":if self.outgoing {"actpass"} else {"passive"}}]}),
        )
    }

    pub fn add_route(&mut self, addr: SocketAddr, relay: bool) -> Result<()> {
        let candidate = if relay {
            Candidate::relayed(addr, addr, "udp")
        } else if self.direct {
            Candidate::host(addr, "udp")
        } else {
            return Err(INVALID);
        }
        .map_err(|_| INVALID)?;
        let sdp = candidate.to_sdp_string();
        self.rtc.add_local_candidate(candidate);
        self.send(json!({"@type":"Candidates","candidates":[{"sdpString":sdp}]}))
    }

    pub fn enable_video(&mut self) {
        if self.video_tx.is_some() || self.offered {
            return;
        }
        let mut api = self.rtc.direct_api();
        let id = api.new_ssrc();
        api.declare_media("video".into(), MediaKind::Video);
        api.declare_stream_tx(id, None, "video".into(), None);
        self.video_tx = Some(id);
    }

    pub fn can_send_video(&self) -> bool {
        self.ready && self.video_accepted
    }

    pub fn camera(&mut self, value: bool) -> Result<()> {
        self.camera = value && self.can_send_video();
        self.muted(self.muted)
    }

    pub fn video(&mut self, now: Instant, time: u32, frame: &[u8]) -> Result<()> {
        if !self.camera {
            return Ok(());
        }
        let mut api = self.rtc.direct_api();
        let tx = api
            .stream_tx(&self.video_tx.ok_or(CONNECTION)?)
            .ok_or(CONNECTION)?;
        let parts = crate::h264::packets(frame);
        let count = parts.len();
        for (i, p) in parts.into_iter().enumerate() {
            tx.write_rtp(
                RtpWrite::new(108.into(), self.video_seq.into(), time, now, p)
                    .marker(i + 1 == count),
            );
            self.video_seq += 1;
        }
        Ok(())
    }

    fn negotiate(&mut self) -> Result<()> {
        self.offered = true;
        let mut msg = json!({"@type":"NegotiateChannels","exchangeId":self.local.to_string(),"contents":[{
            "type":"audio","ssrc":self.local.to_string(),"rtpExtensions":[],
            "payloadTypes":[{"id":AUDIO_PT,"name":"opus","clockrate":48000,"channels":2,
                "feedbackTypes":[],"parameters":{"minptime":"10","useinbandfec":"1"}}]
        }]});
        if let Some(id) = self.video_tx {
            msg["contents"].as_array_mut().unwrap().push(json!({"type":"video","ssrc":id.to_string(),"rtpExtensions":[],"payloadTypes":[{"id":108,"name":"H264","clockrate":90000,"channels":0,"feedbackTypes":[],"parameters":{"packetization-mode":"1","profile-level-id":"42e01f","level-asymmetry-allowed":"1"}}]}));
        }
        self.send(msg)
    }

    fn channels(&mut self, msg: &Value) -> Result<()> {
        let exchange = msg["exchangeId"]
            .as_str()
            .and_then(|v| v.parse::<u32>().ok())
            .or_else(|| msg["exchangeId"].as_u64()?.try_into().ok())
            .ok_or(INVALID)?
            .to_string();
        let answer = exchange == self.local.to_string();
        let contents = msg["contents"].as_array().ok_or(INVALID)?;
        let mut accepted = vec![];
        for item in contents.iter().filter(|v| v["type"] == "audio").take(1) {
            let id = item["ssrc"]
                .as_str()
                .and_then(|s| s.parse::<u32>().ok())
                .or_else(|| item["ssrc"].as_u64()?.try_into().ok())
                .filter(|n| *n != 0)
                .ok_or(INVALID)?;
            let opus = item["payloadTypes"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .find(|pt| {
                    pt["name"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case("opus"))
                        && pt["clockrate"] == 48000
                })
                .ok_or(INVALID)?;
            let pt = opus["id"]
                .as_u64()
                .filter(|n| (96..128).contains(n))
                .ok_or(INVALID)? as u8;
            let ssrc = Ssrc::from(id);
            if answer {
                if !self.offered || ssrc != self.local || pt != AUDIO_PT {
                    return Err(INVALID);
                }
                self.answered = true;
            } else {
                if ssrc == self.local {
                    return Err(INVALID);
                }
                if self.remote != Some((ssrc, pt)) {
                    let mut api = self.rtc.direct_api();
                    if let Some((old, _)) = self.remote {
                        api.remove_stream_rx(old);
                    }
                    api.expect_stream_rx(ssrc, None, "audio".into(), None);
                    self.remote = Some((ssrc, pt));
                }
                accepted.push(json!({"type":"audio","ssrc":id.to_string(),"payloadTypes":[opus],"rtpExtensions":[]}));
            }
        }
        if let Some(local) = self.video_tx
            && let Some(item) = contents.iter().find(|item| item["type"] == "video")
            && let Some(codec) = item["payloadTypes"].as_array().and_then(|pts| {
                pts.iter().find(|pt| {
                    pt["name"]
                        .as_str()
                        .is_some_and(|v| v.eq_ignore_ascii_case("H264"))
                        && pt["clockrate"] == 90000
                        && pt["parameters"]["packetization-mode"] == "1"
                        && pt["parameters"]["profile-level-id"]
                            .as_str()
                            .is_some_and(|v| v.starts_with("42"))
                })
            })
        {
            let id = item["ssrc"]
                .as_str()
                .and_then(|v| v.parse::<u32>().ok())
                .or_else(|| item["ssrc"].as_u64()?.try_into().ok())
                .filter(|v| *v != 0)
                .ok_or(INVALID)?;
            let pt = codec["id"]
                .as_u64()
                .filter(|n| (96..128).contains(n))
                .ok_or(INVALID)? as u8;
            let remote = Ssrc::from(id);
            if answer {
                self.video_accepted = remote == local && pt == 108;
            } else if remote != local
                && remote != self.local
                && !self.remote.is_some_and(|(v, _)| v == remote)
            {
                if self.video_rx != Some((remote, pt)) {
                    let mut api = self.rtc.direct_api();
                    if let Some((old, _)) = self.video_rx {
                        api.remove_stream_rx(old);
                    }
                    api.expect_stream_rx(remote, None, "video".into(), None);
                    self.video_rx = Some((remote, pt));
                    self.receiver = Default::default();
                }
                accepted.push(json!({"type":"video","ssrc":id.to_string(),"payloadTypes":[codec],"rtpExtensions":[]}));
            }
        }
        if !answer {
            self.send(
                json!({"@type":"NegotiateChannels","exchangeId":exchange,"contents":accepted}),
            )?;
            if !self.offered && !self.outgoing {
                self.negotiate()?;
            }
        }
        Ok(())
    }

    fn handle(&mut self, msg: Value) -> Result<()> {
        match msg["@type"].as_str().unwrap_or("") {
            "InitialSetup" if !self.setup => {
                let f = msg["fingerprints"]
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .find(|f| f["hash"] == "sha-256")
                    .ok_or(INVALID)?;
                let raw = f["fingerprint"].as_str().ok_or(INVALID)?;
                let fingerprint: Fingerprint =
                    format!("sha-256 {raw}").parse().map_err(|_| INVALID)?;
                if fingerprint.bytes.len() != 32 {
                    return Err(INVALID);
                }
                let field = |key: &str| {
                    msg[key]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 256)
                        .map(String::from)
                        .ok_or(INVALID)
                };
                let mut api = self.rtc.direct_api();
                api.set_remote_fingerprint(fingerprint);
                api.set_remote_ice_credentials(IceCreds {
                    ufrag: field("ufrag")?,
                    pass: field("pwd")?,
                });
                api.start_dtls(self.outgoing).map_err(|_| CONNECTION)?;
                api.start_sctp(self.outgoing);
                if self.outgoing {
                    api.create_data_channel(ChannelConfig {
                        label: "data".into(),
                        ..Default::default()
                    });
                }
                self.setup = true;
                for c in self.candidates.drain(..) {
                    self.rtc.add_remote_candidate(c);
                }
                if self.outgoing {
                    self.negotiate()?;
                } else {
                    self.setup_message()?;
                }
            }
            "Candidates" => {
                for c in msg["candidates"].as_array().ok_or(INVALID)? {
                    if self.count >= 64 {
                        break;
                    }
                    let line = c["sdpString"].as_str().ok_or(INVALID)?;
                    let Ok(c) = Candidate::from_sdp_string(line) else {
                        continue;
                    };
                    if c.proto() != Protocol::Udp || c.addr().port() == 0 || c.addr().is_ipv6() {
                        continue;
                    }
                    self.count += 1;
                    if self.setup {
                        self.rtc.add_remote_candidate(c);
                    } else {
                        self.candidates.push(c)
                    }
                }
            }
            "NegotiateChannels" => self.channels(&msg)?,
            _ => {}
        }
        Ok(())
    }

    pub fn signaling(&mut self, now: Instant, data: &[u8]) -> Result<()> {
        self.signal.receive(now, data).map_err(|_| INVALID)
    }

    pub fn input(
        &mut self,
        now: Instant,
        source: SocketAddr,
        local: SocketAddr,
        data: &[u8],
    ) -> Result<()> {
        if let Ok(recv) = Receive::new(Protocol::Udp, source, local, data) {
            let input = Input::Receive(now, recv);
            if self.rtc.accepts(&input) {
                self.rtc.handle_input(input).map_err(|_| CONNECTION)?;
                self.drain()?;
            }
        }
        Ok(())
    }

    pub fn muted(&mut self, mute: bool) -> Result<()> {
        self.muted = mute;
        self.dirty = true;
        self.send_state()
    }

    fn send_state(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let Some(mut channel) = self.channel.and_then(|id| self.rtc.channel(id)) else {
            return Ok(());
        };
        let state = json!({"@type":"MediaState","muted":self.muted,"lowBattery":false,
"videoState":if self.camera{"active"}else{"inactive"},"videoRotation":0,"screencastState":"inactive"});
        self.dirty = !channel
            .write(false, state.to_string().as_bytes())
            .map_err(|_| CONNECTION)?;
        Ok(())
    }

    fn media_state(&mut self, data: &[u8]) {
        if data.len() > 4096 {
            return;
        }
        let Ok(msg) = serde_json::from_slice::<Value>(data) else {
            return;
        };
        if msg["@type"] != "MediaState" {
            return;
        }
        if let Some(value) = msg["muted"].as_bool() {
            self.actions.push(Action::RemoteMuted(value));
        }
        if let Some(angle @ (0 | 90 | 180 | 270)) = msg["videoRotation"].as_i64() {
            self.actions.push(Action::Rotation((angle / 90) as i32));
        }
        if let Some(state @ ("active" | "inactive" | "suspended")) = msg["videoState"].as_str() {
            self.actions.push(Action::RemoteCamera(state == "active"));
        }
    }

    pub fn audio(&mut self, now: Instant, opus: Vec<u8>) -> Result<()> {
        if !self.ready || self.muted {
            return Ok(());
        }
        let mut api = self.rtc.direct_api();
        let tx = api.stream_tx(&self.local).ok_or(CONNECTION)?;
        tx.write_rtp(
            RtpWrite::new(AUDIO_PT.into(), self.seq.into(), self.timestamp, now, opus)
                .marker(self.seq == 1),
        );
        self.seq += 1;
        self.timestamp = self.timestamp.wrapping_add(960);
        Ok(())
    }

    fn drain(&mut self) -> Result<()> {
        for _ in 0..128 {
            match self.rtc.poll_output().map_err(|_| CONNECTION)? {
                Output::Timeout(_) => break,
                Output::Transmit(packet) => self.actions.push(Action::Datagram(
                    packet.source,
                    packet.destination,
                    packet.contents.to_vec(),
                )),
                Output::Event(Event::ChannelOpen(id, label))
                    if label == "data"
                        && self.rtc.direct_api().sctp_stream_id_by_channel_id(id) == Some(0) =>
                {
                    self.channel = Some(id);
                    self.dirty = true;
                    self.send_state()?;
                }
                Output::Event(Event::ChannelClose(id)) if self.channel == Some(id) => {
                    self.channel = None
                }
                Output::Event(Event::ChannelData(data))
                    if self.channel == Some(data.id) && !data.binary =>
                {
                    self.media_state(&data.data)
                }
                Output::Event(Event::Connected) => self.connected = true,
                Output::Event(Event::RtpPacket(p))
                    if self.video_rx.is_some_and(|(id, pt)| {
                        p.header.ssrc == id && p.header.payload_type == pt.into()
                    }) =>
                {
                    if let Some(frame) = self.receiver.receive(
                        *p.seq_no,
                        p.header.timestamp,
                        p.header.marker,
                        &p.payload,
                    ) {
                        self.actions.push(Action::Video(frame));
                    }
                }
                Output::Event(Event::RtpPacket(p))
                    if self.remote.is_some_and(|(id, pt)| {
                        p.header.ssrc == id && p.header.payload_type == pt.into()
                    }) && !p.payload.is_empty() =>
                {
                    self.actions.push(Action::Audio(*p.seq_no, p.payload))
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn poll(&mut self, now: Instant) -> Result<Vec<Action>> {
        let messages = self
            .signal
            .poll(now, |data| self.actions.push(Action::Signal(data)))
            .map_err(|_| INVALID)?;
        for msg in messages {
            self.handle(msg)?;
        }
        self.rtc
            .handle_input(Input::Timeout(now))
            .map_err(|_| CONNECTION)?;
        self.send_state()?;
        self.drain()?;
        if !self.rtc.is_alive() {
            return Err(CONNECTION);
        }
        if self.connected && self.answered && self.remote.is_some() && !self.ready {
            self.ready = true;
            self.actions.push(Action::Connected);
        }
        Ok(std::mem::take(&mut self.actions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn encrypted_audio_and_video_between_rust_peers() {
        let mut now = Instant::now();
        let mut a = Peer::new(Zeroizing::new([2; 256]), true, true, now).unwrap();
        let mut b = Peer::new(Zeroizing::new([2; 256]), false, true, now).unwrap();
        a.enable_video();
        b.enable_video();
        a.add_route("127.0.0.1:33660".parse().unwrap(), false)
            .unwrap();
        b.add_route("127.0.0.1:33661".parse().unwrap(), false)
            .unwrap();
        let mut connected = [false; 2];
        let mut heard = [false; 2];
        for _ in 0..800 {
            now += Duration::from_millis(10);
            for i in [0, 1] {
                let (p, q) = if i == 0 {
                    (&mut a, &mut b)
                } else {
                    (&mut b, &mut a)
                };
                if connected[i] {
                    p.audio(now, vec![0xf8, 0xff, 0xfe]).unwrap();
                }
                for action in p.poll(now).unwrap() {
                    match action {
                        Action::Signal(data) => q.signaling(now, &data).unwrap(),
                        Action::Datagram(src, dst, data) => q.input(now, src, dst, &data).unwrap(),
                        Action::Connected => connected[i] = true,
                        Action::Audio(_, packet) => heard[i] = &*packet == [0xf8, 0xff, 0xfe],
                        _ => {}
                    }
                }
            }
            if heard == [true, true] {
                break;
            }
        }
        assert_eq!(connected, [true, true]);
        assert_eq!(heard, [true, true]);
        assert!(a.can_send_video() && b.can_send_video());
        a.camera(true).unwrap();
        let mut frame = vec![0, 0, 0, 1, 101];
        frame.extend([42; 3000]);
        a.video(now, 9000, &frame).unwrap();
        let mut video = None;
        for _ in 0..50 {
            now += Duration::from_millis(10);
            for action in a.poll(now).unwrap() {
                match action {
                    Action::Datagram(src, dst, data) => b.input(now, src, dst, &data).unwrap(),
                    Action::Signal(data) => b.signaling(now, &data).unwrap(),
                    _ => {}
                }
            }
            for action in b.poll(now).unwrap() {
                match action {
                    Action::Video(data) => video = Some(data),
                    Action::Datagram(src, dst, data) => a.input(now, src, dst, &data).unwrap(),
                    Action::Signal(data) => a.signaling(now, &data).unwrap(),
                    _ => {}
                }
            }
            if video.is_some() {
                break;
            }
        }
        assert_eq!(video.as_ref().map(Vec::len), Some(frame.len()));
        assert!(video.unwrap() == frame);
        for muted in [true, false] {
            a.muted(muted).unwrap();
            let mut remote = None;
            let mut received = 0;
            for _ in 0..50 {
                now += Duration::from_millis(20);
                a.audio(now, vec![0xf8, 0xff, 0xfe]).unwrap();
                for action in a.poll(now).unwrap() {
                    match action {
                        Action::Signal(data) => b.signaling(now, &data).unwrap(),
                        Action::Datagram(src, dst, data) => b.input(now, src, dst, &data).unwrap(),
                        _ => {}
                    }
                }
                for action in b.poll(now).unwrap() {
                    match action {
                        Action::Signal(data) => a.signaling(now, &data).unwrap(),
                        Action::Datagram(src, dst, data) => a.input(now, src, dst, &data).unwrap(),
                        Action::RemoteMuted(value) => remote = Some(value),
                        Action::Audio(_, _) => received += 1,
                        _ => {}
                    }
                }
            }
            assert_eq!(remote, Some(muted));
            assert_eq!(received == 0, muted);
        }
    }

    #[test]
    fn telegram_media_state_rotation_and_partial_updates() {
        let mut peer = Peer::new(Zeroizing::new([1; 256]), false, true, Instant::now()).unwrap();
        for (angle, rotation) in [(0, 0), (90, 1), (180, 2), (270, 3)] {
            let state = json!({"@type":"MediaState","videoRotation":angle,"videoState":"active","muted":true});
            peer.media_state(state.to_string().as_bytes());
            assert!(
                matches!(peer.actions.as_slice(), [Action::RemoteMuted(true),Action::Rotation(r),Action::RemoteCamera(true)] if *r==rotation)
            );
            peer.actions.clear();
        }
        peer.media_state(br#"{"@type":"MediaState","videoState":"suspended","videoRotation":23}"#);
        assert!(matches!(
            peer.actions.as_slice(),
            [Action::RemoteCamera(false)]
        ));
    }

    #[test]
    fn relay_only_call_rejects_host_address() {
        let mut a = Peer::new(Zeroizing::new([2; 256]), true, false, Instant::now()).unwrap();
        assert!(
            a.add_route("192.168.1.1:5000".parse().unwrap(), false)
                .is_err()
        );
    }
}
