mod cache;
mod publisher;
mod startup;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const CHANNEL: &str = "rust-windows-x64";
const REPO: &str = "svatoshgpt/komarugram";
const APP: &str = "KomaruGram.exe";
const UPDATER: &str = "Updater.exe";

pub fn current_build() -> Option<u64> {
    if !cfg!(all(feature = "portable", target_arch = "x86_64"))
        || option_env!("KOMARU_RUST_UPDATE_CHANNEL") != Some(CHANNEL)
        || publisher::key().is_none()
    {
        return None;
    }
    option_env!("KOMARU_RUST_BUILD_ID")?
        .parse()
        .ok()
        .filter(|&id| id > 0)
}

pub fn confirm_startup() -> io::Result<()> {
    startup::confirm(current_build())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
    digest: Option<String>,
}

impl Asset {
    fn build_id(&self, stem: &str, max_size: u64) -> Option<u64> {
        if self.state != "uploaded" || !(1..=max_size).contains(&self.size) {
            return None;
        }
        let hash = self.digest.as_deref()?.strip_prefix("sha256:")?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let number = self
            .name
            .strip_prefix(stem)?
            .strip_prefix('-')?
            .strip_suffix(".exe")?;
        let id = number.parse::<u64>().ok()?;
        (number == id.to_string()).then_some(id)
    }

