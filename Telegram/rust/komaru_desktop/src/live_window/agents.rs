//! AI agents that use the window, see `komaru_desktop::mcp`.

use super::popups::{Body, Popup};
use super::settings::{Right, Section, divider, divider_text, gap, plain, skip, subsection};
use super::*;
use gpui::{AnyElement, ClipboardItem};
use komaru_desktop::mcp::{self, Call, Done, GROUPS, Listener, Rules, Step};
use komaru_style as st;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

const LOG: usize = 100;

struct Entry {
    time: i64,
    text: String,
    done: bool,
}

#[derive(Default)]
pub(super) struct Agents {
    listener: Option<Listener>,
    last: u64,
    waiting: HashMap<u64, (Call, Done)>,
    log: std::collections::VecDeque<Entry>,
    /// A window with made up chats.
    pub demo: bool,
}

fn text(value: &Value) -> Vec<Value> {
    vec![json!({"type":"text","text":serde_json::to_string_pretty(value).unwrap_or_default()})]
}

impl LiveWindow {
    fn agent_rules(&self) -> Rules {
        Rules {
            off: self.preferences.agents_off,
            hidden: self.lists.agent_hidden.clone(),
            prompt: self.lists.agent_prompt.clone(),
        }
    }

    /// Follows the settings.
    pub(super) fn sync_agents(&mut self, cx: &mut Context<Self>) {
        if !self.preferences.agents || (self.connection.is_none() && !self.agents.demo) {
            self.agents.listener = None;
            self.agents.waiting.clear();
            return;
        }
        let rules = self.agent_rules();
        if let Some(listener) = &self.agents.listener {
            return listener.set_rules(rules);
        }
        let (calls, asked) = async_channel::bounded(16);
        match Listener::start(rules, calls) {
            Ok(listener) => self.agents.listener = Some(listener),
            Err(_) => {
                self.preferences.agents = false;
                let text = self.preferences.text(
                    "Не удалось открыть доступ для ИИ-агентов",
                    "Could not let AI agents in",
                );
                return self.show_toast(text, cx);
            }
        }
        cx.spawn(async move |view, cx| {
            while let Ok(call) = asked.recv().await {
                if view.update(cx, |v, cx| v.agent_call(call, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn agent_call(&mut self, call: Call, cx: &mut Context<Self>) {
        if !self.preferences.agents {
            let _ = call.reply.send(Err("The user has stopped agents".into()));
            return;
        }
        let step = mcp::plan(&call.name, &call.arguments, &self.session, &self.agent_rules());
        self.agent_step(call, step, cx);
    }

    fn agent_step(&mut self, call: Call, step: Result<Step, String>, cx: &mut Context<Self>) {
        let result = match step {
            Ok(Step::Ask(request, done)) => {
                self.agents.last += 1;
                let number = self.agents.last;
                self.session.request(request, number);
                self.agents.waiting.insert(number, (call, done));
                self.flush_requests(cx);
                return;
            }
            Ok(Step::Now(value)) => Ok(text(&value)),
            Ok(Step::Window(what, chat)) => self.agent_window(what, chat, cx),
            Err(error) => Err(error),
        };
        let chat = call.arguments["chat"].as_i64().or(call.arguments["to"].as_i64());
        let title = chat.and_then(|id| self.session.dialogs.get(&id)).map(|chat| chat.title.as_str());
        let kind = call.arguments["request"]["@type"].as_str();
        let about = [Some(call.name.as_str()), kind, title].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        self.agents.log.push_front(Entry { time: visuals::unix_now(), text: about, done: result.is_ok() });
        self.agents.log.truncate(LOG);
        let _ = call.reply.send(result);
        cx.notify();
    }

    /// Answers of Telegram that agents wait for.
    pub(super) fn sync_agent_answers(&mut self, cx: &mut Context<Self>) {
        for (number, event) in std::mem::take(&mut self.session.agent_answers) {
            if let Some((call, done)) = self.agents.waiting.remove(&number) {
                let step = mcp::answer(done, event, &self.session, &self.agent_rules());
                self.agent_step(call, step, cx);
            }
        }
    }

    fn agent_window(&mut self, what: &str, chat: i64, cx: &mut Context<Self>) -> Result<Vec<Value>, String> {
        let open = self.session.history.chat;
        let rules = self.agent_rules();
        let secret = open == 777_000 || rules.hidden.contains(&open);
        match what {
            "open_chat" => {
                self.select(chat, cx);
                Ok(text(&json!({"done":true})))
            }
            "state" => Ok(text(&json!({
                "chat":if open == 0 || secret { Value::Null } else { json!(open) },
                "archive":self.session.archived,"settings":self.settings,"search":self.search_mode,
                "connected":self.session.connected(),
            }))),
            _ if secret || self.settings || self.popup.is_some() || self.proxies.open || !rules.hidden.is_empty() => {
                Err("Something private is on the screen, a picture can not be taken now".into())
            }
            _ => {
                let picture = self.handle.and_then(capture).ok_or("Could not take the picture")?;
                use base64::{Engine, engine::general_purpose::STANDARD};
                Ok(vec![json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(picture)})])
            }
        }
    }

    pub(super) fn agents_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let on = p.agents;
        let mut rows = vec![
            skip().into_any_element(),
            plain("agents-on", p.text("Доступ для ИИ-агентов", "Let AI agents in"), Right::Toggle(on))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.preferences.agents = !on;
                    v.sync_agents(cx);
                    v.save_preferences(cx);
                }))
                .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Claude Code, Codex и другие агенты смогут работать в клиенте за тебя. В чужих сообщениях бывают ловушки для ИИ, поэтому лишнее лучше выключить. Коды входа, пароль, сеансы и платежи агенты не увидят.",
                "Claude Code, Codex and other programs with MCP can use this client in your name. Messages of other people can try to trick an agent, so turn off what it does not need. Codes for signing in, the password, sessions and payments are never available.",
            ))
            .into_any_element(),
        ];
        if on {
            rows.push(skip().into_any_element());
            rows.push(
                plain(
                    "agents-command",
                    p.text("Скопировать команду для агента", "Copy the command for an agent"),
                    Right::Text("--mcp".into()),
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Ok(path) = std::env::current_exe() {
                        let command = format!("\"{}\" --mcp", path.display());
                        cx.write_to_clipboard(ClipboardItem::new_string(command));
                        let text = v.preferences.text("Команда скопирована", "The command is copied");
                        v.show_toast(text, cx);
                    }
                }))
                .into_any_element(),
            );
        }
        rows.extend([
            skip().into_any_element(),
            subsection(p.text("Что можно агенту", "What an agent can do")).into_any_element(),
        ]);
        const IDS: [&str; 5] = ["agent-read", "agent-send", "agent-edit", "agent-window", "agent-code"];
        for (i, [ru, en]) in GROUPS.into_iter().enumerate() {
            let allowed = p.agents_off & (1 << i) == 0;
            rows.push(
                plain(IDS[i], p.text(ru, en), Right::Toggle(allowed))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.preferences.agents_off ^= 1 << i;
                        v.sync_agents(cx);
                        v.save_preferences(cx);
                    }))
                    .into_any_element(),
            );
        }
        let hidden = self.lists.agent_hidden.len();
        let prompt = !self.lists.agent_prompt.is_empty();
        rows.extend([
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            plain(
                "agents-prompt",
                p.text("Промт для агента", "The prompt for an agent"),
                Right::Text(if prompt { p.text("задан", "set") } else { p.text("нет", "none") }.into()),
            )
            .on_click(cx.listener(|v, _, _, cx| v.edit_agent_prompt(cx)))
            .into_any_element(),
            plain(
                "agents-hidden",
                p.text("Скрытые от агентов чаты", "Chats that agents do not see"),
                Right::Text(hidden.to_string().into()),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let title = v.preferences.text("Скрыть от агентов", "Hide from agents");
                let chosen = v.lists.agent_hidden.clone();
                v.choose_chats(
                    title,
                    chosen,
                    false,
                    |v, chosen, cx| {
                        v.lists.agent_hidden = chosen;
                        v.save_lists(cx);
                        v.sync_agents(cx);
                    },
                    cx,
                );
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Агент прочитает это при подключении. Например, как к тебе обращаться и чего не делать.",
                "An agent gets the prompt when it connects. For example, how to call you and what not to do.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Последние действия", "Last actions")).into_any_element(),
        ]);
        if self.agents.log.is_empty() {
            let label = st::settingsButtonNoIcon.padding.left;
            rows.push(
                div()
                    .px(px(label))
                    .py_2()
                    .text_color(original::color(st::windowSubTextFg))
                    .child(p.text("Пока ничего не было", "Nothing yet"))
                    .into_any_element(),
            );
        }
        for entry in self.agents.log.iter().take(30) {
            let fg = if entry.done { st::windowFg } else { st::boxTextFgError };
            rows.push(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_2()
                    .px(px(st::settingsButtonNoIcon.padding.left))
                    .py_1()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(original::color(st::windowSubTextFg))
                            .child(visuals::time(entry.time)),
                    )
                    .child(div().min_w_0().truncate().text_color(original::color(fg)).child(entry.text.clone()))
                    .into_any_element(),
            );
        }
        rows.push(gap(12.));
        rows
    }

    fn edit_agent_prompt(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let popup = Popup {
            title: p.text("Промт для агента", "The prompt for an agent").into(),
            body: Body::Form {
                labels: vec![p.text("Что агенту нужно знать", "What an agent has to know").into()],
                values: vec![self.lists.agent_prompt.clone()],
                active: 0,
                secret: false,
            },
            ok: Some((
                p.text("Сохранить", "Save").into(),
                Rc::new(|v, answer, cx| {
                    v.lists.agent_prompt = answer.values.into_iter().next().unwrap_or_default();
                    v.save_lists(cx);
                    v.sync_agents(cx);
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    /// The whole way of a call, without Telegram.
    #[cfg(debug_assertions)]
    pub(super) fn check_agents(&mut self, cx: &mut Context<Self>) {
        let mut ask = |v: &mut Self, name: &str, arguments: Value| {
            let (reply, answer) = std::sync::mpsc::channel();
            v.agent_call(Call { name: name.into(), arguments, reply }, cx);
            answer
        };
        assert!(ask(self, "chats", json!({})).recv().unwrap().is_err());
        self.preferences.agents = true;
        let chats = ask(self, "chats", json!({})).recv().unwrap().unwrap();
        assert!(chats[0]["text"].as_str().unwrap().contains("Тестовый чат"));
        self.session.take_requests();
        let sent = ask(self, "send", json!({"chat":45,"text":"Привет"}));
        assert!(sent.try_recv().is_err() && self.agents.waiting.len() == 1);
        let number = self.agents.last;
        self.session.agent_answers.push((number, json!({"@type":"message","id":7,"chat_id":45,
            "content":{"@type":"messageText","text":{"text":"Привет"}}})));
        self.sync_agent_answers(cx);
        assert!(sent.recv().unwrap().unwrap()[0]["text"].as_str().unwrap().contains("Привет"));
        self.preferences.agents_off = 1 << 1;
        let (reply, answer) = std::sync::mpsc::channel();
        let call = Call { name: "send".into(), arguments: json!({"chat":45,"text":"Привет"}), reply };
        self.agent_call(call, cx);
        assert!(answer.recv().unwrap().is_err());
        assert_eq!(self.agents.log.len(), 3);
        self.preferences.agents_off = 0;
        self.preferences.agents = false;
        let _ = Section::Agents;
    }
}

/// The window as it is, also when something is over it.
fn capture(window: isize) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let window = HWND(window as *mut _);
    unsafe {
        let mut rect = RECT::default();
        GetClientRect(window, &mut rect).ok()?;
        let (width, height) = (rect.right, rect.bottom);
        if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
            return None;
        }
        let screen = GetDC(Some(window));
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(memory, bitmap.into());
        // 2 is for windows that are drawn by the video card.
        let printed = PrintWindow(window, memory, PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | 2)).as_bool();
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        SelectObject(memory, old);
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(Some(window), screen);
        if !printed || lines == 0 {
            return None;
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let picture = image::RgbaImage::from_raw(width as u32, height as u32, pixels)?;
        let mut result = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut result, image::ImageFormat::Png).ok()?;
        Some(result.into_inner())
    }
}
