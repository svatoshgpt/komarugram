//! Gifts of the own profile, by `info/peer_gifts/info_peer_gifts_widget.cpp`.

use super::mine::Backdrop;
use super::*;

const PAGE: i64 = 60;

/// A name of a part of a collectible and how many of a thousand have it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trait {
    pub name: String,
    pub rarity: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unique {
    pub title: String,
    pub number: i64,
    pub owner: Option<Peer>,
    pub host: Option<Peer>,
    pub owner_name: String,
    pub owner_address: String,
    pub gift_address: String,
    pub value: i64,
    pub currency: String,
    pub backdrop: Backdrop,
    /// The model, the backdrop and the symbol.
    pub traits: [Trait; 3],
    pub symbol: Option<i64>,
    pub issued: i64,
    pub on_sale: bool,
}

impl Unique {
    pub fn explorer_address(&self) -> Option<&str> {
        [&self.gift_address, &self.owner_address].into_iter().find(|s| !s.is_empty()).map(String::as_str)
    }
}

#[derive(Clone)]
pub struct Gift {
    pub id: String,
    pub from: Option<Peer>,
    pub message: Option<Arc<Row>>,
    pub original: Option<OriginalGift>,
    pub saved: bool,
    pub pinned: bool,
    /// Others do not know who has sent it.
    pub private: bool,
    pub upgradable: bool,
    pub date: i64,
    pub sticker: Option<Media>,
    pub stars: i64,
    /// Zero when there is no limit.
    pub total: i64,
    pub left: i64,
    pub unique: Option<Unique>,
}

#[derive(Clone)]
pub struct OriginalGift {
    pub from: Option<Peer>,
    pub to: Peer,
    pub date: i64,
    pub message: Option<Arc<Row>>,
}

/// What is not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GiftFilter {
    pub by_price: bool,
    pub unlimited: bool,
    pub limited: bool,
    pub upgradable: bool,
    pub unique: bool,
    pub saved: bool,
    pub hidden: bool,
}

impl GiftFilter {
    pub fn skips(self) -> bool {
        Self { by_price: true, ..self } != Self { by_price: true, ..Self::default() }
    }

    /// Turns one of the kinds, something has to be left.
    pub fn turn(&mut self, kind: usize) {
        let own = match kind {
            0 => &mut self.unlimited,
            1 => &mut self.limited,
            2 => &mut self.upgradable,
            3 => &mut self.unique,
            4 => &mut self.saved,
            _ => &mut self.hidden,
        };
        *own = !*own;
        if kind == 0 {
            if self.unlimited && self.limited && self.unique {
                self.limited = false;
            }
        } else if self.unlimited && self.limited && self.upgradable && self.unique {
            self.unlimited = false;
        }
        if self.saved && self.hidden {
            if kind == 4 { self.hidden = false } else { self.saved = false }
        }
    }

    pub fn shown(self) -> [bool; 6] {
        [self.unlimited, self.limited, self.upgradable, self.unique, self.saved, self.hidden].map(|skipped| !skipped)
    }
}

#[derive(Default)]
pub struct Gifts {
    pub open: bool,
    /// A chat of somebody else.
    pub other: Option<i64>,
    pub filter: GiftFilter,
    pub collections: Vec<(i64, String, Option<Media>)>,
    /// Zero is for all of them.
    pub collection: i64,
    pub list: Vec<Gift>,
    pub total: i64,
    pub loading: bool,
    pub known: bool,
    pub end: bool,
    offset: String,
    seq: u64,
    collections_seq: u64,
}

fn rarity(part: &Value) -> Option<i64> {
    [&part["rarity_per_mille"], &part["rarity"]["per_mille"]].into_iter().find_map(Value::as_i64).filter(|own| *own > 0)
}

fn comment(words: &Value) -> Option<Arc<Row>> {
    (!text(&words["text"]).is_empty()).then(|| {
        Arc::new(Row::new(&json!({"id":-2,"content":{"@type":"messageText","text":words}})))
    })
}

