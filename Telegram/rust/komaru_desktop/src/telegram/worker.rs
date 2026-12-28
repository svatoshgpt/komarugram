use super::native::{Client, parameters};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

static ACTIVE: Mutex<()> = Mutex::new(());
const WAIT_SECONDS: f64 = 0.03;
type Event = Result<Value, &'static str>;

pub struct Connection {
    commands: Option<SyncSender<Value>>,
    events: async_channel::Receiver<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Connection {
    pub fn start() -> Self {
        Self::with_parameters(parameters)
    }

    pub(super) fn with_parameters(config: impl Fn() -> Event + Send + 'static) -> Self {
        let (commands, rx) = mpsc::sync_channel(64);
        let (tx, events) = async_channel::bounded(256);
        let worker = thread::spawn(move || {
            if let Err(message) = run(rx, &tx, config) {
                let _ = tx.send_blocking(Err(message));
            }
        });
        Self {
            commands: Some(commands),
            events,
            worker: Some(worker),
        }
    }
    pub fn send(&self, request: Value) -> Result<(), &'static str> {
        self.commands
            .as_ref()
            .unwrap()
            .try_send(request)
            .map_err(|e| match e {
                TrySendError::Full(_) => "Очередь Telegram заполнена. Перезапустите клиент",
                TrySendError::Disconnected(_) => "Подключение к Telegram закрыто",
            })
    }
    pub fn events(&self) -> async_channel::Receiver<Event> {
        self.events.clone()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.events.close();
        self.commands.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(
    rx: Receiver<Value>,
    tx: &async_channel::Sender<Event>,
    config: impl Fn() -> Event,
) -> Result<(), &'static str> {
    let _active = ACTIVE.try_lock().map_err(|_| "TDLib уже запущена")?;
    let mut params = Some(config()?);
    let mut client = Client::open()?;
    let mut closing = false;
    let mut restart = false;
    let mut timeout = WAIT_SECONDS;
    loop {
        if !closing {
            match rx.try_recv() {
                Ok(command) if command["@type"] == "restartQrLogin" => {
                    restart = true;
                    closing = true;
                    client.send(&json!({"@type":"close"}));
                }
                Ok(command) => {
                    client.send(&command);
                    timeout = 0.0;
                }
                Err(TryRecvError::Disconnected) => {
                    closing = true;
                    client.send(&json!({"@type":"close"}));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let Some(event) = client.receive(timeout) else {
            timeout = WAIT_SECONDS;
            continue;
        };
        timeout = 0.0;
        let auth = &event["authorization_state"]["@type"];
        if auth == "authorizationStateClosed" {
            if restart && !tx.is_closed() {
                params = Some(config()?);
                client = Client::open()?;
                restart = false;
                closing = false;
                continue;
            }
            let _ = tx.send_blocking(Ok(event));
            return Ok(());
        }
        if closing {
            continue;
        }
        if auth == "authorizationStateWaitTdlibParameters"
            && let Some(mut parameters) = params.take()
        {
            parameters["@extra"] = json!({"kind":"parameters"});
            client.send(&parameters);
        }
        if tx.send_blocking(Ok(event)).is_err() {
            closing = true;
            client.send(&json!({"@type":"close"}));
        }
    }
}
