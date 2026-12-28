#[cfg(not(feature = "synthetic-calls"))]
use super::camera::start as capture_video;
#[cfg(feature = "synthetic-calls")]
use super::synthetic::{Audio, capture_video};
use super::*;
#[cfg(not(feature = "synthetic-calls"))]
use komaru_calls::audio::Audio;
use komaru_calls::{network::Network, peer::Action};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

pub(super) fn prepare(state: &Value, outgoing: bool) -> Option<Network> {
    if !state["protocol"]["library_versions"]
        .as_array()?
        .first()
        .is_some_and(|v| v == "12.0.0" || v == "13.0.0")
    {
        return None;
    }
    let mut servers = vec![];
    for server in state["servers"].as_array()? {
        let kind = &server["type"];
        if kind["@type"] != "callServerTypeWebrtc" || kind["supports_turn"] != true {
            continue;
        }
        let Ok(ip) = text(&server["ip_address"]).parse::<Ipv4Addr>() else {
            continue;
        };
        let Ok(port) = u16::try_from(number(&server["port"])) else {
            continue;
        };
        if port == 0 || ip.is_unspecified() || ip.is_multicast() {
            continue;
        }
        servers.push((
            SocketAddr::new(ip.into(), port),
            text(&kind["username"]).to_owned(),
            text(&kind["password"]).to_owned(),
        ));
    }
    let route = servers.first().map(|s| s.0).or_else(|| {
        if state["allow_p2p"] != true {
            return None;
        }
        state["servers"].as_array()?.iter().find_map(|s| {
            let ip = text(&s["ip_address"]).parse::<Ipv4Addr>().ok()?;
            let port = u16::try_from(number(&s["port"])).ok()?;
            (port != 0 && !ip.is_unspecified() && !ip.is_multicast())
                .then_some(SocketAddr::new(ip.into(), port))
        })
    })?;
    let mut bytes = STANDARD.decode(text(&state["encryption_key"])).ok()?;
    let key = <&[u8; 256]>::try_from(bytes.as_slice()).ok().copied();
    bytes.fill(0);
    Network::new(
        key?.into(),
        outgoing,
        state["allow_p2p"] == true,
        route,
        servers,
    )
    .ok()
}

pub(super) fn run(
    mut network: Network,
    commands: &mpsc::Receiver<Command>,
    events: &async_channel::Sender<Notice>,
    frames: Option<video::Sender>,
    initial_camera: bool,
) -> Result<()> {
    let notify = |event| {
        events
            .try_send(event)
            .map_err(|_| "Очередь звонка переполнена")
    };
    let mut audio: Option<Audio> = None;
    let mut muted = false;
    let mut capture = None;
    let mut active = false;
    let mut rotation = 0;
    let decoder = frames.map(codec::decoder);
    let start = Instant::now();
    while !events.is_closed() {
        match commands.recv_timeout(Duration::from_millis(5)) {
            Ok(Command::Signal(packet)) => network.peer.signaling(Instant::now(), &packet)?,
            Ok(Command::Mute(value)) => {
                muted = value;
                if let Some(device) = audio.as_mut() {
                    device.mute(value)?;
                    network.peer.muted(value)?;
                    notify(Notice::Media(MediaEvent::Muted(value)))?;
                }
            }
            Ok(Command::Camera(value)) => {
                if value && network.peer.can_send_video() {
                    capture = Some(capture_video());
                } else {
                    capture = None;
                    active = false;
                    network.peer.camera(false)?;
                    notify(Notice::Media(MediaEvent::Camera(false)))?;
                }
            }
            Ok(Command::Connect { .. }) => return Err("Повторное подключение"),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if let Some(device) = audio.as_mut()
            && let Some(data) = device.packet()?
        {
            network.peer.audio(now, data)?;
        }
        if let Some(rx) = &capture {
            match rx.try_recv() {
                Ok(frame) => {
                    if !active {
                        network.peer.camera(true)?;
                        active = true;
                        notify(Notice::Media(MediaEvent::Camera(true)))?;
                    }
                    network.peer.video(
                        now,
                        (start.elapsed().as_micros() * 9 / 100) as u32,
                        &frame,
                    )?;
                }
                Err(async_channel::TryRecvError::Closed) => {
                    capture = None;
                    active = false;
                    network.peer.camera(false)?;
                    notify(Notice::Media(MediaEvent::Camera(false)))?;
                }
                Err(async_channel::TryRecvError::Empty) => {}
            }
        }
        for action in network.poll(now)? {
            match action {
                Action::Connected if !events.is_closed() => {
                    audio = Some(Audio::open(muted)?);
                    if initial_camera {
                        if network.peer.can_send_video() {
                            capture = Some(capture_video());
                        } else {
                            notify(Notice::Media(MediaEvent::Camera(false)))?;
                        }
                    }
                    notify(Notice::Media(MediaEvent::Connected))?;
                    if muted {
                        network.peer.muted(true)?;
                        notify(Notice::Media(MediaEvent::Muted(true)))?;
                    }
                }
                Action::Rotation(value) => rotation = value,
                Action::Video(frame) => {
                    if let Some(decoder) = &decoder {
                        let _ = decoder.try_send((frame, rotation));
                    }
                }
                Action::RemoteCamera(value) => {
                    notify(Notice::Media(MediaEvent::RemoteCamera(value)))?
                }
                Action::Signal(data) => notify(Notice::Signal(data))?,
                Action::RemoteMuted(value) => {
                    notify(Notice::Media(MediaEvent::RemoteMuted(value)))?
                }
                Action::Audio(seq, data) => {
                    if let Some(device) = audio.as_mut() {
                        device.play(seq, &data)?;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[test]
fn negotiated_version_and_p2p_policy() {
    let mut state = json!({"protocol":{"library_versions":["13.0.0"]},"servers":[{"ip_address":"127.0.0.1","port":5000,"type":{"@type":"callServerTypeTelegramReflector"}}],"allow_p2p":false,"encryption_key":STANDARD.encode([35;256])});
    assert!(prepare(&state, true).is_none());
    state["allow_p2p"] = json!(true);
    assert!(prepare(&state, true).is_some());
    state["protocol"]["library_versions"] = json!(["9.0.0", "13.0.0"]);
    assert!(prepare(&state, true).is_none());
}
