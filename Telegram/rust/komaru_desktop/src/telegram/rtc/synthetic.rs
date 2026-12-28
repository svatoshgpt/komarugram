use super::{Result, codec};
use komaru_calls::audio::{VoiceDecoder, VoiceEncoder};
use std::time::{Duration, Instant};

pub(super) struct Audio {
    encoder: VoiceEncoder,
    decoder: VoiceDecoder,
    next: Instant,
    muted: bool,
    tone: Vec<f32>,
}
impl Audio {
    pub fn open(muted: bool) -> Result<Self> {
        Ok(Self {
            encoder: VoiceEncoder::new()?,
            decoder: VoiceDecoder::new()?,
            next: Instant::now(),
            muted,
            tone: (0..960)
                .map(|i| (i as f32 * std::f32::consts::TAU / 96.).sin() * 0.06)
                .collect(),
        })
    }
    pub fn mute(&mut self, muted: bool) -> Result<()> {
        self.muted = muted;
        Ok(())
    }
    pub fn packet(&mut self) -> Result<Option<Vec<u8>>> {
        let now = Instant::now();
        if self.muted || now < self.next {
            return Ok(None);
        }
        self.next += Duration::from_millis(20);
        if self.next < now {
            self.next = now + Duration::from_millis(20);
        }
        self.encoder.encode(&self.tone).map(Some)
    }
    pub fn play(&mut self, seq: u64, data: &[u8]) -> Result<()> {
        let _ = self.decoder.decode(seq, data);
        Ok(())
    }
}

pub(super) fn capture_video() -> async_channel::Receiver<Vec<u8>> {
    let (tx, rx) = async_channel::bounded(2);
    std::thread::spawn(move || {
        let Ok(_runtime) = codec::Runtime::start() else {
            return;
        };
        let Ok(mut encoder) = codec::Codec::new(true, 640, 480) else {
            return;
        };
        let mut pixels = vec![128; 640 * 480 * 3 / 2];
        let mut offset = 0;
        while !tx.is_closed() {
            if !tx.is_full() {
                for row in pixels[..640 * 480].chunks_exact_mut(640) {
                    for (i, bar) in row.chunks_exact_mut(80).enumerate() {
                        bar.fill(32 + 22 * i as u8);
                    }
                    row[offset..offset + 32].fill(235);
                }
                offset = (offset + 16) % 608;
                match encoder.process(&pixels) {
                    Ok(Some(frame)) => {
                        if tx.try_send(frame).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
            std::thread::sleep(Duration::from_millis(67));
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::super::{
        Command, Endpoint, Engine, MediaEvent, Notice, STANDARD, json, video, voice,
    };
    use super::*;
    use komaru_calls::peer::Action;

    #[test]
    fn no_devices_audio_and_video() {
        for video in [false, true] {
            probe(video);
        }
    }

    fn probe(video: bool) {
        let endpoint = Endpoint::start(video);
        let Notice::Prepared(protocol) = endpoint.events.recv_blocking().unwrap() else {
            panic!("no protocol");
        };
        let mut state = json!({"protocol":protocol,"allow_p2p":true,"encryption_key":STANDARD.encode([67;256]),"servers":[{"ip_address":"127.0.0.1","port":5000,"type":{"@type":"callServerTypeTelegramReflector"}}]});
        if let Ok(address) = std::env::var("KOMARU_TEST_TURN") {
            let addr = address.parse::<std::net::SocketAddr>().unwrap();
            assert!(addr.ip().is_loopback() && addr.is_ipv4());
            state["allow_p2p"] = json!(false);
            state["servers"] = json!([{"ip_address":addr.ip().to_string(),"port":addr.port(),"type":{"@type":"callServerTypeWebrtc","supports_turn":true,"username":"user","password":"pass"}}]);
        }
        let mut peer = voice::prepare(&state, false).unwrap();
        if video {
            peer.peer.enable_video();
        }
        assert!(endpoint.send(Command::Connect {
            id: 1,
            outgoing: true,
            video,
            state
        }));
        let mut decoder = VoiceDecoder::new().unwrap();
        let (frames, raw) = video::channel();
        let sink = video.then(|| codec::decoder(frames));
        let start = Instant::now();
        let mut heard = 0;
        let mut changed = false;
        let mut first = None;
        let mut connected = false;
        let mut announced = false;
        while start.elapsed() < Duration::from_secs(8) {
            let now = Instant::now();
            while let Ok(event) = endpoint.events.try_recv() {
                match event {
                    Notice::Signal(data) => peer.peer.signaling(now, &data).unwrap(),
                    Notice::Media(MediaEvent::Connected) => connected = true,
                    Notice::Failed(message) => panic!("{message}"),
                    _ => {}
                }
            }
            for action in peer.poll(now).unwrap() {
                match action {
                    Action::Signal(data) => assert!(endpoint.send(Command::Signal(data))),
                    Action::Audio(seq, data) => {
                        if decoder.decode(seq, &data).iter().any(|s| s.abs() > 0.005) {
                            heard += 1;
                        }
                    }
                    Action::Video(data) => {
                        sink.as_ref()
                            .expect("unexpected camera")
                            .try_send((data, 0))
                            .unwrap();
                    }
                    Action::RemoteCamera(value) => {
                        assert!(video || !value);
                        announced = value;
                    }
                    _ => {}
                }
            }
            if let Some(frame) = raw.try_recv() {
                let p = frame.convert();
                assert_eq!((p.width, p.height), (640, 480));
                let stripe = p.pixels[..640 * 4]
                    .chunks_exact(4)
                    .position(|v| v[0] > 225)
                    .unwrap();
                if let Some(old) = first {
                    changed |= old != stripe;
                } else {
                    first = Some(stripe);
                }
            }
            if connected && heard >= 8 && (!video || announced && changed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!(
            "video={video}, connected={connected}, audible packets={heard}, camera={announced}, motion={changed}"
        );
    }
}
