//! Turns the .style files, the palette and the themes of the client into Rust
//! constants, so the window has the very same sizes, colors and icons.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

const ROOTS: &[&str] = &[
    "dialogs/dialogs.style",
    "dialogs/dialogs_widget.style",
    "dialogs/ui/dialogs_layout.style",
    "ui/chat/chat.style",
    "ui/chat/chat_style.style",
    "window/window.style",
    "ui/filter_icons.style",
    "boxes/connection_box.style",
    "boxes/polls.style",
    "history/view/controls/history_view_voice_record_bar.style",
    "boxes/peers/edit_peer_members.style",
    "ui/boxes/calendar_box.style",
    "window/window_main_menu.style",
    "ayu/ui/ayu_icons.style",
    "wallet/wallet.style",
    "info/info.style",
    "info/profile/info_profile_actions.style",
    "info/profile/info_profile_top_bar.style",
    "info/profile/info_levels.style",
    "overview/overview.style",
    "ui/effects/credits.style",
    "settings/settings.style",
    "intro/intro.style",
    "media/view/media_view.style",
    "media/player/media_player.style",
    "editor/editor.style",
];

const THEMES: &[(&str, &str)] = &[
    ("Classic", ""),
    ("Day", "Google Day"),
    ("Night", "Google Dark"),
    ("NightGreen", "night-green"),
];

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Text(String),
    Pixels(f64),
    Int(i64),
    Double(f64),
    Color(u32),
    Sign(char),
}

fn tokens(source: &str) -> Result<Vec<Token>> {
    let chars: Vec<char> = source.trim_start_matches('\u{feff}').chars().collect();
    let mut result = vec![];
    let mut i = 0;
    let word = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == '/' {
            i += chars[i..].iter().take_while(|c| **c != '\n').count();
        } else if c == '/' && next == '*' {
            let end = (i + 2..chars.len()).find(|&at| chars[at..].starts_with(&['*', '/']));
            i = end.ok_or("comment without an end")? + 2;
        } else if c == '"' {
            let size = chars[i + 1..].iter().take_while(|c| **c != '"').count();
            result.push(Token::Text(chars[i + 1..i + 1 + size].iter().collect()));
            i += size + 2;
        } else if c == '#' {
            let text: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_hexdigit()).collect();
            let value = u32::from_str_radix(&text, 16).map_err(|e| format!("{text}: {e}"))?;
            result.push(Token::Color(if text.len() == 6 { value << 8 | 0xff } else { value }));
            i += text.len() + 1;
        } else if c.is_ascii_digit() || (c == '-' && next.is_ascii_digit()) {
            let size = 1 + chars[i + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == '.')
                .count();
            let text: String = chars[i..i + size].iter().collect();
            i += size;
            if chars[i..].starts_with(&['p', 'x']) {
                i += 2;
                result.push(Token::Pixels(text.parse().map_err(|e| format!("{text}: {e}"))?));
            } else if text.contains('.') {
                result.push(Token::Double(text.parse().map_err(|e| format!("{text}: {e}"))?));
            } else {
                result.push(Token::Int(text.parse().map_err(|e| format!("{text}: {e}"))?));
            }
        } else if word(&c) {
            let text: String = chars[i..].iter().take_while(|c| word(c)).collect();
            i += text.len();
            result.push(Token::Name(text));
        } else {
            result.push(Token::Sign(c));
            i += 1;
        }
    }
    Ok(result)
}

#[derive(Clone, Debug)]
struct Font {
    size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    mono: bool,
}

#[derive(Clone, Debug)]
struct Part {
    path: String,
    color: String,
    margins: [f64; 4],
}

#[derive(Clone, Debug)]
enum Value {
    Pixels(f64),
    Int(i64),
    Double(f64),
    Bool(bool),
    Text(String),
    /// A name from the palette or a color itself.
    Color(String),
    Raw(u32),
    Font(Font),
    Point([f64; 2]),
    Size([f64; 2]),
    Margins([f64; 4]),
    Word(String),
    Icon(Vec<Part>),
    /// The last list has the fields that are not from a parent.
    Struct(String, BTreeMap<String, Value>, Vec<String>),
}

struct Styles<'a> {
    folders: Vec<PathBuf>,
    palette: &'a Palette,
    seen: BTreeSet<PathBuf>,
    structs: BTreeMap<String, Vec<(String, String)>>,
    values: BTreeMap<String, Value>,
}

