#![forbid(unsafe_code)]

#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
mod h264;
#[cfg(windows)]
pub mod network;
#[cfg(windows)]
pub mod peer;
pub mod signaling;
pub mod video;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MAX_PACKET: usize = 65536;
const MAX_PENDING: usize = 32;
const MAX_COMMANDS: usize = 80;
const MAX_BUFFERED_BYTES: usize = 512 * 1024;
const SETUP_TIMEOUT: Duration = Duration::from_secs(90);

pub enum Command<Config> {
    Connect {
        id: i64,
        outgoing: bool,
        video: bool,
        state: Config,
    },
    Signal(Vec<u8>),
    Mute(bool),
    Camera(bool),
}

pub trait Backend {
    type Config;
    type Error;

    fn connect(
        &mut self,
        id: i64,
        outgoing: bool,
        camera: bool,
        config: Self::Config,
    ) -> Result<(), Self::Error>;
    fn receive(&mut self, packet: &[u8]) -> Result<(), Self::Error>;
    fn set_muted(&mut self, muted: bool) -> Result<(), Self::Error>;
    fn set_camera(&mut self, enabled: bool) -> Result<(), Self::Error>;

    fn execute(&mut self, command: Command<Self::Config>) -> Result<(), Self::Error> {
        match command {
            Command::Connect {
                id,
                outgoing,
                video,
                state,
            } => self.connect(id, outgoing, video, state),
            Command::Signal(packet) => self.receive(&packet),
            Command::Mute(muted) => self.set_muted(muted),
            Command::Camera(enabled) => self.set_camera(enabled),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Calling,
    Ringing,
    Exchanging,
    Connecting,
    Connected,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Finished,
    Declined,
    Missed,
    Disconnected,
    Failed,
    Overloaded,
    InvalidPacket,
}

pub enum Update<Config> {
    Ringing,
    Exchanging,
    Ready {
        config: Config,
        verification: String,
    },
    Signal(Vec<u8>),
    End(End),
}

#[derive(Clone, Copy)]
pub enum MediaEvent {
    Connected,
    Muted(bool),
    Camera(bool),
    RemoteCamera(bool),
    RemoteMuted(bool),
}

pub struct State {
    pub ticket: u64,
    pub id: i64,
    pub user: i64,
    pub outgoing: bool,
    pub video: bool,
    pub camera: bool,
    pub phase: Phase,
    pub verification: String,
    pub muted: bool,
    pub remote_hidden: bool,
    pub remote_muted: bool,
}

pub struct Call<Config> {
    state: State,
    mute_pending: bool,
    camera_target: Option<bool>,
    started: Instant,
    connected: Option<Instant>,
    pending: Vec<(i64, Update<Config>)>,
    commands: Vec<Command<Config>>,
    early: Vec<Command<Config>>,
    buffered: usize,
}

impl<C> Call<C> {
    pub fn outgoing(user: i64, video: bool) -> Self {
        Self::new(user, 0, video, video)
    }

    pub fn incoming(user: i64, id: i64, video: bool, camera: bool) -> Option<Self> {
        (id > 0).then(|| Self::new(user, id, video, video && camera))
    }

    fn new(user: i64, id: i64, video: bool, camera: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            state: State {
                ticket: NEXT.fetch_add(1, Ordering::Relaxed),
                id,
                user,
                outgoing: id == 0,
                video,
                camera,
                phase: Phase::Preparing,
                verification: String::new(),
                muted: false,
                remote_hidden: false,
                remote_muted: false,
            },
            mute_pending: false,
            camera_target: None,
            started: Instant::now(),
            connected: None,
            pending: vec![],
            commands: vec![],
            early: vec![],
            buffered: 0,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn duration(&self) -> u64 {
        self.connected.map_or(0, |t| t.elapsed().as_secs())
    }

    pub fn timed_out(&self, now: Instant) -> bool {
        !matches!(self.state.phase, Phase::Connected | Phase::Ended)
            && now.saturating_duration_since(self.started) >= SETUP_TIMEOUT
    }

    pub fn prepared(&mut self) -> bool {
        if self.state.phase != Phase::Preparing {
            return false;
        }
        self.state.phase = Phase::Calling;
        true
    }

    pub fn bind(&mut self, id: i64) -> Result<(), End> {
        if self.state.id != 0
            || !self.state.outgoing
            || self.state.phase != Phase::Calling
            || id <= 0
        {
            return self.finish(End::Failed);
        }
        self.state.id = id;
        self.buffered = 0;
        for (source, event) in std::mem::take(&mut self.pending) {
            if source == id {
                self.update(source, event)?;
            }
        }
        Ok(())
    }

    fn finish(&mut self, reason: End) -> Result<(), End> {
        self.state.phase = Phase::Ended;
        self.pending.clear();
        self.early.clear();
        self.commands.clear();
        self.buffered = 0;
        Err(reason)
    }

    pub fn update(&mut self, id: i64, event: Update<C>) -> Result<(), End> {
        if id <= 0
            || self.state.phase == Phase::Ended
            || (self.state.id != 0 && self.state.id != id)
        {
            return Ok(());
        }
        if self.state.id == 0 && self.state.phase != Phase::Calling {
            return Ok(());
        }
        let event = match event {
            Update::Signal(data) if data.is_empty() || data.len() > MAX_PACKET => {
                Update::End(End::InvalidPacket)
            }
            other => other,
        };
        if let Update::Signal(data) = &event {
            self.buffered += data.len();
            if self.buffered > MAX_BUFFERED_BYTES {
                return self.finish(End::Overloaded);
            }
        }
        if self.state.id == 0 {
            if self.pending.len() >= MAX_PENDING {
                return self.finish(End::Overloaded);
            }
            self.pending.push((id, event));
            return Ok(());
        }
        match event {
            Update::Ringing if self.state.phase == Phase::Calling => {
                self.state.phase = Phase::Ringing
            }
            Update::Exchanging if matches!(self.state.phase, Phase::Calling | Phase::Ringing) => {
                self.state.phase = Phase::Exchanging
            }
            Update::Ready {
                config,
                verification,
            } if matches!(
                self.state.phase,
                Phase::Calling | Phase::Ringing | Phase::Exchanging
            ) =>
            {
                self.state.phase = Phase::Connecting;
                self.state.verification = verification;
                self.commands.push(Command::Connect {
                    id,
                    outgoing: self.state.outgoing,
                    video: self.state.camera,
                    state: config,
                });
                self.commands.append(&mut self.early);
            }
            Update::Signal(data) => {
                if self.commands.len() + self.early.len() >= MAX_COMMANDS {
                    return self.finish(End::Overloaded);
                }
                let queue = if matches!(self.state.phase, Phase::Connecting | Phase::Connected) {
                    &mut self.commands
                } else {
                    &mut self.early
                };
                queue.push(Command::Signal(data));
            }
            Update::End(reason) => return self.finish(reason),
            _ => {}
        }
        Ok(())
    }

    pub fn take_commands(&mut self) -> Vec<Command<C>> {
        if self.early.is_empty() && self.pending.is_empty() {
            self.buffered = 0;
        }
        std::mem::take(&mut self.commands)
    }

    pub fn toggle_camera(&mut self) {
        if self.state.phase == Phase::Connected && self.state.video && self.camera_target.is_none()
        {
            let enabled = !self.state.camera;
            self.camera_target = Some(enabled);
            self.commands.push(Command::Camera(enabled));
        }
    }

    pub fn toggle_mute(&mut self) {
        if self.state.phase == Phase::Connected && !self.mute_pending {
            self.mute_pending = true;
            self.commands.push(Command::Mute(!self.state.muted));
        }
    }

    pub fn media(&mut self, event: MediaEvent) -> Result<(), CameraUnavailable> {
        if !matches!(self.state.phase, Phase::Connecting | Phase::Connected) {
            return Ok(());
        }
        match event {
            MediaEvent::Connected if self.state.phase == Phase::Connecting => {
                self.connected = Some(Instant::now());
                self.state.phase = Phase::Connected;
            }
            MediaEvent::Camera(enabled) => {
                let expected = self.camera_target.take().unwrap_or(self.state.camera);
                self.state.camera = enabled;
                if expected && !enabled {
                    return Err(CameraUnavailable);
                }
            }
            MediaEvent::Muted(muted) => {
                self.state.muted = muted;
                self.mute_pending = false;
            }
            MediaEvent::RemoteCamera(enabled) => self.state.remote_hidden = !enabled,
            MediaEvent::RemoteMuted(muted) => self.state.remote_muted = muted,
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct CameraUnavailable;

#[cfg(test)]
mod tests;