impl Gift {
    pub fn visible_sender(&self) -> Option<Peer> {
        self.from.filter(|_| !self.private)
    }

    fn parse(data: &Value) -> Option<(Self, Option<(i64, CustomEmoji)>)> {
        let kind = &data["gift"];
        let gift = &kind["gift"];
        let mut emoji = None;
        let (sticker, unique) = if kind["@type"] == "sentGiftUpgraded" {
            let part = |name: &str| Trait { name: text(&gift[name]["name"]).to_owned(), rarity: rarity(&gift[name]) };
            let colors = &gift["backdrop"]["colors"];
            let color = |name: &str| colors[name].as_u64().map(|color| color as u32);
            let symbol = &gift["symbol"]["sticker"];
            let id = text(&symbol["full_type"]["custom_emoji_id"]).parse().ok().or_else(|| text(&symbol["id"]).parse().ok());
            if let (Some(id), Some(file)) = (id, Media::parse(symbol).and_then(|media| media.thumb)) {
                emoji = Some((id, CustomEmoji { file, animation: None, repaint: true }));
            }
            let unique = Unique {
                title: text(&gift["title"]).to_owned(),
                number: number(&gift["number"]),
                owner: Peer::sender(&gift["owner_id"]),
                host: Peer::sender(&gift["host_id"]),
                owner_name: text(&gift["owner_name"]).to_owned(),
                owner_address: text(&gift["owner_address"]).to_owned(),
                gift_address: text(&gift["gift_address"]).to_owned(),
                value: gift["value_amount"].as_str().and_then(|v| v.parse().ok()).unwrap_or_else(|| number(&gift["value_amount"])),
                currency: text(&gift["value_currency"]).to_owned(),
                backdrop: Backdrop {
                    edge: color("edge_color").unwrap_or(0),
                    center: color("center_color"),
                    text: color("text_color"),
                    pattern: color("symbol_color"),
                },
                traits: [part("model"), part("backdrop"), part("symbol")],
                symbol: id,
                issued: number(&gift["total_upgraded_count"]),
                on_sale: gift["resale_parameters"].is_object(),
            };
            (&gift["model"]["sticker"], Some(unique))
        } else {
            (&gift["sticker"], None)
        };
        let limits = &gift["overall_limits"];
        let original = &gift["original_details"];
        let from = Peer::sender(&data["sender_id"]);
        let result = Self {
            id: text(&data["received_gift_id"]).to_owned(),
            from,
            message: comment(&data["text"]),
            original: Peer::sender(&original["receiver_id"]).map(|to| OriginalGift {
                from: Peer::sender(&original["sender_id"]),
                to,
                date: number(&original["date"]),
                message: comment(&original["text"]),
            }),
            saved: data["is_saved"] == true,
            pinned: data["is_pinned"] == true,
            private: data["is_private"] == true || from.is_none(),
            upgradable: data["can_be_upgraded"] == true,
            date: number(&data["date"]),
            sticker: Media::parse(sticker),
            stars: number(&gift["star_count"]),
            total: if unique.is_some() { number(&gift["max_upgraded_count"]) } else { number(&limits["total_count"]) },
            left: number(&limits["remaining_count"]),
            unique,
        };
        (!result.id.is_empty()).then_some((result, emoji))
    }
}

impl Session {
    fn gifts_owner(&self) -> Value {
        let chat = self.gifts.other.map(|chat| (chat, self.dialogs.get(&chat)));
        match chat {
            None => json!({"@type":"messageSenderUser","user_id":self.my_id}),
            Some((_, Some(dialog))) if dialog.private => json!({"@type":"messageSenderUser","user_id":dialog.peer_id}),
            Some((chat, _)) => json!({"@type":"messageSenderChat","chat_id":chat}),
        }
    }

    pub fn open_gifts(&mut self) {
        self.open_gifts_of(None);
    }