struct Parser<'a, 'b> {
    tokens: Vec<Token>,
    at: usize,
    styles: &'a mut Styles<'b>,
}

impl Parser<'_, '_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Result<Token> {
        let token = self.peek().cloned().ok_or("the file has ended")?;
        self.at += 1;
        Ok(token)
    }

    fn take(&mut self, sign: char) -> bool {
        let found = self.peek() == Some(&Token::Sign(sign));
        self.at += usize::from(found);
        found
    }

    fn sign(&mut self, sign: char) -> Result<()> {
        if self.take(sign) {
            Ok(())
        } else {
            Err(format!("expected {sign:?}, got {:?}", self.peek()))
        }
    }

    fn name(&mut self) -> Result<String> {
        match self.next()? {
            Token::Name(name) => Ok(name),
            other => Err(format!("expected a name, got {other:?}")),
        }
    }

    fn file(&mut self) -> Result<()> {
        while self.at < self.tokens.len() {
            let name = self.name()?;
            if name == "using" {
                let Token::Text(path) = self.next()? else {
                    return Err("using without a path".into());
                };
                self.sign(';')?;
                if !path.ends_with(".palette") {
                    self.styles.load(&path)?;
                }
            } else if self.take('{') {
                let mut fields = vec![];
                while !self.take('}') {
                    let field = self.name()?;
                    self.sign(':')?;
                    let kind = self.name()?;
                    self.sign(';')?;
                    fields.push((field, kind));
                }
                self.styles.structs.insert(name, fields);
            } else {
                self.sign(':')?;
                let value = self.sum().map_err(|e| format!("{name}: {e}"))?;
                self.take(';');
                self.styles.values.insert(name, value);
            }
        }
        Ok(())
    }

    fn sum(&mut self) -> Result<Value> {
        let mut result = self.value()?;
        loop {
            let sign = if self.take('+') {
                1.
            } else if self.take('-') {
                -1.
            } else {
                break;
            };
            result = match (result, self.value()?) {
                (Value::Pixels(a), Value::Pixels(b)) => Value::Pixels(a + sign * b),
                (a, b) => return Err(format!("can't add {a:?} and {b:?}")),
            };
        }
        Ok(result)
    }

    fn numbers<const N: usize>(&mut self) -> Result<[f64; N]> {
        let mut result = [0.; N];
        self.sign('(')?;
        for (i, to) in result.iter_mut().enumerate() {
            if i > 0 {
                self.sign(',')?;
            }
            *to = match self.sum()? {
                Value::Pixels(value) => value,
                other => return Err(format!("expected pixels, got {other:?}")),
            };
        }
        self.sign(')')?;
        Ok(result)
    }

    fn font(&mut self) -> Result<Value> {
        let mut font = Font { size: 13., bold: false, italic: false, underline: false, mono: false };
        self.sign('(')?;
        while !self.take(')') {
            if let Some(Token::Name(name)) = self.peek().cloned() {
                self.at += 1;
                match name.as_str() {
                    "bold" | "semibold" => font.bold = true,
                    "italic" => font.italic = true,
                    "underline" => font.underline = true,
                    "monospace" => font.mono = true,
                    "strikeout" => {}
                    _ => match self.styles.values.get(&name) {
                        Some(Value::Pixels(size)) => font.size = *size,
                        other => return Err(format!("{name} in a font is {other:?}")),
                    },
                }
            } else if let Value::Pixels(size) = self.value()? {
                font.size = size;
            }
        }
        Ok(Value::Font(font))
    }

    fn icon(&mut self) -> Result<Value> {
        let mut parts = vec![];
        self.sign('{')?;
        while !self.take('}') {
            self.sign('{')?;
            let mut part = Part { path: String::new(), color: String::new(), margins: [0.; 4] };
            match self.sum()? {
                Value::Text(path) => part.path = path,
                // A filled rectangle of that size.
                Value::Size([w, h]) => part.path = format!("fill-{w}x{h}"),
                other => return Err(format!("an icon from {other:?}")),
            }
            while self.take(',') {
                match self.sum()? {
                    Value::Color(name) => part.color = name,
                    Value::Point([x, y]) => part.margins = [x, y, 0., 0.],
                    Value::Margins(margins) => part.margins = margins,
                    other => return Err(format!("an icon with {other:?}")),
                }
            }
            self.sign('}')?;
            self.take(',');
            parts.push(part);
        }
        Ok(Value::Icon(parts))
    }

    fn fields(&mut self, name: String, mut from: BTreeMap<String, Value>) -> Result<Value> {
        self.sign('{')?;
        let mut own = vec![];
        while !self.take('}') {
            let field = self.name()?;
            self.sign(':')?;
            let value = self.sum().map_err(|e| format!("{field}: {e}"))?;
            self.take(';');
            own.push(field.clone());
            from.insert(field, value);
        }
        Ok(Value::Struct(name, from, own))
    }

    fn value(&mut self) -> Result<Value> {
        let name = match self.next()? {
            Token::Pixels(value) => return Ok(Value::Pixels(value)),
            Token::Int(value) => return Ok(Value::Int(value)),
            Token::Double(value) => return Ok(Value::Double(value)),
            Token::Text(value) => return Ok(Value::Text(value)),
            Token::Color(value) => return Ok(Value::Raw(value)),
            Token::Name(name) => name,
            other => return Err(format!("unexpected {other:?}")),
        };
        match name.as_str() {
            "true" | "false" => return Ok(Value::Bool(name == "true")),
            "transparent" => return Ok(Value::Color(String::new())),
            "point" => return Ok(Value::Point(self.numbers()?)),
            "size" if self.peek() == Some(&Token::Sign('(')) => {
                return Ok(Value::Size(self.numbers()?));
            }
            "margins" => return Ok(Value::Margins(self.numbers()?)),
            "font" => return self.font(),
            "icon" if self.peek() == Some(&Token::Sign('{')) => return self.icon(),
            "align" | "cursor" => {
                self.sign('(')?;
                let word = self.name()?;
                self.sign(')')?;
                return Ok(Value::Word(word));
            }
            _ => {}
        }
        if self.styles.structs.contains_key(&name) {
            let mut from = BTreeMap::new();
            if self.take('(') {
                // The first parent gives all its fields, others only their own.
                loop {
                    let parent = self.name()?;
                    match self.styles.values.get(&parent) {
                        Some(Value::Struct(_, fields, own)) => {
                            let first = from.is_empty();
                            let fields = fields.iter().filter(|(key, _)| first || own.contains(key));
                            from.extend(fields.map(|(key, value)| (key.clone(), value.clone())));
                        }
                        other => return Err(format!("parent {parent} is {other:?}")),
                    }
                    if !self.take(',') {
                        break;
                    }
                }
                self.sign(')')?;
            }
            return self.fields(name, from);
        }
        let mut found = match self.styles.values.get(&name) {
            Some(value) => value.clone(),
            None if self.styles.palette.indices.contains_key(&name) => return Ok(Value::Color(name)),
            None => return Err(format!("unknown {name}")),
        };
        while self.take('.') {
            let field = self.name()?;
            found = match (&found, field.as_str()) {
                (Value::Struct(_, fields, _), _) if fields.contains_key(&field) => {
                    fields[&field].clone()
                }
                (Value::Margins(m), "topBottom") => Value::Pixels(m[1] + m[3]),
                (Value::Margins(m), "leftRight") => Value::Pixels(m[0] + m[2]),
                (Value::Margins(m), "left") => Value::Pixels(m[0]),
                (Value::Margins(m), "top") => Value::Pixels(m[1]),
                (Value::Margins(m), "right") => Value::Pixels(m[2]),
                (Value::Margins(m), "bottom") => Value::Pixels(m[3]),
                _ => return Err(format!("no {field} in {name}")),
            };
        }
        Ok(found)
    }
}