    fn verify(&self, path: &Path) -> io::Result<()> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() != self.size {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut sha = Sha256::new();
        io::copy(&mut file, &mut sha)?;
        let digest = format!("sha256:{:x}", sha.finalize());
        if !self
            .digest
            .as_ref()
            .is_some_and(|hash| hash.eq_ignore_ascii_case(&digest))
        {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

struct Package {
    id: u64,
    client: Asset,
    updater: Asset,
}

fn select(data: &[u8], current: u64) -> io::Result<Option<Package>> {
    let Release {
        tag_name,
        draft,
        prerelease,
        assets,
    } = serde_json::from_slice(data)?;
    if draft || !prerelease || tag_name != CHANNEL || current == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut clients = std::collections::BTreeMap::new();
    let mut updaters = std::collections::BTreeMap::new();
    for asset in assets {
        let (id, map) = if let Some(id) = asset.build_id("KomaruGram", 256 << 20) {
            (id, &mut clients)
        } else if let Some(id) = asset.build_id("Updater", 16 << 20) {
            (id, &mut updaters)
        } else {
            continue;
        };
        if id > current && map.insert(id, asset).is_some() {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    Ok(clients.into_iter().rev().find_map(|(id, client)| {
        Some(Package {
            id,
            client,
            updater: updaters.remove(&id)?,
        })
    }))
}

pub struct Pending {
    stage: TempDir,
    package: Package,
    _lock: File,
}

fn checked_run(command: &mut Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("Update check failed"))
            };
        }
        if started.elapsed() > Duration::from_secs(60) {
            child.kill()?;
            child.wait()?;
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn lock_install(root: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(root.join(".komaru-rust.lock"))
}

fn stage(
    root: &Path,
    package: Package,
    cache_dir: Option<&Path>,
    fetch: impl Fn(&Asset, &mut File) -> io::Result<()>,
) -> io::Result<Pending> {
    let lock = lock_install(root)?;
    if !root.join(UPDATER).is_file() || !root.join(APP).is_file() {
        return Err(ErrorKind::NotFound.into());
    }
    let dir = tempfile::Builder::new()
        .prefix(".komaru-rust-")
        .tempdir_in(root)?;
    let inbox = dir.path().join("tupdates/temp");
    fs::create_dir_all(&inbox)?;
    let updater = dir.path().join(UPDATER);
    cache::prepare(
        &package.client,
        &inbox.join(APP),
        cache_dir,
        "client.bin",
        &fetch,
    )?;
    cache::prepare(&package.updater, &updater, cache_dir, "updater.bin", fetch)?;
    File::create_new(inbox.join("ready"))?;
    checked_run(
        Command::new(updater)
            .current_dir(dir.path())
            .args(["-update", "-justupdate"]),
    )?;
    let staged = Pending {
        stage: dir,
        package,
        _lock: lock,
    };
    staged.verify()?;
    let profile = tempfile::tempdir()?;
    for check in ["--check-ui", "--check-tdlib"] {
        checked_run(
            Command::new(staged.stage.path().join(APP))
                .current_dir(staged.stage.path())
                .env("LOCALAPPDATA", profile.path())
                .arg(check),
        )?;
    }
    Ok(staged)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Download { updater: bool, percent: u8 },
    Verifying,
}

pub fn check(progress: impl Fn(Progress)) -> io::Result<Option<Pending>> {
    let Some(current) = current_build() else {
        return Ok(None);
    };
    let exe = std::env::current_exe()?;
    if exe.file_name().and_then(|s| s.to_str()) != Some(APP) {
        return Ok(None);
    }
    let root = exe.parent().ok_or(ErrorKind::InvalidInput)?;
    let mut body = Vec::new();
    let api = format!("/repos/{REPO}/releases/tags/{CHANNEL}");
    if let Err(e) = crate::http::get("api.github.com", &api, 2 << 20, &mut body) {
        return if e.kind() == ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(e)
        };
    }
    let Some(package) = select(&body, current)? else {
        return Ok(None);
    };
    let key = publisher::key().ok_or(ErrorKind::InvalidData)?;
    let mut sig = Vec::new();
    let signature_path = format!(
        "/{REPO}/releases/download/{CHANNEL}/KomaruGram-{}.sig",
        package.id
    );
    crate::http::get("github.com", &signature_path, 1024, &mut sig)?;
    publisher::verify(&package, &key, &sig)?;
    progress(Progress::Verifying);
    let staged = stage(
        root,
        package,
        cache::location().as_deref(),
        |asset, file| {
            let path = format!("/{REPO}/releases/download/{CHANNEL}/{}", asset.name);
            let notify = |percent| {
                progress(Progress::Download {
                    updater: asset.name.starts_with("Updater-"),
                    percent,
                })
            };
            notify(0);
            let output = publisher::Download {
                writer: file,
                total: asset.size,
                received: 0,
                notify: &notify,
            };
            crate::http::get("github.com", &path, asset.size, output)?;
            progress(Progress::Verifying);
            Ok(())
        },
    )?;
    checked_run(
        Command::new(staged.stage.path().join(APP))
            .current_dir(staged.stage.path())
            .arg("--check-update-build")
            .arg(staged.build().to_string()),
    )?;
    Ok(Some(staged))
}

impl Pending {
    pub fn build(&self) -> u64 {
        self.package.id
    }

    fn verify(&self) -> io::Result<()> {
        self.package.client.verify(&self.stage.path().join(APP))?;
        self.package
            .updater
            .verify(&self.stage.path().join(UPDATER))
    }

    fn replace(&self, launch: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        self.verify()?;
        let source = self.stage.path();
        let root = source.parent().ok_or(ErrorKind::InvalidInput)?;
        let backup = root.join(".komaru-rust-previous");
        if !backup.exists() {
            fs::create_dir(&backup)?;
        }
        if !fs::symlink_metadata(&backup)?.is_dir() || backup.is_symlink() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut moved = Vec::new();
        let outcome = (|| {
            for file in [UPDATER, APP] {
                fs::rename(root.join(file), backup.join(file))?;
                moved.push(file);
                fs::rename(source.join(file), root.join(file))?;
            }
            launch(root)
        })();
        if outcome.is_err() {
            let mut rollback = Ok(());
            for file in moved.into_iter().rev() {
                if let Err(e) = fs::rename(backup.join(file), root.join(file)) {
                    rollback = Err(e);
                }
            }
            rollback?;
        }
        outcome
    }

    pub fn restart(self) -> io::Result<()> {
        if let Err(failure) = self.replace(|root| {
            startup::launch(
                Command::new(root.join(APP))
                    .current_dir(root)
                    .arg("-noupdate"),
                self.build(),
                Duration::from_secs(60),
            )
        }) {
            let root = self.stage.path().parent().ok_or(ErrorKind::InvalidInput)?;
            Command::new(root.join(APP))
                .arg("--update-failed")
                .current_dir(root)
                .spawn()?;
            return Err(failure);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
