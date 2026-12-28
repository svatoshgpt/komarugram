use super::*;
use komaru_core::proxy::{self, Kind, Proxy};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ping {
    Checking,
    Available(u64),
    Failed,
}

/// Where a proxy is from, it is kept in the comment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Own,
    WebSocket,
    System,
}

impl Source {
    fn comment(self) -> &'static str {
        match self {
            Source::Own => "",
            Source::WebSocket => "KomaruGram WebSocket",
            Source::System => "KomaruGram system",
        }
    }

    fn read(comment: &str) -> Self {
        [Source::WebSocket, Source::System]
            .into_iter()
            .find(|source| source.comment() == comment)
            .unwrap_or(Source::Own)
    }
}

#[derive(Clone, Debug)]
pub struct ProxyEntry {
    pub id: i64,
    pub proxy: Proxy,
    pub source: Source,
    pub enabled: bool,
    /// Stays in the list until the box is closed and can be restored.
    pub deleted: bool,
    pub ping: Ping,
    used: i64,
}

impl ProxyEntry {
    pub fn kind(&self) -> &'static str {
        match self.proxy.kind {
            Kind::Mtproto { .. } => "MTPROTO",
            Kind::Socks5 { .. } => "SOCKS5",
            Kind::Http { .. } => "HTTP",
            Kind::Web { .. } => "WEB",
        }
    }

    /// When it was used, 0 for never.
    pub fn used(&self) -> i64 {
        self.used
    }

    pub fn address(&self) -> String {
        match &self.proxy.kind {
            Kind::Web { path, .. } if path.is_empty() => self.proxy.server.clone(),
            Kind::Web { path, .. } => format!("{}/{path}", self.proxy.server),
            _ => format!("{}:{}", self.proxy.server, self.proxy.port),
        }
    }
}

fn write(proxy: &Proxy) -> Value {
    let kind = match &proxy.kind {
        Kind::Mtproto { secret } => json!({"@type":"proxyTypeMtproto","secret":secret}),
        Kind::Socks5 { user, password } => {
            json!({"@type":"proxyTypeSocks5","username":user,"password":password})
        }
        Kind::Http { user, password } => {
            json!({"@type":"proxyTypeHttp","username":user,"password":password,"http_only":false})
        }
        Kind::Web { path, secret } => json!({"@type":"proxyTypeWeb","path":path,"secret":secret}),
    };
    json!({"@type":"proxy","server":proxy.server,"port":proxy.port,"type":kind})
}

fn read(value: &Value) -> Option<Proxy> {
    let kind = &value["type"];
    let field = |name: &str| text(&kind[name]).to_owned();
    let login = || (field("username"), field("password"));
    Some(Proxy {
        server: text(&value["server"]).to_owned(),
        port: number(&value["port"]).try_into().ok()?,
        kind: match text(&kind["@type"]) {
            "proxyTypeMtproto" => Kind::Mtproto { secret: field("secret") },
            "proxyTypeSocks5" => {
                let (user, password) = login();
                Kind::Socks5 { user, password }
            }
            "proxyTypeHttp" => {
                let (user, password) = login();
                Kind::Http { user, password }
            }
            "proxyTypeWeb" => Kind::Web { path: field("path"), secret: field("secret") },
            _ => return None,
        },
    })
}

fn failed(event: &Value) -> bool {
    event["@type"] == "error"
}

impl Session {
    pub fn load_proxies(&mut self) {
        self.proxy_seq += 1;
        self.requests.push(json!({"@type":"getProxies",
            "@extra":{"kind":"proxies","seq":self.proxy_seq}}));
    }

    /// The one that is used now.
    pub fn proxy(&self) -> Option<&ProxyEntry> {
        self.proxies.iter().find(|entry| entry.enabled)
    }

    pub fn own_proxies(&self) -> impl DoubleEndedIterator<Item = &ProxyEntry> {
        self.proxies.iter().filter(|entry| entry.source == Source::Own)
    }

    pub fn connected(&self) -> bool {
        matches!(self.connection, "В сети" | "Синхронизация…")
    }