impl Styles<'_> {
    fn load(&mut self, name: &str) -> Result<()> {
        let path = self
            .folders
            .iter()
            .map(|folder| folder.join(name))
            .find(|path| path.is_file())
            .ok_or(format!("no file {name}"))?;
        if !self.seen.insert(path.clone()) {
            return Ok(());
        }
        let source = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let tokens = tokens(&source).map_err(|e| format!("{name}: {e}"))?;
        Parser { tokens, at: 0, styles: self }.file().map_err(|e| format!("{name}: {e}"))
    }
}

struct Palette {
    names: Vec<String>,
    indices: HashMap<String, usize>,
    /// The value and what to use in a theme that has no such color.
    colors: HashMap<String, (Token, Option<Token>)>,
}

fn read_colors(source: &str) -> Result<Vec<(String, Token, Option<Token>)>> {
    let mut result = vec![];
    let mut tokens = tokens(source)?.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let Token::Name(name) = token else {
            return Err(format!("{token:?} in a palette"));
        };
        tokens.next_if_eq(&Token::Sign(':')).ok_or(format!("{name} without a value"))?;
        let value = tokens.next().ok_or(format!("{name} without a value"))?;
        let other = tokens.next_if_eq(&Token::Sign('|')).and_then(|_| tokens.next());
        tokens.next_if_eq(&Token::Sign(';')).ok_or(format!("{name} without an end"))?;
        result.push((name, value, other));
    }
    Ok(result)
}

