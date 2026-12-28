//! Polls, by `data/data_poll.cpp`.

use super::*;

/// Why the user can not vote, by `PollData::VoteRestriction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is not the time yet, or it is over.
    Later,
    Members,
    Countries,
    Other,
}

pub struct PollOption {
    /// The place among the options as they were sent, the server knows it by that.
    pub place: i64,
    pub words: Arc<Row>,
    pub votes: i64,
    pub recent: Vec<Peer>,
    pub chosen: bool,
    pub correct: bool,
    /// The answer was not received yet.
    pub sending: bool,
    pub picture: Option<Media>,
}

pub struct Poll {
    pub id: i64,
    pub question: Arc<Row>,
    pub about: Option<Arc<Row>>,
    pub picture: Option<Media>,
    pub options: Vec<PollOption>,
    pub total: i64,
    pub recent: Vec<Peer>,
    pub anonymous: bool,
    pub multiple: bool,
    pub quiz: bool,
    pub closed: bool,
    pub explanation: Option<Arc<Row>>,
    pub closes: i64,
    /// Votes are shown to this user.
    pub open: bool,
    /// It is known who has voted.
    pub named: bool,
    pub revoting: bool,
    pub refusal: Option<Refusal>,
}

/// Who has chosen one option.
#[derive(Default)]
pub struct Voters {
    pub place: i64,
    pub list: Vec<Peer>,
    pub total: i64,
    pub loading: bool,
}

#[derive(Default)]
pub struct PollVoters {
    pub message: i64,
    pub options: Vec<Voters>,
    seq: u64,
}

const VOTERS: i64 = 15;

fn words(formatted: &Value, bold: bool) -> Arc<Row> {
    let mut row = Row::new(&json!({"id":-3,"content":{"@type":"messageText","text":formatted}}));
    if bold && !row.body.is_empty() {
        let all = 0..row.body.len();
        row.content.marks.push((all, Mark::Bold));
    }
    Arc::new(row)
}

fn some_words(formatted: &Value) -> Option<Arc<Row>> {
    Some(words(formatted, false)).filter(|row| !row.body.is_empty())
}

fn peers(list: &Value) -> Vec<Peer> {
    list.as_array().into_iter().flatten().filter_map(Peer::sender).collect()
}

/// Parts of polls are named like messages with the same.
fn picture(media: &Value) -> Option<Media> {
    let kind = text(&media["@type"]).strip_prefix("pollMedia")?;
    let mut content = media.clone();
    content["@type"] = json!(format!("message{kind}"));
    Media::parse(&content).filter(|media| matches!(media.kind, Kind::Photo | Kind::Video | Kind::Animation | Kind::Sticker))
}

impl Poll {
    pub(super) fn parse(content: &Value) -> Option<Self> {
        if content["@type"] != "messagePoll" {
            return None;
        }
        let mut result = Self::read(&content["poll"])?;
        result.about = some_words(&content["description"]);
        result.picture = picture(&content["media"]);
        Some(result)
    }