    pub fn has_proxy(&self, proxy: &Proxy) -> bool {
        self.own_proxies().any(|entry| !entry.deleted && entry.proxy == *proxy)
    }

    pub fn add_proxy(&mut self, proxy: &Proxy, source: Source) {
        self.change_proxy(json!({"@type":"addProxy","enable":true,"comment":source.comment(),
            "proxy":write(proxy)}));
    }

    pub fn edit_proxy(&mut self, id: i64, proxy: &Proxy) {
        let Some(entry) = self.proxies.iter().find(|entry| entry.id == id) else {
            return;
        };
        self.change_proxy(json!({"@type":"editProxy","proxy_id":id,"enable":entry.enabled,
            "comment":entry.source.comment(),"proxy":write(proxy)}));
    }

    pub fn use_proxy(&mut self, id: Option<i64>) {
        for entry in &mut self.proxies {
            entry.enabled = Some(entry.id) == id;
        }
        self.change_proxy(match id {
            Some(id) => json!({"@type":"enableProxy","proxy_id":id}),
            None => json!({"@type":"disableProxy"}),
        });
    }

    /// The own proxy that was used last. There can be none.
    pub fn use_last_proxy(&mut self) -> bool {
        let last = self.own_proxies().filter(|entry| !entry.deleted);
        let Some(id) = last.max_by_key(|entry| (entry.used, entry.id)).map(|entry| entry.id) else {
            return false;
        };
        self.use_proxy(Some(id));
        true
    }

    /// Changes to the fastest of the others, if any of them works.
    pub fn next_proxy(&mut self) -> bool {
        let others = self.own_proxies().filter(|entry| !entry.enabled && !entry.deleted);
        let best = others.filter_map(|entry| match entry.ping {
            Ping::Available(ms) => Some((ms, entry.id)),
            _ => None,
        });
        let Some((_, id)) = best.min() else {
            return false;
        };
        self.use_proxy(Some(id));
        true
    }

    pub fn delete_proxy(&mut self, id: i64, deleted: bool) {
        let Some(entry) = self.proxies.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        if entry.deleted == deleted {
            return;
        }
        entry.deleted = deleted;
        entry.enabled = false;
        if deleted {
            self.change_proxy(json!({"@type":"removeProxy","proxy_id":id}));
        } else {
            let proxy = write(&entry.proxy);
            self.proxies.retain(|entry| entry.id != id);
            self.change_proxy(json!({"@type":"addProxy","enable":false,"comment":"","proxy":proxy}));
        }
    }

    pub fn forget_deleted_proxies(&mut self) {
        self.proxies.retain(|entry| !entry.deleted);
    }

    fn change_proxy(&mut self, mut request: Value) {
        request["@extra"] = json!({"kind":"proxy"});
        self.requests.push(request);
    }

    pub(super) fn proxy_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let mut notice = |ru, en| self.account.notice = Some([ru, en]);
        match text(&extra["kind"]) {
            "proxy" => {
                if failed(event) {
                    notice(
                        "Не удалось изменить настройки прокси",
                        "Could not change the proxy settings",
                    );
                }
                self.load_proxies();
            }
            "proxies" if extra["seq"] == self.proxy_seq => {
                if failed(event) {
                    return notice("Не удалось загрузить список прокси", "Could not load the proxies");
                }
                let old = std::mem::take(&mut self.proxies);
                let ping = |id: i64| old.iter().find(|entry| entry.id == id).map(|entry| entry.ping);
                for entry in event["proxies"].as_array().into_iter().flatten() {
                    let Some(proxy) = read(&entry["proxy"]) else {
                        continue;
                    };
                    let id = number(&entry["id"]);
                    let source = Source::read(text(&entry["comment"]));
                    if source == Source::Own {
                        self.requests.push(json!({"@type":"pingProxy","proxy":entry["proxy"],
                            "@extra":{"kind":"ping","seq":self.proxy_seq,"proxy":id}}));
                    }
                    self.proxies.push(ProxyEntry {
                        id,
                        proxy,
                        source,
                        enabled: entry["is_enabled"] == true,
                        deleted: false,
                        ping: ping(id).unwrap_or(Ping::Checking),
                        used: number(&entry["last_used_date"]),
                    });
                }
                self.proxies.extend(old.into_iter().filter(|entry| entry.deleted));
                self.proxies.sort_by_key(|entry| entry.id);
                self.proxies.dedup_by_key(|entry| entry.id);
                self.proxies_known = true;
            }
            "ping" if extra["seq"] == self.proxy_seq => {
                if let Some(entry) = self.proxies.iter_mut().find(|p| extra["proxy"] == p.id) {
                    entry.ping = match event["seconds"].as_f64() {
                        Some(seconds) => Ping::Available((seconds * 1000.).round() as u64),
                        None => Ping::Failed,
                    };
                }
            }
            _ => {}
        }
    }
}