impl Palette {
    fn new(source: &str) -> Result<Palette> {
        let list = read_colors(source)?;
        let names: Vec<_> = list.iter().map(|(name, ..)| name.clone()).collect();
        let indices = names.iter().cloned().zip(0..).collect();
        let colors = list.into_iter().map(|(name, a, b)| (name, (a, b))).collect();
        Ok(Palette { names, indices, colors })
    }

    /// The value of every color and the name that has it: others point there.
    fn theme(&self, source: Option<&str>) -> Result<Vec<(u32, usize)>> {
        let list = source.map(read_colors).transpose()?;
        let own: Option<HashMap<_, _>> =
            list.map(|list| list.into_iter().map(|(name, value, _)| (name, value)).collect());
        self.names.iter().map(|name| self.color(name, own.as_ref(), 0)).collect()
    }

    fn color(&self, name: &str, own: Option<&HashMap<String, Token>>, depth: u32) -> Result<(u32, usize)> {
        let (value, other) = self.colors.get(name).ok_or(format!("unknown color {name}"))?;
        let token = match own {
            Some(own) => own.get(name).or(other.as_ref()).unwrap_or(value),
            None => value,
        };
        match token {
            Token::Color(value) => Ok((*value, self.indices[name])),
            Token::Name(next) if depth < 32 => self.color(next, own, depth + 1),
            other => Err(format!("{name} is {other:?}")),
        }
    }
}

/// The colors file of a theme, which is a zip archive.
fn unzip_colors(data: &[u8]) -> Result<String> {
    const NAME: &[u8] = b"colors.tdesktop-theme";
    let short = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let long = |at: usize| short(at) | short(at + 2) << 16;
    let entry = (0..data.len().saturating_sub(46))
        .find(|&at| data[at..].starts_with(b"PK\x01\x02") && data[at + 46..].starts_with(NAME))
        .ok_or("no colors in the theme")?;
    let (method, size, local) = (short(entry + 10), long(entry + 20), long(entry + 42));
    let start = local + 30 + short(local + 26) + short(local + 28);
    let packed = &data[start..start + size];
    let mut result = String::new();
    if method == 0 {
        result.push_str(&String::from_utf8_lossy(packed));
    } else {
        flate2::read::DeflateDecoder::new(packed)
            .read_to_string(&mut result)
            .map_err(|e| e.to_string())?;
    }
    Ok(result)
}

fn rust_name(name: &str) -> String {
    if ["type", "box", "loop", "move", "ref", "static", "match", "in", "use"].contains(&name) {
        format!("r#{name}")
    } else {
        name.to_owned()
    }
}

fn rust_type(kind: &str) -> &str {
    match kind {
        "pixels" => "f32",
        "int" => "i32",
        "double" => "f64",
        "string" => "&'static str",
        "color" => "Color",
        "font" => "Font",
        "point" => "Point",
        "size" => "Size",
        "margins" => "Margins",
        "align" | "cursor" => "&'static str",
        "icon" => "Icon",
        other => other,
    }
}

struct Writer<'a> {
    styles: &'a Styles<'a>,
    icons: BTreeSet<String>,
}

