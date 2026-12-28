use super::Asset;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};

pub(super) fn location() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .map(|root| root.join("KomaruGram/Rust/updates"))
}

fn copy(source: &Path, dest: &mut File, size: u64) -> io::Result<()> {
    let file = File::open(source)?;
    if file.metadata()?.len() != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    io::copy(&mut file.take(size), dest)?;
    Ok(())
}

fn save(dir: &Path, source: &Path, name: &str, size: u64) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    copy(source, tmp.as_file_mut(), size)?;
    tmp.persist(dir.join(name))?;
    Ok(())
}

pub(super) fn prepare(
    asset: &Asset,
    path: &Path,
    dir: Option<&Path>,
    name: &str,
    fetch: impl FnOnce(&Asset, &mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    if let Some(dir) = dir {
        if copy(&dir.join(name), &mut file, asset.size).is_ok() && asset.verify(path).is_ok() {
            file.sync_all()?;
            return Ok(());
        }
        file.set_len(0)?;
        file.rewind()?;
    }
    fetch(asset, &mut file)?;
    file.sync_all()?;
    drop(file);
    asset.verify(path)?;
    if let Some(dir) = dir {
        let _ = save(dir, path, name, asset.size);
    }
    Ok(())
}
