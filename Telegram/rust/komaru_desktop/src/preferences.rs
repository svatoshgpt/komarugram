use komaru_style::Theme;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub large_text: bool,
    pub disable_previews: bool,
    pub dark_background: bool,
    pub ctrl_enter: bool,
    pub silent_calls: bool,
    pub disable_desktop_notifications: bool,
    pub disable_calculator: bool,
    pub usd_currency: bool,
    pub second_profile: bool,
    pub english: bool,
    pub day_theme: bool,
    /// The classic theme for the day and the green one for the night, instead
    /// of both Google themes.
    pub classic_day: bool,
    pub green_night: bool,
    pub streamer: bool,
    /// As 0xRRGGBB, for every theme.
    pub accents: [Option<u32>; 4],
    /// The scale of the interface in percents, 0 for the one of the screen.
    pub scale: u16,
    /// The radius of userpics as if they were 46 pixels wide.
    pub avatars: Option<u8>,
    pub bubbles: Option<u8>,
    pub plain_switches: bool,
    pub hide_badges: bool,
    /// 0 is as in the Telegram API, 1 as in the Bot API, 2 is hidden.
    pub ids: u8,
    pub seconds: bool,
    pub filter_zalgo: bool,
    pub no_animations: bool,
    pub ghost: bool,
    /// What a ghost still does.
    pub ghost_reads: bool,
    pub ghost_online: bool,
    pub ghost_types: bool,
    pub read_after_send: bool,
    pub filters: bool,
    pub hide_blocked: bool,
    /// The proxy from the settings of Windows.
    pub system_proxy: bool,
    pub rotate_proxies: bool,
    /// Seconds before another proxy is used, 0 for the usual 10.
    pub rotate_after: u8,
    /// Agents can use the client through `--mcp`.
    pub agents: bool,
    /// Groups of their tools that are turned off, a bit for each.
    pub agents_off: u8,
    /// Widths of the first and the last columns, 0 for the usual ones.
    pub columns: [u16; 2],
    /// Hidden items of the main menu, a bit for each.
    pub hidden_menu: u32,
}

fn path() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("KomaruGram/Rust/settings.json"))
        .ok_or_else(|| io::Error::other("LOCALAPPDATA"))
}

/// Settings that are lists.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    pub filters: Vec<Filter>,
    /// Users whose messages are hidden.
    pub shadow: Vec<i64>,
    /// The microphone, the speakers and the camera.
    pub devices: [String; 3],
    /// What agents are told at the start.
    pub agent_prompt: String,
    /// Chats that agents do not see.
    pub agent_hidden: Vec<i64>,
    /// Emoji that were used last.
    pub emoji: Vec<String>,
    pub emoji_ids: Vec<i64>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub text: String,
    pub off: bool,
    pub case_sensitive: bool,
    /// Hides everything that does not match.
    pub reversed: bool,
}

fn write(file: &Path, data: &impl Serialize) -> io::Result<()> {
    let dir = file.parent().ok_or_else(|| io::Error::other("settings"))?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, data)?;
    temp.flush()?;
    temp.persist(file)?;
    Ok(())
}

impl Lists {
    pub fn remember_emoji(&mut self, text: String, id: i64) {
        const LIMIT: usize = 32;
        self.emoji_ids.resize(self.emoji.len(), 0);
        let same = self.emoji.iter().zip(&self.emoji_ids)
            .position(|(old, own)| *own == id && (id != 0 || *old == text));
        if let Some(i) = same {
            self.emoji.remove(i);
            self.emoji_ids.remove(i);
        }
        self.emoji.insert(0, text);
        self.emoji_ids.insert(0, id);
        self.emoji.truncate(LIMIT);
        self.emoji_ids.truncate(LIMIT);
    }

    pub fn load() -> Self {
        path()
            .ok()
            .and_then(|p| std::fs::read(p.with_file_name("lists.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        write(&path()?.with_file_name("lists.json"), self)
    }
}

impl Preferences {
    pub fn theme(self) -> Theme {
        match (self.day_theme, self.classic_day, self.green_night) {
            (true, true, _) => Theme::Classic,
            (true, false, _) => Theme::Day,
            (false, _, true) => Theme::NightGreen,
            (false, _, false) => Theme::Night,
        }
    }

    pub fn choose(&mut self, theme: Theme) {
        self.day_theme = !theme.dark();
        if self.day_theme {
            self.classic_day = theme == Theme::Classic;
        } else {
            self.green_night = theme == Theme::NightGreen;
        }
    }

    pub fn accent_of(self, theme: Theme) -> Option<u32> {
        const GOOGLE: u32 = 0xbec2ff;
        let google = matches!(theme, Theme::Day | Theme::Night);
        self.accents[theme as usize].or(google.then_some(GOOGLE))
    }

    pub fn text(self, ru: &'static str, en: &'static str) -> &'static str {
        if self.english { en } else { ru }
    }

    pub fn load() -> Self {
        path()
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&path()?)
    }

    fn write(&self, file: &Path) -> io::Result<()> {
        write(file, self)
    }
}

#[test]
fn themes_are_kept_for_day_and_night() {
    let mut prefs = Preferences::default();
    assert_eq!(prefs.theme(), Theme::Night);
    for theme in Theme::ALL {
        prefs.choose(theme);
        assert_eq!(prefs.theme(), theme);
    }
    prefs.choose(Theme::Classic);
    prefs.day_theme = false;
    assert_eq!(prefs.theme(), Theme::NightGreen);
    prefs.accents[Theme::Classic as usize] = Some(0x52b440);
    assert_eq!(prefs.accent_of(Theme::Classic), Some(0x52b440));
    assert_eq!(prefs.accent_of(Theme::NightGreen), None);
}

#[test]
fn settings_upgrade_and_replace() {
    let mut prefs: Preferences = serde_json::from_str(r#"{"large_text":true}"#).unwrap();
    assert!(prefs.large_text && !prefs.disable_previews);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    prefs.write(&path).unwrap();
    assert!(!prefs.second_profile);
    assert_eq!(prefs.text("Чаты", "Chats"), "Чаты");
    prefs.english = true;
    assert_eq!(prefs.text("Чаты", "Chats"), "Chats");
    prefs.second_profile = true;
    prefs.ctrl_enter = true;
    prefs.write(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Preferences>(&std::fs::read(path).unwrap()).unwrap(),
        prefs
    );
}

#[test]
fn recent_emoji_keep_custom_ids_and_read_old_lists() {
    let mut list: Lists = serde_json::from_str(r#"{"emoji":["😀","🐈"]}"#).unwrap();
    list.remember_emoji("🐈".into(), 9007199254740993);
    list.remember_emoji("🐈".into(), 0);
    list.remember_emoji("🐈".into(), 9007199254740993);
    let list: Lists = serde_json::from_slice(&serde_json::to_vec(&list).unwrap()).unwrap();
    assert_eq!(list.emoji, ["🐈", "🐈", "😀"]);
    assert_eq!(list.emoji_ids, [9007199254740993, 0, 0]);
}
