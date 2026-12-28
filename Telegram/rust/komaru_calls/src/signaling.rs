use aes::cipher::{KeyIvInit, StreamCipher};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use sctp_proto::{
    Association, AssociationHandle, ClientConfig, DatagramEvent, Endpoint, EndpointConfig, Event,
    Payload, PayloadProtocolIdentifier as Ppi, ServerConfig, TransportConfig,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const LIMIT: usize = 65536;
const REMOTE: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 5000);
type Key = Zeroizing<[u8; 256]>;
type Cipher = ctr::Ctr128BE<aes::Aes256>;

#[derive(Debug, PartialEq, Eq)]
pub enum SignalError {
    Transport,
    Format,
    Limit,
    Authentication,
}
use SignalError::*;
type Result<T> = std::result::Result<T, SignalError>;

struct Envelope {
    key: Key,
    outgoing: bool,
    sent: u32,
    received: u32,
}

impl Envelope {
    fn apply(&self, x: usize, tag: &[u8], payload: &mut [u8]) {
        let a = Zeroizing::new(<[u8; 32]>::from(
            Sha256::new()
                .chain_update(tag)
                .chain_update(&self.key[x..x + 36])
                .finalize(),
        ));
        let b = Zeroizing::new(<[u8; 32]>::from(
            Sha256::new()
                .chain_update(&self.key[x + 40..x + 76])
                .chain_update(tag)
                .finalize(),
        ));
        let mut key = Zeroizing::new([0u8; 32]);
        key[..8].copy_from_slice(&a[..8]);
        key[8..24].copy_from_slice(&b[8..24]);
        key[24..].copy_from_slice(&a[24..]);
        let mut iv = Zeroizing::new([0u8; 16]);
        iv[..4].copy_from_slice(&b[..4]);
        iv[4..12].copy_from_slice(&a[8..16]);
        iv[12..].copy_from_slice(&b[24..28]);
        Cipher::new((&*key).into(), (&*iv).into()).apply_keystream(payload);
    }

    fn digest(&self, x: usize, data: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(&self.key[88 + x..120 + x])
            .chain_update(data)
            .finalize()
            .into()
    }

    fn seal(&mut self, data: &Value) -> Result<Vec<u8>> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder
            .write_all(data.to_string().as_bytes())
            .map_err(|_| Format)?;
        let compressed = encoder.finish().map_err(|_| Format)?;
        if compressed.len() > LIMIT - 20 || self.sent >= 0x3fff_ffff {
            return Err(Limit);
        }
        self.sent += 1;
        let x = if self.outgoing { 128 } else { 136 };
        let mut frame = vec![0u8; 16];
        frame.extend(self.sent.to_be_bytes());
        frame.extend(compressed);
        let (tag, body) = frame.split_at_mut(16);
        tag.copy_from_slice(&self.digest(x, body)[8..24]);
        self.apply(x, tag, body);
        Ok(frame)
    }

    fn open(&mut self, frame: &mut [u8]) -> Result<Option<Value>> {
        if !(21..=LIMIT).contains(&frame.len()) {
            return Err(Format);
        }
        let x = if self.outgoing { 136 } else { 128 };
        let (tag, body) = frame.split_at_mut(16);
        self.apply(x, tag, body);
        if !bool::from(self.digest(x, body)[8..24].ct_eq(tag)) {
            return Err(Authentication);
        }
        let seq = u32::from_be_bytes(body[..4].try_into().unwrap());
        if seq <= self.received {
            return Ok(None);
        }
        let data = &body[4..];
        let mut clear = Vec::new();
        if data.starts_with(&[0x1f, 0x8b]) {
            GzDecoder::new(data)
                .take((LIMIT + 1) as u64)
                .read_to_end(&mut clear)
                .map_err(|_| Format)?;
            if clear.len() > LIMIT {
                return Err(Limit);
            }
        } else {
            clear.extend(data)
        }
        let parsed = serde_json::from_slice(&clear).map_err(|_| Format)?;
        self.received = seq;
        Ok(Some(parsed))
    }
}

pub struct Signaling {
    endpoint: Endpoint,
    assoc: Option<(AssociationHandle, Association)>,
    envelope: Envelope,
    connected: bool,
    queue: VecDeque<Vec<u8>>,
}

impl Signaling {
    pub fn new(key: Key, outgoing: bool) -> Result<Self> {
        let transport = Arc::new(
            TransportConfig::default()
                .with_max_receive_buffer_size(256 * 1024)
                .with_max_receive_message_size(LIMIT as u32)
                .with_max_send_message_size(LIMIT as u32)
                .with_rto_initial_ms(400),
        );
        let mut server = ServerConfig::default();
        server.transport = transport.clone();
        let mut endpoint =
            Endpoint::new(Arc::new(EndpointConfig::default()), Some(Arc::new(server)));
        let assoc = if outgoing {
            let mut cfg = ClientConfig::default();
            cfg.transport = transport;
            Some(endpoint.connect(cfg, REMOTE).map_err(|_| Transport)?)
        } else {
            None
        };
        Ok(Self {
            endpoint,
            assoc,
            envelope: Envelope {
                key,
                outgoing,
                sent: 0,
                received: 0,
            },
            connected: false,
            queue: VecDeque::new(),
        })
    }

