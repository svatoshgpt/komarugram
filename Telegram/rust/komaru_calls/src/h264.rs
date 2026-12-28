const MTU: usize = 1100;
const LIMIT: usize = 2 * 1024 * 1024;
const START: [u8; 4] = [0, 0, 0, 1];

pub fn packets(frame: &[u8]) -> Vec<Vec<u8>> {
    if frame.len() > LIMIT {
        return vec![];
    }
    let mut packets = vec![];
    let mut rest = frame;
    while let Some(i) = rest.windows(3).position(|w| w == [0, 0, 1]) {
        rest = &rest[i + 3..];
        let mut end = rest
            .windows(3)
            .position(|w| w == [0, 0, 1])
            .unwrap_or(rest.len());
        while end > 0 && rest[end - 1] == 0 {
            end -= 1;
        }
        let nal = &rest[..end];
        if nal.is_empty() {
            continue;
        }
        if nal.len() <= MTU {
            packets.push(nal.to_vec());
        } else {
            let parts = nal[1..].chunks(MTU - 2);
            let count = parts.len();
            for (index, part) in parts.enumerate() {
                let flags = if index == 0 {
                    128
                } else if index + 1 == count {
                    64
                } else {
                    0
                };
                let mut packet = vec![nal[0] & 224 | 28, nal[0] & 31 | flags];
                packet.extend_from_slice(part);
                packets.push(packet);
            }
        }
        if packets.len() > 2048 {
            return vec![];
        }
    }
    packets
}

#[derive(Default)]
pub struct Receiver {
    timestamp: Option<u32>,
    last: Option<u64>,
    data: Vec<u8>,
    partial: bool,
    broken: bool,
}
impl Receiver {
    pub fn receive(
        &mut self,
        seq: u64,
        time: u32,
        marker: bool,
        payload: &[u8],
    ) -> Option<Vec<u8>> {
        if self.last.is_some_and(|last| last >= seq) {
            return None;
        }
        if self.timestamp != Some(time) {
            self.timestamp = Some(time);
            self.data.clear();
            self.partial = false;
            self.broken = false;
        } else if self.last != seq.checked_sub(1) {
            self.broken = true;
        }
        self.last = Some(seq);
        if self.broken || !self.append(payload) {
            self.broken = true;
            return None;
        }
        if marker {
            self.broken = true;
            if !self.partial && !self.data.is_empty() {
                return Some(std::mem::take(&mut self.data));
            }
        }
        None
    }
    fn append(&mut self, p: &[u8]) -> bool {
        let Some(&header) = p.first() else {
            return false;
        };
        if self.data.len() + p.len() + 4 > LIMIT || header & 128 != 0 {
            return false;
        }
        match header & 31 {
            1..=23 if !self.partial => {
                self.data.extend(START);
                self.data.extend_from_slice(p);
            }
            24 if !self.partial => {
                let mut rest = &p[1..];
                while rest.len() >= 3 {
                    let n = u16::from_be_bytes([rest[0], rest[1]]) as usize;
                    if n == 0
                        || n > rest.len() - 2
                        || !(1..=23).contains(&(rest[2] & 31))
                        || self.data.len() + n + 4 > LIMIT
                    {
                        return false;
                    }
                    self.data.extend(START);
                    self.data.extend_from_slice(&rest[2..2 + n]);
                    rest = &rest[2 + n..];
                }
                return rest.is_empty() && p.len() > 1;
            }
            28 if p.len() > 2 => {
                let start = p[1] & 128 != 0;
                let end = p[1] & 64 != 0;
                if start == self.partial || start && end || !(1..=23).contains(&(p[1] & 31)) {
                    return false;
                }
                if start {
                    self.data.extend(START);
                    self.data.push(header & 224 | p[1] & 31);
                }
                self.partial = !end;
                self.data.extend_from_slice(&p[2..]);
            }
            _ => return false,
        }
        true
    }
}

#[test]
fn loss_discards_fragmented_frame_and_recovers() {
    let mut frame = vec![0, 0, 0, 1, 103, 1, 0, 0, 0, 1, 101];
    frame.extend([42; 4000]);
    let parts = packets(&frame);
    let mut rx = Receiver::default();
    for (i, p) in parts.iter().enumerate() {
        if i != 2 {
            assert!(rx.receive(i as u64, 0, i + 1 == parts.len(), p).is_none());
        }
    }
    let mut got = None;
    for (i, p) in parts.iter().enumerate() {
        got = rx.receive(10 + i as u64, 1, i + 1 == parts.len(), p);
    }
    assert_eq!(got.unwrap(), frame);
    assert_eq!(
        rx.receive(30, 2, true, &[24, 0, 2, 103, 1, 0, 2, 104, 2])
            .unwrap(),
        [0, 0, 0, 1, 103, 1, 0, 0, 0, 1, 104, 2]
    );
}