    pub(super) fn close_other_gifts(&mut self) {
        if self.gifts.other.is_some() {
            self.close_gifts();
        }
    }

    pub fn open_gifts_of(&mut self, other: Option<i64>) {
        let seq = self.gifts.seq;
        self.gifts = Gifts { open: true, other, seq, ..Default::default() };
        self.reload_gifts();
        self.gifts.collections_seq = self.gifts.seq;
        let owner = self.gifts_owner();
        self.requests.push(json!({"@type":"getGiftCollections","owner_id":owner,
            "@extra":{"kind":"gifts_list","part":"collections","seq":self.gifts.seq}}));
    }

    pub fn close_gifts(&mut self) {
        self.gifts.open = false;
        self.gifts.other = None;
        self.gifts.seq += 1;
    }

    pub fn filter_gifts(&mut self, filter: GiftFilter, collection: i64) {
        self.gifts.filter = filter;
        self.gifts.collection = collection;
        self.reload_gifts();
    }

    fn reload_gifts(&mut self) {
        let gifts = &mut self.gifts;
        gifts.seq += 1;
        gifts.list.clear();
        gifts.offset.clear();
        (gifts.loading, gifts.known, gifts.end) = (false, false, false);
        self.more_gifts();
    }

    pub fn more_gifts(&mut self) {
        let owner = self.gifts_owner();
        let gifts = &mut self.gifts;
        if !gifts.open || gifts.loading || gifts.end {
            return;
        }
        gifts.loading = true;
        let skip = gifts.filter;
        self.requests.push(json!({"@type":"getReceivedGifts",
            "owner_id":owner,"collection_id":gifts.collection,
            "exclude_unlimited":skip.unlimited,"exclude_non_upgradable":skip.limited,"exclude_upgradable":skip.upgradable,
            "exclude_upgraded":skip.unique,"exclude_saved":skip.saved,"exclude_unsaved":skip.hidden,
            "sort_by_price":skip.by_price,"offset":gifts.offset,"limit":PAGE,
            "@extra":{"kind":"gifts_list","part":"list","seq":gifts.seq}}));
    }

    /// Shows a gift in the profile or hides it.
    pub fn show_gift(&mut self, id: &str, shown: bool) {
        if let Some(gift) = self.gifts.list.iter_mut().find(|gift| gift.id == id) {
            gift.saved = shown;
            self.requests.push(json!({"@type":"toggleGiftIsSaved","received_gift_id":id,"is_saved":shown,
                "@extra":{"kind":"gifts_list","part":"shown","id":id,"shown":shown}}));
        }
    }

    pub(super) fn gifts_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let error = event["@type"] == "error";
        if extra["part"] == "shown" {
            let shown = extra["shown"] == true;
            if error && let Some(gift) = self.gifts.list.iter_mut().find(|gift| extra["id"] == gift.id.as_str()) {
                gift.saved = !shown;
            }
            self.account.notice = Some(match (error, shown) {
                (true, _) => ["Не получилось, попробуйте позже.", "Could not do it, try later."],
                (_, true) => ["Подарок теперь виден в профиле.", "The gift is now shown on your profile page."],
                _ => ["Подарок скрыт из профиля.", "The gift is now hidden from your profile page."],
            });
            return;
        }
        let gifts = &mut self.gifts;
        if extra["part"] == "collections" && gifts.open && extra["seq"] == gifts.collections_seq && !error {
            let list = event["collections"].as_array().into_iter().flatten();
            gifts.collections = list.map(|own| {
                (number(&own["id"]), text(&own["name"]).to_owned(), Media::parse(&own["icon"]))
            }).collect();
        }
        if extra["part"] != "list" || extra["seq"] != gifts.seq {
            return;
        }
        gifts.loading = false;
        gifts.known = true;
        if error {
            gifts.end = true;
            return;
        }
        for data in event["gifts"].as_array().into_iter().flatten() {
            let Some((gift, emoji)) = Gift::parse(data) else { continue };
            if gifts.list.iter().any(|old| old.id == gift.id) {
                continue;
            }
            gifts.list.push(gift);
            if let Some((id, emoji)) = emoji {
                self.custom.insert(id, Some(emoji));
            }
        }
        gifts.offset = text(&event["next_offset"]).to_owned();
        gifts.end = gifts.offset.is_empty();
        gifts.total = number(&event["total_count"]).max(gifts.list.len() as i64);
    }
}

