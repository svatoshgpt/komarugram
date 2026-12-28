//! The way from the process of an agent to the client.

use super::protocol::{Call, Rules, handle};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::core::w;

/// One line is not longer than this.
const LIMIT: u64 = 32 << 20;
const START: Duration = Duration::from_secs(40);

/// Every profile of every user has its own.
fn name() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in ["LOCALAPPDATA", "USERDOMAIN", "USERNAME"] {
        hash.update(std::env::var_os(part).unwrap_or_default().as_encoded_bytes());
        hash.update([0]);
    }
    let hash = hash.finalize().iter().take(12).map(|byte| format!("{byte:02x}")).collect::<String>();
    format!(r"\\.\pipe\KomaruGram-{hash}")
}

fn create(name: &str, first: bool) -> io::Result<File> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let mut descriptor = null_mut();
        // Only for the owner and the system.
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;OW)(A;;GA;;;SY)"),
            1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let handle = CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            &security,
        );
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if handle == INVALID_HANDLE_VALUE { Err(error) } else { Ok(File::from_raw_handle(handle)) }
    }
}

fn wait(pipe: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED
    }
}

fn read_line(from: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let count = from.take(LIMIT).read_until(b'\n', &mut line).ok()?;
    (count > 0 && line.ends_with(b"\n")).then_some(line)
}

/// Waits for agents while it lives.
pub struct Listener {
    name: String,
    stop: Arc<AtomicBool>,
    rules: Arc<Mutex<Rules>>,
}

impl Listener {
    pub fn start(rules: Rules, calls: async_channel::Sender<Call>) -> io::Result<Self> {
        Self::named(name(), rules, calls)
    }

    fn named(name: String, rules: Rules, calls: async_channel::Sender<Call>) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let rules = Arc::new(Mutex::new(rules));
        let mut pipe = create(&name, true)?;
        let (place, stopped, known) = (name.clone(), stop.clone(), rules.clone());
        std::thread::Builder::new().name("mcp".into()).spawn(move || {
            loop {
                let connected = wait(&pipe);
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(next) = create(&place, false) else {
                    return;
                };
                let current = std::mem::replace(&mut pipe, next);
                if connected {
                    let (calls, stopped, known) = (calls.clone(), stopped.clone(), known.clone());
                    let _ = std::thread::Builder::new()
                        .name("mcp agent".into())
                        .spawn(move || serve(current, &calls, &stopped, &known));
                }
            }
        })?;
        Ok(Self { name, stop, rules })
    }

    pub fn set_rules(&self, rules: Rules) {
        *self.rules.lock().unwrap_or_else(|error| error.into_inner()) = rules;
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Lets the thread see it.
        let _ = open(&self.name);
    }
}

fn serve(pipe: File, calls: &async_channel::Sender<Call>, stop: &AtomicBool, rules: &Mutex<Rules>) {
    let mut reader = BufReader::new(&pipe);
    while let Some(line) = read_line(&mut reader) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let rules = rules.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => handle(&message, &rules, &|call| calls.send_blocking(call).is_ok()),
            Err(_) => Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})),
        };
        if let Some(answer) = answer
            && (&pipe).write_all(format!("{answer}\n").as_bytes()).is_err()
        {
            return;
        }
    }
}

fn open(name: &str) -> io::Result<File> {
    File::options().read(true).write(true).open(name)
}

/// Starts the client when it is closed. It has to be allowed in its settings.
fn connect() -> Result<File, String> {
    let name = name();
    if let Ok(pipe) = open(&name) {
        return Ok(pipe);
    }
    if !crate::preferences::Preferences::load().agents {
        return Err("Agents are not allowed. Turn them on in KomaruGram: Settings, KomaruGram, AI agents".into());
    }
    let started = std::env::current_exe().and_then(|path| {
        use std::process::Stdio;
        std::process::Command::new(path)
            .arg("--live")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });
    if started.is_err() {
        return Err("Could not start KomaruGram".into());
    }
    let from = std::time::Instant::now();
    while from.elapsed() < START {
        std::thread::sleep(Duration::from_millis(300));
        if let Ok(pipe) = open(&name) {
            return Ok(pipe);
        }
    }
    Err("KomaruGram did not start in time".into())
}

/// One message there and one back, notifications have no answer.
fn exchange(pipe: &File, reader: &mut impl BufRead, line: &[u8]) -> Option<Vec<u8>> {
    let mut whole = line.to_vec();
    if !whole.ends_with(b"\n") {
        whole.push(b'\n');
    }
    let mut pipe = pipe;
    pipe.write_all(&whole).ok()?;
    let message: Value = serde_json::from_slice(line).unwrap_or(json!({"id":0}));
    if message.get("id").is_none_or(Value::is_null) { Some(Vec::new()) } else { read_line(reader) }
}