/// The proxy from the settings of Windows, "server:port" or "http=…;https=…".
pub fn system_proxy(setting: &str) -> Option<Proxy> {
    let parts = || setting.split([';', ' ']).map(str::trim).filter(|part| !part.is_empty());
    let of = |name: &str| parts().find_map(|part| part.strip_prefix(name));
    let http = || Kind::Http { user: String::new(), password: String::new() };
    let address = of("https=")
        .or_else(|| of("http="))
        .or_else(|| parts().find(|part| !part.contains('=')))
        .map(|address| (address, http()))
        .or_else(|| {
            let kind = Kind::Socks5 { user: String::new(), password: String::new() };
            Some((of("socks=")?, kind))
        });
    let (address, kind) = address?;
    let address = address.split_once("://").map_or(address, |(_, address)| address);
    let (server, port) = address.trim_end_matches('/').rsplit_once(':').unwrap_or((address, "80"));
    proxy::build(server.trim_matches(['[', ']']), port, kind)
}

#[test]
fn reads_the_system_proxy() {
    let read = |text: &str| system_proxy(text).map(|p| (p.server, p.port));
    assert_eq!(read("127.0.0.1:8080"), Some(("127.0.0.1".into(), 8080)));
    assert_eq!(read("http=a:1;https=b:2"), Some(("b".into(), 2)));
    assert_eq!(read("http://proxy"), Some(("proxy".into(), 80)));
    let socks = system_proxy("socks=c:3").unwrap();
    assert!(matches!(socks.kind, Kind::Socks5 { .. }) && socks.port == 3);
    assert_eq!(read("ftp=x:1"), None);
    assert_eq!(read(""), None);
}

#[test]
fn keeps_deleted_and_hides_service_proxies() {
    let mut session = Session::default();
    let answer = |session: &mut Session, list: Value| {
        session.load_proxies();
        let request = session.take_requests().pop().unwrap();
        session.apply(&json!({"@type":"addedProxies","@extra":request["@extra"],"proxies":list}));
        session.take_requests()
    };
    let entry = |id: i64, comment: &str, on: bool| {
        let proxy = proxy::parse(&format!("socks5://host{id}:1")).unwrap();
        json!({"id":id,"is_enabled":on,"last_used_date":id,"comment":comment,"proxy":write(&proxy)})
    };
    let socket = Source::WebSocket.comment();
    let list = json!([entry(1, "", true), entry(2, "", false), entry(3, socket, false)]);
    assert_eq!(answer(&mut session, list).len(), 2);
    assert_eq!(session.own_proxies().count(), 2);
    assert_eq!(session.proxy().unwrap().address(), "host1:1");
    session.delete_proxy(1, true);
    assert_eq!(session.take_requests()[0]["@type"], "removeProxy");
    answer(&mut session, json!([entry(2, "", false), entry(3, socket, false)]));
    assert_eq!(session.own_proxies().map(|entry| entry.id).collect::<Vec<_>>(), [1, 2]);
    assert!(session.use_last_proxy());
    assert_eq!(session.take_requests()[0]["proxy_id"], 2);
    session.delete_proxy(1, false);
    assert_eq!(session.take_requests()[0]["@type"], "addProxy");
    assert!(session.own_proxies().all(|entry| entry.id != 1));
    let web = proxy::web("site.example/path", "8561944064fc730cbfa4473562d8ec59").unwrap();
    assert_eq!(read(&write(&web)), Some(web));
}