#[test]
fn gift_owner_and_host_are_distinct() {
    let mut gift = json!({"received_gift_id":"n","gift":{"@type":"sentGiftUpgraded","gift":{
        "owner_id":{"@type":"messageSenderUser","user_id":23},
        "original_details":{"sender_id":{"user_id":3},"receiver_id":{"chat_id":-9},"date":7,"text":{"text":"Удачи!"}}
    }}});
    let (parsed, _) = Gift::parse(&gift).unwrap();
    let own = parsed.unique.unwrap();
    assert_eq!(own.owner, Some(Peer::User(23)));
    assert_eq!(own.explorer_address(), None);
    let details = parsed.original.unwrap();
    assert_eq!((details.from, details.to, details.date), (Some(Peer::User(3)), Peer::Chat(-9), 7));
    assert_eq!(details.message.unwrap().body, "Удачи!");

    let data = &mut gift["gift"]["gift"];
    data["owner_id"] = Value::Null;
    data["owner_address"] = json!("example.ton");
    data["host_id"] = json!({"@type":"messageSenderChat","chat_id":-4});
    let own = Gift::parse(&gift).unwrap().0.unique.unwrap();
    assert_eq!((own.owner, own.host), (None, Some(Peer::Chat(-4))));
    assert_eq!(own.explorer_address(), Some("example.ton"));
    gift["gift"]["gift"]["gift_address"] = json!("collectible");
    gift["gift"]["gift"]["owner_name"] = json!("Кошелёк");
    let own = Gift::parse(&gift).unwrap().0.unique.unwrap();
    assert_eq!(own.owner_name, "Кошелёк");
    assert_eq!(own.explorer_address(), Some("collectible"));
}

#[test]
fn private_gift_keeps_the_comment_but_hides_the_sender_on_the_tile() {
    let mut data = usual_gift();
    let gift = Gift::parse(&data).unwrap().0;
    assert!(gift.private && gift.visible_sender().is_none() && gift.message.is_none());
    data["sender_id"] = json!({"user_id":12});
    data["is_private"] = json!(true);
    data["text"] = json!({"text":"🎁 Вам","entities":[{"offset":3,"length":3,"type":{"@type":"textEntityTypeBold"}}]});
    let gift = Gift::parse(&data).unwrap().0;
    assert_eq!(gift.visible_sender(), None);
    let row = gift.message.unwrap();
    assert_eq!(row.body, "🎁 Вам");
    assert_eq!(row.marks, vec![(5..11, Mark::Bold)]);
    data["is_private"] = json!(false);
    assert_eq!(Gift::parse(&data).unwrap().0.visible_sender(), Some(Peer::User(12)));
}

#[test]
fn gift_collection_icon_belongs_to_the_requested_profile() {
    let mut s = Session { my_id: 7, ..Default::default() };
    s.open_gifts();
    let extra = s.take_requests().into_iter().find(|r| r["@type"] == "getGiftCollections").unwrap()["@extra"].clone();
    let reply = json!({"@type":"giftCollections","@extra":extra,"collections":[{"id":1,"name":"Зима",
        "icon":{"@type":"sticker","format":{"@type":"stickerFormatWebp"},"sticker":{"id":98,"size":1000}}}]});
    s.filter_gifts(GiftFilter::default(), 0);
    s.apply(&reply);
    assert_eq!(s.gifts.collections[0].2.as_ref().unwrap().thumb, Some(98));
    s.open_gifts_of(Some(-1));
    s.apply(&reply);
    assert!(s.gifts.collections.is_empty());
}