impl Writer<'_> {
    fn zero(&mut self, kind: &str) -> Result<String> {
        Ok(match kind {
            "pixels" | "double" => "0.".into(),
            "int" => "0".into(),
            "bool" => "false".into(),
            "string" | "align" | "cursor" => "\"\"".into(),
            "color" => "Color::NONE".into(),
            "font" => "Font { size: 13., bold: false, italic: false, underline: false, mono: false }".into(),
            "point" => "Point { x: 0., y: 0. }".into(),
            "size" => "Size { width: 0., height: 0. }".into(),
            "margins" => "Margins { left: 0., top: 0., right: 0., bottom: 0. }".into(),
            "icon" => "Icon(&[])".into(),
            other => self.structure(other, &BTreeMap::new())?,
        })
    }

    fn structure(&mut self, name: &str, fields: &BTreeMap<String, Value>) -> Result<String> {
        let types = self.styles.structs.get(name).ok_or(format!("unknown struct {name}"))?;
        if let Some(extra) = fields.keys().find(|key| !types.iter().any(|(field, _)| field == *key)) {
            return Err(format!("{name} has no {extra}"));
        }
        let mut result = format!("{name} {{ ");
        for (field, kind) in types {
            let value = match fields.get(field) {
                Some(value) => self.value(value, Some(kind)).map_err(|e| format!("{field}: {e}"))?.1,
                None => self.zero(kind)?,
            };
            write!(result, "{}: {value}, ", rust_name(field)).unwrap();
        }
        Ok(result + "}")
    }

    fn color(&self, name: &str) -> Result<String> {
        match self.styles.palette.indices.get(name) {
            Some(index) => Ok(format!("Color({index})")),
            None if name.is_empty() => Ok("Color::NONE".into()),
            None => Err(format!("unknown color {name}")),
        }
    }

    /// The type and the text of a value.
    fn value(&mut self, value: &Value, kind: Option<&str>) -> Result<(String, String)> {
        Ok(match value {
            Value::Pixels(v) if kind == Some("double") => ("f64".into(), format!("{v:?}")),
            Value::Pixels(v) => ("f32".into(), format!("{v:?}")),
            Value::Int(v) if matches!(kind, Some("pixels" | "double")) => {
                ("f64".into(), format!("{v}."))
            }
            Value::Int(v) => ("i32".into(), format!("{v}")),
            Value::Double(v) => ("f64".into(), format!("{v:?}")),
            Value::Bool(v) => ("bool".into(), format!("{v}")),
            Value::Text(v) | Value::Word(v) => ("&str".into(), format!("{v:?}")),
            Value::Color(name) => ("Color".into(), self.color(name)?),
            Value::Raw(v) => return Err(format!("color #{v:08x} is not from the palette")),
            Value::Font(f) => (
                "Font".into(),
                format!(
                    "Font {{ size: {:?}, bold: {}, italic: {}, underline: {}, mono: {} }}",
                    f.size, f.bold, f.italic, f.underline, f.mono
                ),
            ),
            Value::Point([x, y]) => ("Point".into(), format!("Point {{ x: {x:?}, y: {y:?} }}")),
            Value::Size([w, h]) => {
                ("Size".into(), format!("Size {{ width: {w:?}, height: {h:?} }}"))
            }
            Value::Margins([l, t, r, b]) => (
                "Margins".into(),
                format!("Margins {{ left: {l:?}, top: {t:?}, right: {r:?}, bottom: {b:?} }}"),
            ),
            Value::Icon(parts) => {
                let mut result = String::from("Icon(&[");
                for part in parts {
                    self.icons.insert(part.path.clone());
                    let [l, t, r, b] = part.margins;
                    let color = self.color(&part.color)?;
                    write!(
                        result,
                        "Part {{ path: {:?}, color: {color}, margins: Margins {{ left: {l:?}, \
                         top: {t:?}, right: {r:?}, bottom: {b:?} }} }}, ",
                        part.path
                    )
                    .unwrap();
                }
                ("Icon".into(), result + "])")
            }
            Value::Struct(name, fields, _) => (name.clone(), self.structure(name, fields)?),
        })
    }
}

/// The images of an icon by the scale, without the modifiers of its name.
fn icon_files(folder: &Path, path: &str) -> Vec<(u32, PathBuf)> {
    let name = path.split('-').next().unwrap_or(path).trim_start_matches('/');
    let vector = folder.join(format!("{name}.svg"));
    if vector.is_file() {
        return vec![(0, vector)];
    }
    [(1, ""), (2, "@2x"), (3, "@3x")]
        .into_iter()
        .map(|(scale, suffix)| (scale, folder.join(format!("{name}{suffix}.png"))))
        .filter(|(_, path)| path.is_file())
        .collect()
}

