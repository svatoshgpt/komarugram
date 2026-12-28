use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use std::io::Write;

pub(super) fn key() -> Option<Vec<u8>> {
    STANDARD
        .decode(option_env!("KOMARU_RUST_UPDATE_PUBLIC_KEY")?)
        .ok()
        .filter(|value| (256..=1100).contains(&value.len()))
}

pub(super) fn verify(package: &Package, key: &[u8], signature: &[u8]) -> io::Result<()> {
    let mut message = format!("{REPO}\n{CHANNEL}\n{}\n", package.id);
    for asset in [&package.client, &package.updater] {
        let digest = asset.digest.as_deref().ok_or(ErrorKind::InvalidData)?;
        message.push_str(&format!(
            "{} {} {}\n",
            asset.name,
            asset.size,
            digest.to_ascii_lowercase()
        ));
    }
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key)
        .verify(message.as_bytes(), signature)
        .map_err(|_| ErrorKind::InvalidData.into())
}

pub(super) struct Download<'a, W> {
    pub writer: W,
    pub total: u64,
    pub received: u64,
    pub notify: &'a dyn Fn(u8),
}

impl<W: Write> Write for Download<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.total == 0 || data.len() as u64 > self.total.saturating_sub(self.received) {
            return Err(ErrorKind::InvalidData.into());
        }
        let count = self.writer.write(data)?;
        let before = self.received * 100 / self.total;
        self.received += count as u64;
        let percent = self.received * 100 / self.total;
        if before != percent {
            (self.notify)(percent as u8);
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