#[test]
fn gifts_are_loaded_by_parts() {
    let sticker = json!({"@type":"sticker","format":{"@type":"stickerFormatTgs"},"sticker":{"id":3,"size":9},
        "thumbnail":{"format":{"@type":"thumbnailFormatWebp"},"file":{"id":4,"size":9}},
        "full_type":{"@type":"stickerFullTypeCustomEmoji","custom_emoji_id":"12","needs_repainting":true}});
    let usual = json!({"received_gift_id":"a","sender_id":{"user_id":5},"is_saved":true,"date":7,"text":{"text":"Держи"},
        "gift":{"@type":"sentGiftRegular","gift":{"sticker":sticker,"star_count":50,
            "overall_limits":{"total_count":1000,"remaining_count":0}}}});
    let unique = json!({"received_gift_id":"b","is_private":true,"gift":{"@type":"sentGiftUpgraded","gift":{"title":"Кот","number":77,
        "max_upgraded_count":5000,"model":{"name":"Рыжий","sticker":sticker,"rarity_per_mille":5},"symbol":{"name":"Лапка","sticker":sticker,
            "rarity":{"@type":"upgradedGiftAttributeRarityPerMille","per_mille":10}},
        "backdrop":{"name":"Море","colors":{"center_color":1,"edge_color":2,"symbol_color":3,"text_color":4}}}}});
    let mut s = Session { stage: Stage::Ready, my_id: 7, ..Default::default() };
    s.open_gifts();
    let ask = |s: &mut Session| s.take_requests().into_iter().find(|r| r["@type"] == "getReceivedGifts");
    let first = ask(&mut s).unwrap();
    s.apply(&json!({"@type":"receivedGifts","@extra":first["@extra"],"total_count":2,"gifts":[usual],"next_offset":"x"}));
    s.more_gifts();
    let next = ask(&mut s).unwrap();
    assert_eq!(next["offset"], "x");
    s.apply(&json!({"@type":"receivedGifts","@extra":next["@extra"],"total_count":2,"gifts":[usual, unique],"next_offset":""}));
    assert!(s.gifts.list.len() == 2 && s.gifts.end);
    let [usual, unique] = &s.gifts.list[..] else { panic!() };
    assert_eq!((usual.from, usual.total, usual.left, usual.message.is_some()), (Some(Peer::User(5)), 1000, 0, true));
    let own = unique.unique.as_ref().unwrap();
    assert_eq!((own.number, own.symbol, own.traits[2].rarity, own.backdrop.pattern), (77, Some(12), Some(10), Some(3)));
    assert_eq!(s.custom[&12].unwrap().file, 4);
    s.show_gift("a", false);
    let request = s.take_requests().pop().unwrap();
    assert!(!s.gifts.list[0].saved);
    s.apply(&json!({"@type":"error","code":400,"@extra":request["@extra"]}));
    assert!(s.gifts.list[0].saved && s.account.notice.is_some());
    // Something always stays on.
    let mut filter = GiftFilter::default();
    filter.turn(4);
    filter.turn(5);
    assert!(!filter.saved && filter.hidden && filter.skips());
    for kind in [0, 1, 3] {
        filter.turn(kind);
    }
    assert!(filter.shown()[..4].contains(&true));
    s.filter_gifts(filter, 0);
    let request = ask(&mut s).unwrap();
    assert!(request["exclude_unsaved"] == true && s.gifts.list.is_empty());
    // An old answer is not for the new list.
    s.apply(&json!({"@type":"receivedGifts","@extra":next["@extra"],"gifts":[usual_gift()],"next_offset":""}));
    assert!(s.gifts.list.is_empty());
}

#[cfg(test)]
fn usual_gift() -> Value {
    json!({"received_gift_id":"c","gift":{"@type":"sentGiftRegular","gift":{"star_count":1}}})
}
