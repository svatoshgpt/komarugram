use base64::{Engine, engine::general_purpose::STANDARD};
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library,
};
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::*;

fn protect(bytes: &mut [u8], encrypt: bool) -> Result<Vec<u8>, &'static str> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes
            .len()
            .try_into()
            .map_err(|_| "Повреждён ключ профиля")?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Не удалось открыть ключ профиля Windows");
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

fn database_key(dir: &Path) -> Result<String, &'static str> {
    let path = dir.join("key.dpapi");
    let key = match fs::read(&path) {
        Ok(mut sealed) => protect(&mut sealed, false)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !dir.join("db").exists() => {
            let mut key = vec![0; 32];
            if unsafe {
                BCryptGenRandom(
                    null_mut(),
                    key.as_mut_ptr(),
                    32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            } < 0
            {
                return Err("Не удалось создать ключ профиля");
            }
            let sealed = protect(&mut key, true)?;
            fs::File::create_new(path)
                .and_then(|mut file| {
                    file.write_all(&sealed)?;
                    file.sync_all()
                })
                .map_err(|_| "Не удалось сохранить ключ профиля")?;
            key
        }
        _ => return Err("Нет доступа к ключу профиля"),
    };
    if key.len() != 32 {
        return Err("Повреждён ключ профиля");
    }
    Ok(STANDARD.encode(key))
}

fn app_credentials() -> Result<(i32, String), &'static str> {
    #[cfg(feature = "portable")]
    let (id, hash, missing) = (
        env!("TDESKTOP_API_ID").to_owned(),
        env!("TDESKTOP_API_HASH").to_owned(),
        "Неверные параметры приложения в сборке KomaruGram",
    );
    #[cfg(not(feature = "portable"))]
    let (id, hash, missing) = (
        std::env::var("TDESKTOP_API_ID").unwrap_or_default(),
        std::env::var("TDESKTOP_API_HASH").unwrap_or_default(),
        "Задайте TDESKTOP_API_ID и TDESKTOP_API_HASH через prepare-tdlib.ps1 -PromptApi и перезапустите клиент",
    );
    let id = id.parse::<i32>().ok().filter(|id| *id > 0).ok_or(missing)?;
    if hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(missing);
    }
    Ok((id, hash))
}

fn profile_dir(root: &Path, second: bool) -> PathBuf {
    root.join(if second { "tdlib-2" } else { "tdlib" })
}

pub(super) fn parameters(second: bool) -> Result<Value, &'static str> {
    let (id, hash) = app_credentials()?;
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Не найден LOCALAPPDATA")?
        .join("KomaruGram")
        .join("Rust");
    profile_parameters(&profile_dir(&dir, second), id, &hash)
}

fn profile_parameters(dir: &Path, id: i32, hash: &str) -> Result<Value, &'static str> {
    fs::create_dir_all(dir).map_err(|_| "Не удалось создать папку профиля")?;
    let path = dir.to_str().ok_or("Некорректный путь к профилю")?;
    Ok(json!({
        "@type":"setTdlibParameters", "api_id":id, "api_hash":hash,
        "database_directory":format!("{path}/db"), "files_directory":format!("{path}/files"),
        "database_encryption_key":database_key(dir)?,
        "use_file_database":true,"use_chat_info_database":true,"use_message_database":true,
        "use_test_dc":false,"use_secret_chats":false,"system_language_code":"ru",
        "device_model":"KomaruGram Desktop","system_version":"Windows",
        "application_version":format!("{} (core {})", env!("CARGO_PKG_VERSION"), komaru_core::version())
    }))
}

type SendFn = unsafe extern "C" fn(i32, *const c_char);
type ReceiveFn = unsafe extern "C" fn(f64) -> *const c_char;
type ExecuteFn = unsafe extern "C" fn(*const c_char) -> *const c_char;
type CreateFn = unsafe extern "C" fn() -> i32;

pub(super) struct Client {
    id: i32,
    send: SendFn,
    receive: ReceiveFn,
    _library: Library,
}

impl Client {
    pub fn open() -> Result<Self, &'static str> {
        #[cfg(feature = "portable")]
        let path = super::bundle::library()?;
        #[cfg(not(feature = "portable"))]
        let path = std::env::var_os("KOMARU_TDJSON")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .map(|p| p.with_file_name("tdjson.dll"))
            })
            .filter(|path| path.is_absolute())
            .ok_or("Укажите полный путь к tdjson.dll")?;
        let path = path
            .canonicalize()
            .map_err(|_| "Не найден файл tdjson.dll")?;
        let incompatible = "Несовместимая версия tdjson.dll";
        unsafe {
            let lib=Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32)
                .map_err(|_|"Не удалось загрузить tdjson.dll и её зависимости. Укажите полный путь в KOMARU_TDJSON")?;
            let send = *lib.get::<SendFn>(b"td_send\0").map_err(|_| incompatible)?;
            let receive = *lib
                .get::<ReceiveFn>(b"td_receive\0")
                .map_err(|_| incompatible)?;
            let execute = *lib
                .get::<ExecuteFn>(b"td_execute\0")
                .map_err(|_| incompatible)?;
            let create = *lib
                .get::<CreateFn>(b"td_create_client_id\0")
                .map_err(|_| incompatible)?;
            execute(c"{\"@type\":\"setLogVerbosityLevel\",\"new_verbosity_level\":0}".as_ptr());
            let client = Self {
                id: create(),
                send,
                receive,
                _library: lib,
            };
            client.send(&json!({"@type":"getOption","name":"version"}));
            Ok(client)
        }
    }

    pub fn send(&self, request: &Value) {
        let s = CString::new(request.to_string()).expect("JSON escapes NUL");
        unsafe { (self.send)(self.id, s.as_ptr()) }
    }

    pub fn receive(&mut self, timeout: f64) -> Option<Value> {
        let ptr = unsafe { (self.receive)(timeout) };
        if ptr.is_null() {
            return None;
        }
        let event: Value =
            serde_json::from_slice(unsafe { CStr::from_ptr(ptr) }.to_bytes()).ok()?;
        (event["@client_id"] == self.id).then_some(event)
    }
}