    fn read(poll: &Value) -> Option<Self> {
        let kind = &poll["type"];
        let quiz = kind["@type"] == "pollTypeQuiz";
        let mut correct: Vec<i64> = kind["correct_option_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        correct.extend(kind["correct_option_id"].as_i64().filter(|place| *place >= 0));
        let mut options: Vec<_> = poll["options"].as_array()?.iter().zip(0..).map(|(option, place)| {
            let chosen = option["is_chosen"] == true;
            PollOption {
                place,
                words: words(&option["text"], false),
                votes: number(&option["voter_count"]).max(0),
                recent: peers(&option["recent_voter_ids"]),
                chosen,
                correct: if quiz { correct.contains(&place) } else { chosen },
                sending: option["is_being_chosen"] == true,
                picture: picture(&option["media"]),
            }
        }).collect();
        // Everybody can have an own order of them.
        let order: Vec<i64> = poll["option_order"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let place = |option: &PollOption| order.iter().position(|own| *own == option.place).unwrap_or(usize::MAX);
        options.sort_by_key(place);
        let closed = poll["is_closed"] == true;
        let refusal = match text(&poll["vote_restriction_reason"]["@type"]) {
            "" => None,
            "pollVoteRestrictionReasonClosed" if closed => None,
            "pollVoteRestrictionReasonClosed" | "pollVoteRestrictionReasonScheduled" | "pollVoteRestrictionReasonYetUnsent" => Some(Refusal::Later),
            "pollVoteRestrictionReasonMembershipRequired" => Some(Refusal::Members),
            "pollVoteRestrictionReasonCountryRestricted" => Some(Refusal::Countries),
            _ => Some(Refusal::Other),
        };
        let id = poll["id"].as_i64().or_else(|| text(&poll["id"]).parse().ok())?;
        Some(Self {
            id,
            question: words(&poll["question"], true),
            about: None,
            picture: None,
            options,
            total: number(&poll["total_voter_count"]).max(0),
            recent: peers(&poll["recent_voter_ids"]),
            anonymous: poll["is_anonymous"] == true,
            multiple: poll["allows_multiple_answers"] == true || kind["allow_multiple_answers"] == true,
            quiz,
            closed,
            explanation: some_words(&kind["explanation"]),
            closes: number(&poll["close_date"]),
            open: poll["can_see_results"] != false,
            named: poll["can_get_voters"] == true,
            revoting: poll["allows_revoting"].as_bool().unwrap_or(!quiz),
            refusal,
        })
    }

    pub fn voted(&self) -> bool {
        self.options.iter().any(|option| option.chosen)
    }

    pub fn sending(&self) -> bool {
        self.options.iter().any(|option| option.sending)
    }

    /// By `Poll::showVotes`.
    pub fn shows_votes(&self) -> bool {
        self.open && (self.voted() || self.closed || self.refusal.is_some())
    }

    pub fn can_vote(&self) -> bool {
        !self.voted() && !self.closed && self.refusal.is_none() && !self.sending()
    }

    pub fn can_retract(&self) -> bool {
        self.voted() && !self.closed && self.revoting && !self.quiz && !self.sending()
    }

    /// Texts with emoji of their own.
    pub(super) fn texts(&self) -> impl Iterator<Item = &Arc<Row>> {
        let options = self.options.iter().map(|option| &option.words);
        options.chain([&self.question]).chain(&self.about).chain(&self.explanation)
    }
}

impl Session {
    fn poll_of(&self, message: i64) -> Option<&Arc<Poll>> {
        self.history.rows.get(&message)?.poll.as_ref()
    }

    /// Takes the vote back when there are no places.
    pub fn vote(&mut self, message: i64, places: &[i64]) -> bool {
        let Some(poll) = self.poll_of(message) else { return false };
        let known = places.iter().all(|place| poll.options.iter().any(|option| option.place == *place));
        let fits = if places.is_empty() { poll.can_retract() } else { poll.can_vote() && (poll.multiple || places.len() == 1) };
        if self.stage != Stage::Ready || message <= 0 || !known || !fits {
            return false;
        }
        self.requests.push(json!({"@type":"setPollAnswer","chat_id":self.history.chat,"message_id":message,"option_ids":places,
            "@extra":{"kind":"poll","part":"vote"}}));
        true
    }

    pub fn stop_poll(&mut self, chat: i64, message: i64) {
        if self.stage == Stage::Ready {
            self.requests.push(json!({"@type":"stopPoll","chat_id":chat,"message_id":message,"@extra":{"kind":"poll","part":"stop"}}));
        }
    }

    pub fn open_voters(&mut self, message: i64) -> bool {
        let Some(poll) = self.poll_of(message).filter(|poll| poll.named && !poll.anonymous) else { return false };
        let options: Vec<_> = poll.options.iter().filter(|option| option.votes > 0).map(|option| {
            Voters { place: option.place, total: option.votes, ..Default::default() }
        }).collect();
        let places: Vec<_> = options.iter().map(|option| option.place).collect();
        self.voters = PollVoters { message, options, seq: self.voters.seq + 1 };
        places.into_iter().for_each(|place| self.more_voters(place));
        true
    }

    pub fn more_voters(&mut self, place: i64) {
        let (message, seq, chat) = (self.voters.message, self.voters.seq, self.history.chat);
        let Some(own) = self.voters.options.iter_mut().find(|own| own.place == place) else { return };
        if own.loading || own.list.len() as i64 >= own.total {
            return;
        }
        own.loading = true;
        self.requests.push(json!({"@type":"getPollVoters","chat_id":chat,"message_id":message,"option_id":place,
            "offset":own.list.len(),"limit":VOTERS,"@extra":{"kind":"poll","part":"voters","seq":seq,"place":place}}));
    }

    pub(super) fn poll_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let error = event["@type"] == "error";
        if extra["part"] != "voters" {
            if error {
                self.account.notice = Some(["Не получилось, попробуйте позже.", "Could not do it, try later."]);
            }
            return;
        }
        if extra["seq"] != self.voters.seq {
            return;
        }
        let Some(own) = self.voters.options.iter_mut().find(|own| extra["place"] == own.place) else { return };
        own.loading = false;
        // It is `messageSenders` or `pollVoters`, by the version.
        let list = [&event["senders"], &event["voters"]].into_iter().find(|list| list.is_array()).unwrap_or(&Value::Null);
        let mut given = 0;
        for voter in list.as_array().into_iter().flatten() {
            given += 1;
            let peer = [voter, &voter["voter_id"], &voter["sender_id"]].into_iter().find_map(Peer::sender);
            own.list.extend(peer.filter(|peer| !own.list.contains(peer)));
        }
        own.total = if given == 0 { own.list.len() as i64 } else { number(&event["total_count"]).max(own.list.len() as i64) };
    }

    /// The same poll can stand in more than one message.
    pub(super) fn poll_update(&mut self, poll: &Value) -> bool {
        let Some(id) = poll["id"].as_i64().or_else(|| text(&poll["id"]).parse().ok()) else { return false };
        let places: Vec<i64> = self.history.rows.iter().filter(|(_, row)| row.poll.as_ref().is_some_and(|own| own.id == id)).map(|(place, _)| *place).collect();
        for place in &places {
            self.history.touch(*place, |row| {
                let Some(mut fresh) = Poll::read(poll) else { return };
                if let Some(old) = &row.content.poll {
                    (fresh.about, fresh.picture) = (old.about.clone(), old.picture.clone());
                }
                row.content.poll = Some(Arc::new(fresh));
            });
        }
        !places.is_empty()
    }
}

#[cfg(test)]
fn sample() -> Value {
    let option = |text: &str, votes: i64| json!({"id":"a","text":{"text":text,"entities":[]},"voter_count":votes,"is_chosen":false});
    json!({"id":"9007199254740993","question":{"text":"Куда едем?"},"options":[option("Море", 3), option("Горы", 1), option("Лес", 0)],
        "total_voter_count":4,"is_anonymous":false,"can_get_voters":true,"allows_multiple_answers":false,"type":{"@type":"pollTypeRegular"}})
}

#[cfg(test)]
fn with_poll(poll: &Value) -> Session {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 4;
    s.apply(&json!({"@type":"updateNewMessage","message":{"id":7,"chat_id":4,"content":{"@type":"messagePoll","poll":poll,
        "description":{"text":"Отпуск"}}}}));
    s.take_requests();
    s
}

#[test]
fn a_vote_goes_by_the_place_of_the_option() {
    let mut poll = sample();
    poll["option_order"] = json!([2, 0, 1]);
    let mut s = with_poll(&poll);
    let own = s.history.rows[&7].poll.clone().unwrap();
    assert_eq!(own.options.iter().map(|option| (option.place, option.votes)).collect::<Vec<_>>(), [(2, 0), (0, 3), (1, 1)]);
    assert!(own.can_vote() && !own.shows_votes() && !own.can_retract());
    assert!(!s.vote(7, &[5]) && !s.vote(7, &[0, 1]) && !s.vote(7, &[]) && !s.vote(8, &[0]));
    assert!(s.vote(7, &[2]));
    let request = s.take_requests().pop().unwrap();
    assert_eq!((&request["@type"], &request["option_ids"], &request["message_id"]), (&json!("setPollAnswer"), &json!([2]), &json!(7)));
    poll["options"][2]["is_being_chosen"] = json!(true);
    assert!(s.apply(&json!({"@type":"updatePoll","poll":poll})));
    assert!(!s.vote(7, &[1]));
    poll["options"][2]["is_being_chosen"] = json!(false);
    poll["options"][2]["is_chosen"] = json!(true);
    s.apply(&json!({"@type":"updatePoll","poll":poll}));
    let own = s.history.rows[&7].poll.clone().unwrap();
    assert!(own.shows_votes() && own.can_retract() && own.about.as_ref().unwrap().body == "Отпуск");
    assert!(s.vote(7, &[]));
    assert_eq!(s.take_requests().pop().unwrap()["option_ids"], json!([]));
    assert!(!s.apply(&json!({"@type":"updatePoll","poll":{"id":"5"}})));
}

#[test]
fn votes_are_shown_only_when_they_can_be() {
    let mut poll = sample();
    let read = |poll: &Value| Poll::read(poll).unwrap();
    poll["is_closed"] = json!(true);
    assert!(read(&poll).shows_votes() && !read(&poll).can_vote());
    poll["is_closed"] = json!(false);
    poll["vote_restriction_reason"] = json!({"@type":"pollVoteRestrictionReasonMembershipRequired"});
    assert_eq!((read(&poll).refusal, read(&poll).can_vote()), (Some(Refusal::Members), false));
    poll["vote_restriction_reason"] = Value::Null;
    poll["options"][0]["is_chosen"] = json!(true);
    poll["can_see_results"] = json!(false);
    assert!(!read(&poll).shows_votes() && read(&poll).voted());
    poll["type"] = json!({"@type":"pollTypeQuiz","correct_option_ids":[1],"explanation":{"text":"Потому что"}});
    let quiz = read(&poll);
    assert!(quiz.quiz && quiz.options[1].correct && !quiz.options[0].correct && !quiz.can_retract());
    assert_eq!(quiz.explanation.unwrap().body, "Потому что");
}

#[test]
fn voters_are_loaded_by_parts_and_late_answers_are_dropped() {
    let mut s = with_poll(&sample());
    assert!(s.open_voters(7));
    let old = s.take_requests();
    assert_eq!(old.len(), 2);
    assert!(s.open_voters(7));
    let requests = s.take_requests();
    let answer = |request: &Value, users: &[i64]| json!({"@type":"pollVoters","total_count":3,"@extra":request["@extra"],
        "voters":users.iter().map(|id| json!({"voter_id":{"user_id":id},"date":5})).collect::<Vec<_>>()});
    s.apply(&answer(&old[0], &[1]));
    assert!(s.voters.options[0].list.is_empty());
    s.apply(&answer(&requests[0], &[1, 2]));
    s.more_voters(0);
    let next = s.take_requests().pop().unwrap();
    assert_eq!((&next["option_id"], &next["offset"]), (&json!(0), &json!(2)));
    s.apply(&json!({"@type":"messageSenders","total_count":3,"@extra":next["@extra"],"senders":[{"user_id":2},{"user_id":3}]}));
    assert_eq!(s.voters.options[0].list, [Peer::User(1), Peer::User(2), Peer::User(3)]);
    s.more_voters(0);
    assert!(s.take_requests().is_empty());
}
