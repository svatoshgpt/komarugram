use super::*;

#[derive(Default)]
pub struct Dialog {
    pub title: String,
    pub peer_id: Option<i64>,
    pub unread: u64,
    pub preview: String,
    pub(super) last_id: i64,
    order: [i64; 2],
}

impl Dialog {
    fn position(&mut self, position: &Value) {
        let index = match text(&position["list"]["@type"]) {
            "chatListMain" => 0,
            "chatListArchive" => 1,
            _ => return,
        };
        let order = &position["order"];
        self.order[index] = order
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| number(order));
    }

    fn positions(&mut self, positions: &Value) {
        self.order = [0; 2];
        for position in positions.as_array().into_iter().flatten() {
            self.position(position);
        }
    }

    fn last(&mut self, message: &Value) {
        self.last_id = number(&message["id"]);
        self.preview = history::preview(&message["content"]);
    }
}

impl Session {
    pub fn search(&mut self, query: &str) {
        self.search_sequence += 1;
        self.reorder = true;
        self.error = None;
        let query = query.trim();
        self.searching = self.stage == Stage::Ready && !query.is_empty();
        self.search_results = self.searching.then(Vec::new);
        if self.searching {
            self.requests.push(
                json!({"@type":"searchChatsOnServer","query":query,"limit":60,
                "@extra":{"kind":"search","seq":self.search_sequence}}),
            );
        }
    }

    pub fn load_more(&mut self) {
        let page = &mut self.pages[self.archived as usize];
        if self.stage != Stage::Ready || page.loading || page.end {
            return;
        }
        page.loading = true;
        let list = if self.archived {
            "chatListArchive"
        } else {
            "chatListMain"
        };
        self.requests.push(
            json!({"@type":"loadChats","chat_list":{"@type":list},"limit":60,
            "@extra":{"kind":"chats","page":self.archived as usize}}),
        );
    }

    pub fn more_available(&self) -> bool {
        let page = &self.pages[self.archived as usize];
        !page.end && !page.loading
    }

    pub fn switch_list(&mut self) {
        self.archived = !self.archived;
        self.reorder = true;
        self.error = None;
        if !self
            .dialogs
            .values()
            .any(|d| d.order[self.archived as usize] > 0)
        {
            self.load_more();
        }
    }

    pub fn select(&mut self, id: i64) {
        if self.stage != Stage::Ready || !self.dialogs.contains_key(&id) || self.history.chat == id
        {
            return;
        }
        if self.history.chat != 0 {
            self.requests
                .push(json!({"@type":"closeChat","chat_id":self.history.chat}));
        }
        self.history = History::new(id, self.history.generation + 1);
        self.error = None;
        self.requests.push(json!({"@type":"openChat","chat_id":id,"@extra":{"kind":"open","generation":self.history.generation}}));
        self.older();
    }

    pub fn older(&mut self) {
        if let Some(request) = self.history.load(false) {
            self.requests.push(request);
        }
    }

    pub fn newer(&mut self) {
        if let Some(request) = self.history.load(true) {
            self.requests.push(request);
        }
    }

    pub fn latest(&mut self) {
        if self.history.chat != 0 {
            self.history = History::new(self.history.chat, self.history.generation + 1);
            self.older();
        }
    }

    pub fn take_requests(&mut self) -> Vec<Value> {
        if self.reorder {
            let list = self.archived as usize;
            self.order.clear();
            if let Some(results) = &self.search_results {
                self.order
                    .extend(results.iter().filter(|id| self.dialogs.contains_key(id)));
            } else {
                self.order.extend(
                    self.dialogs
                        .iter()
                        .filter(|(_, d)| d.order[list] > 0)
                        .map(|(&id, _)| id),
                );
                self.order.sort_unstable_by_key(|&id| {
                    std::cmp::Reverse((self.dialogs[&id].order[list], id))
                });
            }
            self.reorder = false;
        }
        std::mem::take(&mut self.requests)
    }

    pub(super) fn update_dialog(&mut self, kind: &str, event: &Value) -> bool {
        if kind == "updateNewChat" {
            let chat = &event["chat"];
            let kind = &chat["type"];
            let mut d = Dialog {
                title: text(&chat["title"]).to_owned(),
                peer_id: kind["user_id"]
                    .as_i64()
                    .or_else(|| kind["supergroup_id"].as_i64())
                    .or_else(|| kind["basic_group_id"].as_i64()),
                unread: chat["unread_count"].as_u64().unwrap_or_default(),
                ..Default::default()
            };
            d.positions(&chat["positions"]);
            d.last(&chat["last_message"]);
            self.dialogs.insert(number(&chat["id"]), d);
            self.reorder = true;
            return true;
        }
        let Some(d) = self.dialogs.get_mut(&number(&event["chat_id"])) else {
            return false;
        };
        match kind {
            "updateChatTitle" => d.title = text(&event["title"]).to_owned(),
            "updateChatReadInbox" => d.unread = event["unread_count"].as_u64().unwrap_or_default(),
            "updateChatPosition" => {
                d.position(&event["position"]);
                self.reorder = true;
            }
            "updateChatLastMessage" | "updateChatDraftMessage" => {
                if kind == "updateChatLastMessage" {
                    d.last(&event["last_message"]);
                }
                d.positions(&event["positions"]);
                self.reorder = true;
            }
            _ => return false,
        }
        true
    }
}