fn generate(telegram: &Path) -> Result<(String, BTreeSet<PathBuf>)> {
    let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let palette_path = telegram.join("lib_ui/ui/colors.palette");
    let palette = Palette::new(&String::from_utf8_lossy(&read(&palette_path)?))?;
    let mut styles = Styles {
        folders: vec![telegram.join("SourceFiles"), telegram.join("lib_ui")],
        palette: &palette,
        seen: BTreeSet::new(),
        structs: BTreeMap::new(),
        values: BTreeMap::new(),
    };
    for root in ROOTS {
        styles.load(root)?;
    }
    let mut files = styles.seen.clone();
    files.insert(palette_path);

    let mut out = String::new();
    for (name, fields) in &styles.structs {
        writeln!(out, "#[derive(Clone, Copy, Debug)] pub struct {name} {{").unwrap();
        for (field, kind) in fields {
            writeln!(out, "    pub {}: {},", rust_name(field), rust_type(kind)).unwrap();
        }
        writeln!(out, "}}").unwrap();
    }
    let mut writer = Writer { styles: &styles, icons: BTreeSet::new() };
    // The original animates this one.
    writer.icons.insert("chat/input_record".to_owned());
    for (name, value) in &styles.values {
        let (kind, text) = writer.value(value, None).map_err(|e| format!("{name}: {e}"))?;
        writeln!(out, "pub const {}: {kind} = {text};", rust_name(name)).unwrap();
    }
    for (name, index) in palette.names.iter().zip(0..) {
        writeln!(out, "pub const {}: Color = Color({index});", rust_name(name)).unwrap();
    }
    let icons = [telegram.join("Resources/icons"), telegram.join("lib_ui/icons")];
    writeln!(out, "pub fn icon_bytes(name: &str, scale: u32) -> Option<&'static [u8]> {{").unwrap();
    writeln!(out, "    Some(match (name, scale) {{").unwrap();
    let mut added = BTreeSet::new();
    let mut missing = vec![];
    for path in &writer.icons {
        let name = path.split('-').next().unwrap_or(path);
        if name == "fill" || !added.insert(name) {
            continue;
        }
        let found = icons
            .iter()
            .map(|folder| icon_files(folder, path))
            .find(|found| !found.is_empty())
            .unwrap_or_default();
        if found.is_empty() {
            missing.push(name);
            continue;
        }
        for (scale, file) in found {
            writeln!(out, "        ({name:?}, {scale}) => include_bytes!({:?}),", file.display().to_string()).unwrap();
        }
    }
    writeln!(out, "        _ => return None,\n    }})\n}}").unwrap();
    if !missing.is_empty() {
        return Err(format!("no images for the icons {missing:?}"));
    }

    let count = palette.names.len();
    writeln!(out, "const COUNT: usize = {count};").unwrap();
    // Colors that keep their value with any accent.
    let embedded = telegram.join("SourceFiles/window/themes/window_themes_embedded.cpp");
    let source = String::from_utf8_lossy(&read(&embedded)?).into_owned();
    files.insert(embedded);
    let keys = source
        .split_once("kColorizeIgnoredKeys = ")
        .and_then(|(_, rest)| rest.split_once("} };"))
        .ok_or("no list of colors without an accent")?
        .0;
    let ignored: Vec<_> = keys
        .split('"')
        .skip(1)
        .step_by(2)
        .filter_map(|name| palette.indices.get(name))
        .collect();
    writeln!(out, "static IGNORED: &[u16] = &{ignored:?};").unwrap();
    for (name, file) in THEMES {
        let source = if file.is_empty() {
            None
        } else {
            let path = telegram.join(format!("Resources/{file}.tdesktop-theme"));
            let colors = unzip_colors(&read(&path)?).map_err(|e| format!("{file}: {e}"))?;
            files.insert(path);
            Some(colors)
        };
        let colors = palette.theme(source.as_deref()).map_err(|e| format!("{name}: {e}"))?;
        let (values, sources): (Vec<_>, Vec<_>) = colors.into_iter().unzip();
        let name = name.to_uppercase();
        writeln!(out, "static {name}: [u32; {count}] = {values:?};").unwrap();
        writeln!(out, "static {name}_SOURCES: [u16; {count}] = {sources:?};").unwrap();
    }
    Ok((out, files))
}

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let telegram = manifest.join("../..").canonicalize().expect("the Telegram folder");
    let (code, files) = generate(&telegram).unwrap_or_else(|e| panic!("Styles: {e}"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
    std::fs::write(out.join("style.rs"), code).expect("could not write the styles");
    println!("cargo:rerun-if-changed=build.rs");
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
    }
}