    pub fn send(&mut self, value: &Value) -> Result<()> {
        if self.queue.len() >= 32 {
            return Err(Limit);
        }
        self.queue.push_back(self.envelope.seal(value)?);
        Ok(())
    }

    pub fn receive(&mut self, now: Instant, data: &[u8]) -> Result<()> {
        if !(12..=LIMIT).contains(&data.len()) {
            return Err(Format);
        }
        if let Some((id, event)) =
            self.endpoint
                .handle(now, REMOTE, None, None, data.to_vec().into())
        {
            match event {
                DatagramEvent::NewAssociation(a) if self.assoc.is_none() => {
                    self.assoc = Some((id, a))
                }
                DatagramEvent::AssociationEvent(e) => {
                    if let Some((active, a)) = &mut self.assoc
                        && *active == id
                    {
                        a.handle_event(e)
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn poll(&mut self, now: Instant, mut transmit: impl FnMut(Vec<u8>)) -> Result<Vec<Value>> {
        let mut received = Vec::new();
        if let Some((handle, a)) = &mut self.assoc {
            a.handle_timeout(now);
            while let Some(e) = a.poll_endpoint_event() {
                if let Some(e) = self.endpoint.handle_event(*handle, e) {
                    a.handle_event(e);
                }
            }
            while let Some(event) = a.poll() {
                match event {
                    Event::Connected => {
                        if a.stream(0).is_err() {
                            a.open_stream(0, Ppi::Binary).map_err(|_| Transport)?;
                        }
                        self.connected = true;
                    }
                    Event::AssociationLost { .. } => return Err(Transport),
                    _ => {}
                }
            }
            if self.connected {
                let mut stream = a.stream(0).map_err(|_| Transport)?;
                while let Some(chunks) = stream.read().map_err(|_| Transport)? {
                    if chunks.ppi != Ppi::Binary || chunks.len() > LIMIT || received.len() >= 32 {
                        return Err(Limit);
                    }
                    let mut frame = vec![0; chunks.len()];
                    if chunks.read(&mut frame).map_err(|_| Format)? != frame.len() {
                        return Err(Format);
                    }
                    if let Some(v) = self.envelope.open(&mut frame)? {
                        received.push(v)
                    }
                }
                while let Some(data) = self.queue.pop_front() {
                    if stream
                        .write_with_ppi(&data, Ppi::Binary)
                        .map_err(|_| Transport)?
                        != data.len()
                    {
                        return Err(Transport);
                    }
                }
            }
        }
        for _ in 0..64 {
            let Some(t) = self
                .endpoint
                .poll_transmit()
                .or_else(|| self.assoc.as_mut()?.1.poll_transmit(now))
            else {
                break;
            };
            if let Payload::RawEncode(packets) = t.payload {
                for packet in packets {
                    transmit(packet.to_vec())
                }
            }
        }
        Ok(received)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn authenticates_before_accepting_and_discards_duplicates() {
        let mut a = Signaling::new(Zeroizing::new([0x42; 256]), true).unwrap();
        let mut b = Signaling::new(Zeroizing::new([0x42; 256]), false).unwrap();
        let data = json!({"@type":"InitialSetup","pwd":"local"});
        let mut packet = a.envelope.seal(&data).unwrap();
        let mut invalid = packet.clone();
        invalid[22] ^= 1;
        assert_eq!(b.envelope.open(&mut invalid), Err(Authentication));
        assert_eq!(b.envelope.open(&mut packet.clone()), Ok(Some(data)));
        assert_eq!(b.envelope.open(&mut packet), Ok(None));
    }

    #[test]
    fn ordered_signaling_recovers_after_lost_init() {
        let mut a = Signaling::new(Zeroizing::new([5; 256]), true).unwrap();
        let mut b = Signaling::new(Zeroizing::new([5; 256]), false).unwrap();
        let data = json!({"@type":"Candidates","candidates":[{"sdpString":"candidate:1"}]});
        a.send(&data).unwrap();
        b.send(&data).unwrap();
        let mut now = Instant::now();
        a.poll(now, |_| {}).unwrap();
        let mut heard = vec![];
        for _ in 0..300 {
            now += std::time::Duration::from_millis(20);
            heard.extend(a.poll(now, |p| b.receive(now, &p).unwrap()).unwrap());
            heard.extend(b.poll(now, |p| a.receive(now, &p).unwrap()).unwrap());
            if heard.len() == 2 {
                break;
            }
        }
        assert_eq!(heard, [data.clone(), data]);
    }
}
