use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const TOKEN: &str = "KOMARU_RUST_STARTUP";
const PREFIX: &str = "komaru-start-";

fn marker(dir: &Path, pid: u32, build: u64) -> std::path::PathBuf {
    dir.join(format!("ready-{pid}-{build}"))
}

pub(super) fn confirm(build: Option<u64>) -> io::Result<()> {
    let Some(token) = std::env::var_os(TOKEN) else {
        return Ok(());
    };
    let token = token.to_str().ok_or(ErrorKind::InvalidInput)?;
    if !token
        .strip_prefix(PREFIX)
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let dir = std::env::temp_dir().join(token);
    let build = build.ok_or(ErrorKind::InvalidData)?;
    File::create_new(marker(&dir, std::process::id(), build))?;
    Ok(())
}

pub(super) fn launch(command: &mut Command, build: u64, timeout: Duration) -> io::Result<()> {
    let dir = tempfile::Builder::new().prefix(PREFIX).tempdir()?;
    let token = dir.path().file_name().ok_or(ErrorKind::InvalidData)?;
    let mut child = command.env(TOKEN, token).spawn()?;
    let ready = marker(dir.path(), child.id(), build);
    let started = Instant::now();
    loop {
        if ready.is_file() {
            return Ok(());
        }
        if child.try_wait()?.is_some() {
            return Err(io::Error::other(
                "Updated client exited before opening its window",
            ));
        }
        if started.elapsed() >= timeout {
            if let Err(e) = child.kill()
                && child.try_wait()?.is_none()
            {
                return Err(e);
            }
            child.wait()?;
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