#[cfg(any(test, feature = "portable"))]
pub fn verify_login() -> Result<(), &'static str> {
    let dir = tempfile::tempdir().map_err(|_| "Temporary profile unavailable")?;
    let (id, hash) = if cfg!(feature = "portable")
        || std::env::var_os("KOMARU_TEST_APP_CREDENTIALS").is_some()
    {
        app_credentials()?
    } else {
        (1, "0".repeat(32))
    };
    let mut params = profile_parameters(dir.path(), id, &hash)?;
    params["use_test_dc"] = json!(true);
    let client = super::Connection::with_parameters(move || Ok(params.clone()));
    let events = client.events();
    let mut session = super::Session::default();
    let mut version = false;
    let mut phone = false;
    let mut closing = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        let event = match events.try_recv() {
            Ok(result) => result?,
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            }
            Err(async_channel::TryRecvError::Closed) => return Err("TDLib worker stopped"),
        };
        session.apply(&event);
        version |= event["@type"] == "optionValueString";
        phone |= session.stage == super::Stage::Phone;
        if event["@type"] == "error" {
            return Err("TDLib request failed");
        }
        if version && phone && !closing {
            client.send(json!({"@type":"close"}))?;
            closing = true;
        }
        if session.stage == super::Stage::Closed {
            return if closing {
                Ok(())
            } else {
                Err("Unexpected TDLib shutdown")
            };
        }
    }
    Err("TDLib handshake timed out")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_keep_separate_databases_keys_and_media_on_reopen() {
        let root = tempfile::tempdir().unwrap();
        let load = |second| {
            profile_parameters(&profile_dir(root.path(), second), 1, &"0".repeat(32)).unwrap()
        };
        let main = load(false);
        let other = load(true);
        assert_eq!(profile_dir(root.path(), false), root.path().join("tdlib"));
        for field in [
            "database_directory",
            "database_encryption_key",
            "files_directory",
        ] {
            assert_ne!(main[field], other[field]);
        }
        assert_eq!(main, load(false));
        assert_eq!(other, load(true));
    }

    #[test]
    fn protected_key_survives_restart_and_rejects_damage() {
        let dir = std::env::temp_dir().join(format!("komaru-key-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let key = database_key(&dir).unwrap();
        assert_eq!(database_key(&dir).unwrap(), key);
        let path = dir.join("key.dpapi");
        fs::write(&path, b"broken").unwrap();
        assert!(database_key(&dir).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a local TDLib DLL"]
    fn native_proxy_settings() {
        let dir = tempfile::tempdir().unwrap();
        let params = profile_parameters(dir.path(), 1, &"0".repeat(32)).unwrap();
        let connection = super::super::Connection::with_parameters(move || {
            let mut params = params.clone();
            params["use_test_dc"] = json!(true);
            Ok(params)
        });
        let events = connection.events();
        let mut s = super::super::Session::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut step = 0;
        while step < 5 {
            assert!(std::time::Instant::now() < deadline, "stuck at step {step}");
            let Ok(event) = events.try_recv() else {
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            };
            s.apply(&event.unwrap());
            assert!(s.account.notice.is_none());
            let enabled = s.proxies.first().map(|p| p.enabled);
            step = match (step, enabled) {
                (0, _) if s.stage == super::super::Stage::Phone => {
                    let web = "8561944064fc730cbfa4473562d8ec59";
                    let proxy = komaru_core::proxy::web("proxy.example.com/path", web).unwrap();
                    s.add_proxy(&proxy, super::super::Source::Own);
                    1
                }
                (1, Some(true)) => {
                    assert_eq!(s.proxies[0].kind(), "WEB");
                    assert_eq!(s.proxies[0].address(), "proxy.example.com/path");
                    let proxy = komaru_core::proxy::parse("127.0.0.1:9:8561944064fc730cbfa4473562d8ec59");
                    s.edit_proxy(s.proxies[0].id, &proxy.unwrap());
                    2
                }
                (2, Some(true)) if s.proxies[0].kind() == "MTPROTO" => {
                    assert_eq!(s.proxies[0].address(), "127.0.0.1:9");
                    s.use_proxy(None);
                    s.proxies.clear();
                    3
                }
                (3, Some(false)) => {
                    s.delete_proxy(s.proxies[0].id, true);
                    s.forget_deleted_proxies();
                    s.proxies_known = false;
                    4
                }
                (4, None) if s.proxies_known => 5,
                (step, _) => step,
            };
            for request in s.take_requests() {
                connection.send(request).unwrap();
            }
        }
    }

    #[test]
    #[ignore = "requires a local TDLib DLL"]
    fn native_handshake_and_close() {
        verify_login().unwrap();
    }
}
