use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const DLLS: &[(&str, &[u8])] = &[
    (
        "libcrypto-3-x64.dll",
        include_bytes!(concat!(env!("KOMARU_TDLIB_DIR"), "/libcrypto-3-x64.dll")),
    ),
    (
        "libssl-3-x64.dll",
        include_bytes!(concat!(env!("KOMARU_TDLIB_DIR"), "/libssl-3-x64.dll")),
    ),
    (
        "libz.dll",
        include_bytes!(concat!(env!("KOMARU_TDLIB_DIR"), "/libz.dll")),
    ),
    (
        "tdjson.dll",
        include_bytes!(concat!(env!("KOMARU_TDLIB_DIR"), "/tdjson.dll")),
    ),
];

fn matches(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut buffer = [0; 65536];
    for chunk in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

fn install(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let path = dir.join(name);
    if matches(&path, bytes)? {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    if let Err(e) = tmp.persist(&path)
        && !matches(&path, bytes)?
    {
        return Err(e.error);
    }
    Ok(())
}

pub(super) fn library() -> Result<PathBuf, &'static str> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Не найден LOCALAPPDATA")?
        .join("KomaruGram")
        .join("Rust")
        .join("tdlib-win-x64-1.8.71");
    fs::create_dir_all(&dir).map_err(|_| "Не удалось создать каталог TDLib")?;
    for &(name, bytes) in DLLS {
        install(&dir, name, bytes)
            .map_err(|_| "Не удалось установить библиотеки TDLib в LOCALAPPDATA")?;
    }
    Ok(dir.join("tdjson.dll"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reuses_exact_dll_and_repairs_same_length_damage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.dll");
        let bytes = vec![42; 65537];
        install(dir.path(), "test.dll", &bytes).unwrap();
        let epoch = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1234567890);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(epoch)
            .unwrap();
        install(dir.path(), "test.dll", &bytes).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), epoch);
        fs::write(&path, vec![0; bytes.len()]).unwrap();
        install(dir.path(), "test.dll", &bytes).unwrap();
        assert!(matches(&path, &bytes).unwrap());
    }
}
