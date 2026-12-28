#[cfg(not(feature = "synthetic-calls"))]
mod camera;
mod codec;
#[cfg(feature = "synthetic-calls")]
mod synthetic;
mod voice;
use super::calls::{Command, Notice};
use super::{number, text};
use base64::{Engine, engine::general_purpose::STANDARD};
pub use komaru_calls::video::Picture;
use komaru_calls::{MediaEvent, video};
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::Instant;
type Result<T> = std::result::Result<T, &'static str>;

/// Names of microphones, speakers and cameras. Nothing is opened.
#[cfg(not(feature = "synthetic-calls"))]
pub fn device_names() -> [Vec<String>; 3] {
    use komaru_calls::audio::device_names;
    [device_names(true), device_names(false), camera::names()]
}

/// The names are in the same order, an empty one is for the default device.
#[cfg(not(feature = "synthetic-calls"))]
pub fn choose_devices([input, output, video]: &[String; 3]) {
    komaru_calls::audio::choose_devices(input, output);
    camera::choose(video);
}

#[cfg(feature = "synthetic-calls")]
pub fn device_names() -> [Vec<String>; 3] {
    Default::default()
}

#[cfg(feature = "synthetic-calls")]
pub fn choose_devices(_: &[String; 3]) {}

pub struct Endpoint {
    sender: mpsc::SyncSender<Command>,
    pub events: async_channel::Receiver<Notice>,
    pub pictures: async_channel::Receiver<Picture>,
}
impl Endpoint {
    pub fn start(video_call: bool) -> Self {
        let (sender, commands) = mpsc::sync_channel(96);
        let (tx, events) = async_channel::bounded(96);
        let (frames, raw) = video::channel();
        let (output, pictures) = async_channel::bounded(1);
        std::thread::spawn(move || {
            while let Some(f) = raw.recv() {
                if output.is_closed() {
                    break;
                }
                if !output.is_full() {
                    let _ = output.try_send(f.convert());
                }
            }
        });
        std::thread::spawn(move || {
            let run = || -> Result<()> {
                let protocol = json!({"@type":"callProtocol","min_layer":92,"max_layer":92,"udp_p2p":true,"udp_reflector":false,"library_versions":["13.0.0","12.0.0"]});
                tx.try_send(Notice::Prepared(protocol))
                    .map_err(|_| "Звонок завершён")?;
                let Ok(first) = commands.recv() else {
                    return Ok(());
                };
                if tx.is_closed() {
                    return Ok(());
                }
                let Command::Connect {
                    outgoing,
                    video,
                    state,
                    ..
                } = first
                else {
                    return Err("Нет параметров звонка");
                };
                let mut network =
                    voice::prepare(&state, outgoing).ok_or("Нет совместимого маршрута WebRTC")?;
                if video_call {
                    network.peer.enable_video();
                }
                voice::run(
                    network,
                    &commands,
                    &tx,
                    video_call.then_some(frames),
                    video_call && video,
                )
            };
            if let Err(message) = run() {
                let _ = tx.try_send(Notice::Failed(message));
            }
        });
        Self {
            sender,
            events,
            pictures,
        }
    }
    pub fn send(&self, command: Command) -> bool {
        self.sender.try_send(command).is_ok()
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.events.close();
        self.pictures.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komaru_calls::{network::Network, peer::Action};
    use std::time::Duration;

    #[test]
    fn encrypted_windows_video_roundtrip() {
        let _runtime = codec::Runtime::start().unwrap();
        let mut encoder = codec::Codec::new(true, 640, 480).unwrap();
        let mut input = vec![128; 640 * 480 * 3 / 2];
        for (i, pixel) in input[..640 * 480].iter_mut().enumerate() {
            *pixel = if i % 640 < 320 { 190 } else { 50 };
        }
        let relay = std::env::var("KOMARU_TEST_TURN").ok().map(|addr| {
            let addr = addr.parse::<std::net::SocketAddr>().unwrap();
            assert!(addr.ip().is_loopback() && addr.is_ipv4());
            addr
        });
        let make = |outgoing| {
            let mut n = Network::new(
                [37; 256].into(),
                outgoing,
                relay.is_none(),
                relay.unwrap_or_else(|| "127.0.0.1:5000".parse().unwrap()),
                relay
                    .into_iter()
                    .map(|a| (a, "user".into(), "pass".into()))
                    .collect(),
            )
            .unwrap();
            n.peer.enable_video();
            n
        };
        let mut a = make(true);
        let mut b = make(false);
        let (frames, raw) = video::channel();
        let decoder = codec::decoder(frames);
        let start = Instant::now();
        let mut next = start;
        let mut started = false;
        let mut announced = false;
        while start.elapsed() < Duration::from_secs(8) {
            let now = Instant::now();
            if a.peer.can_send_video() && now >= next {
                if !started {
                    a.peer.camera(true).unwrap();
                    started = true;
                }
                if let Some(frame) = encoder.process(&input).unwrap() {
                    a.peer
                        .video(now, (start.elapsed().as_millis() * 90) as u32, &frame)
                        .unwrap();
                }
                next = now + Duration::from_millis(66);
            }
            for event in a.poll(now).unwrap() {
                if let Action::Signal(data) = event {
                    b.peer.signaling(now, &data).unwrap();
                }
            }
            for event in b.poll(now).unwrap() {
                match event {
                    Action::Signal(data) => a.peer.signaling(now, &data).unwrap(),
                    Action::RemoteCamera(enabled) => announced = enabled,
                    Action::Video(frame) => {
                        decoder.try_send((frame, 0)).unwrap();
                    }
                    _ => {}
                }
            }
            if let Some(frame) = raw.try_recv()
                && announced
            {
                let p = frame.convert();
                assert_eq!((p.width, p.height), (640, 480));
                assert!(p.pixels[400] > 160 && p.pixels[2000] < 80);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("video timeout, sender ready={started}, camera announced={announced}");
    }
}