/// `--mcp`, passes lines between an agent and the client.
pub fn relay() -> bool {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut client: Option<(File, BufReader<File>)> = None;
    while let Some(line) = read_line(&mut input) {
        if line.trim_ascii().is_empty() {
            continue;
        }
        let mut problem = String::from("KomaruGram was closed");
        if client.is_none() {
            match connect().and_then(|pipe| {
                let reader = pipe.try_clone().map_err(|error| error.to_string())?;
                Ok((pipe, BufReader::new(reader)))
            }) {
                Ok(found) => client = Some(found),
                Err(text) => problem = text,
            }
        }
        let answer = client.as_mut().and_then(|(pipe, reader)| exchange(pipe, reader, &line));
        let answer = answer.unwrap_or_else(|| {
            // The next message tries again.
            client = None;
            let message: Value = serde_json::from_slice(&line).unwrap_or_default();
            match message.get("id") {
                Some(id) => format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":problem}})
                )
                .into_bytes(),
                None => Vec::new(),
            }
        });
        if output.write_all(&answer).and_then(|()| output.flush()).is_err() {
            return false;
        }
    }
    true
}

/// `--cli tool {json}`, one call with its result in the console.
pub fn command(tool: &str, arguments: Option<&str>) -> bool {
    #[cfg(feature = "portable")]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let arguments: Value = match serde_json::from_str(arguments.unwrap_or("{}")) {
        Ok(arguments) => arguments,
        Err(error) => {
            eprintln!("{error}");
            return false;
        }
    };
    let request = if tool == "tools" {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})
    } else {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":arguments}})
    };
    let answer = connect().and_then(|pipe| {
        let reader = pipe.try_clone().map_err(|error| error.to_string())?;
        let answer = exchange(&pipe, &mut BufReader::new(reader), request.to_string().as_bytes());
        let answer = answer.ok_or("KomaruGram was closed")?;
        serde_json::from_slice::<Value>(&answer).map_err(|error| error.to_string())
    });
    match answer {
        Ok(answer) if tool == "tools" => {
            for tool in answer["result"]["tools"].as_array().into_iter().flatten() {
                println!("{:12} {}", tool["name"].as_str().unwrap_or(""), tool["description"].as_str().unwrap_or(""));
            }
            true
        }
        Ok(answer) => {
            for part in answer["result"]["content"].as_array().into_iter().flatten() {
                println!("{}", part["text"].as_str().unwrap_or("[image]"));
            }
            if let Some(error) = answer["error"]["message"].as_str() {
                eprintln!("{error}");
            }
            answer["result"]["isError"] == false
        }
        Err(error) => {
            eprintln!("{error}");
            false
        }
    }
}

#[test]
fn passes_calls_through_the_pipe() {
    let name = format!("{}-test-{}", name(), std::process::id());
    let (calls, asked) = async_channel::bounded(4);
    let listener = Listener::named(name.clone(), Rules::default(), calls).unwrap();
    let worker = std::thread::spawn(move || {
        while let Ok(call) = asked.recv_blocking() {
            let text = format!("{} {}", call.name, call.arguments["chat"]);
            let _ = call.reply.send(Ok(vec![json!({"type":"text","text":text})]));
        }
    });
    for round in 0..3 {
        let pipe = open(&name).unwrap();
        let mut reader = BufReader::new(pipe.try_clone().unwrap());
        let quiet = json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string();
        assert_eq!(exchange(&pipe, &mut reader, quiet.as_bytes()), Some(vec![]));
        let call = json!({"id":round,"method":"tools/call","params":{"name":"chat","arguments":{"chat":-5}}});
        let answer = exchange(&pipe, &mut reader, call.to_string().as_bytes()).unwrap();
        let answer: Value = serde_json::from_slice(&answer).unwrap();
        assert_eq!((&answer["id"], &answer["result"]["content"][0]["text"]), (&json!(round), &json!("chat -5")));
    }
    listener.set_rules(Rules { off: 0xff, ..Default::default() });
    let pipe = open(&name).unwrap();
    let mut reader = BufReader::new(pipe.try_clone().unwrap());
    let answer = exchange(&pipe, &mut reader, br#"{"id":1,"method":"tools/list"}"#).unwrap();
    assert!(String::from_utf8(answer).unwrap().contains(r#""tools":[]"#));
    drop((pipe, reader, listener));
    worker.join().unwrap();
    assert!(open(&name).is_err());
}
