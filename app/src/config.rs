//! The settings file, `config.toml`, as data: what it may hold, checking it, and changing it
//! without losing the user's comments. Free of files and Windows calls (`store` has those).
//! Every error names the key it is about.

use crate::pins::Pin;
pub use liquid_look::mode::GlassMode;
use liquid_look::sprites;
use serde_json::Value as Json;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value, value};

/// A setting that takes one of a few words; the first is the default.
macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $first:ident = $first_word:literal $(, $rest:ident = $word:literal)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name { #[default] $first $(, $rest)* }
        impl $name {
            fn read(key: &str, item: &Item) -> Result<Self, String> {
                match text(key, item)? {
                    $first_word => Ok(Self::$first),
                    $($word => Ok(Self::$rest),)*
                    other => Err(format!("`{key}` is \"{other}\", but must be one of: {}", [$first_word $(, $word)*].join(", "))),
                }
            }
        }
    };
}

choice!(Edge { Bottom = "bottom", Top = "top" });
choice!(Monitors { All = "all", Primary = "primary" });
choice!(/// Which windows a monitor's bar lists.
    WindowsOn { All = "all", SameMonitor = "same-monitor" });
choice!(Combine { Always = "always", WhenFull = "when-full", Never = "never" });
choice!(Size { Standard = "standard", Compact = "compact", Touch = "touch" });

fn glass_mode(key: &str, item: &Item) -> Result<GlassMode, String> {
    match text(key, item)? {
        "live" => Ok(GlassMode::Live),
        "wallpaper" => Ok(GlassMode::Wallpaper),
        "solid" => Ok(GlassMode::Solid),
        other => Err(format!("`{key}` is \"{other}\", but must be one of: live, wallpaper, solid")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub edge: Edge,
    pub monitors: Monitors,
    pub windows_on: WindowsOn,
    pub autohide: bool,
    pub over_full_screen: bool,
    pub combine: Combine,
    /// A name beside each app's icon.
    pub taskbar_labels: bool,
    /// The network, sound, battery and clock, and Win+A and Win+N, open this app's panels, not
    /// Windows' own.
    pub glass_panels: bool,
    pub own_launcher: bool,
    /// A search address with `%s` for the words; empty: no web search.
    pub web_search: String,
    /// A Windows time picture ("HH:mm"); empty: the user's own from Windows' settings.
    pub clock_format: String,
    pub size: Size,
    pub docked: bool,
    /// Pixel art standing on the dock's top edge.
    pub garden: bool,
    /// Small things standing in the dock's free space: the switch, and each one's sprite and
    /// place (0 to 1000 along the dock).
    pub shelf: bool,
    pub shelf_items: Vec<(String, u32)>,
    /// A wooden frame instead of glass, for the bar only.
    pub wood_frame: bool,
    /// A file name, never a path.
    pub theme: String,
    pub glass_mode: GlassMode,
    pub glass_max_fps: u32,
    pub glass_on_battery: GlassMode,
    pub preview_delay_ms: u32,
    pub tray_show_all: bool,
    /// None until the file has a `pins` key: the taskbar's pins were not imported yet.
    pub pins: Option<Vec<Pin>>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            edge: Edge::Bottom,
            monitors: Monitors::All,
            windows_on: WindowsOn::All,
            autohide: false,
            over_full_screen: false,
            combine: Combine::Always,
            taskbar_labels: false,
            glass_panels: true,
            own_launcher: false,
            web_search: "https://www.bing.com/search?q=%s".into(),
            clock_format: String::new(),
            size: Size::Standard,
            docked: false,
            garden: true,
            shelf: true,
            shelf_items: [("chest", 26), ("crops", 138), ("can", 286), ("pumpkin", 684)].map(|(n, at)| (n.to_owned(), at)).into(),
            wood_frame: true,
            theme: "default".into(),
            // Not `Live` until its known faults are fixed (HANDOVER.md, C5 to C8).
            glass_mode: GlassMode::Wallpaper,
            glass_max_fps: 30,
            glass_on_battery: GlassMode::Wallpaper,
            preview_delay_ms: 400,
            tray_show_all: false,
            pins: None,
        }
    }
}

/// The file written on the first start.
pub const TEMPLATE: &str = r##"# liquid-taskbar settings. Saved changes apply at once; a mistake keeps the last good settings.

edge = "bottom"             # "bottom" or "top"
monitors = "all"            # "all" or "primary"
windows_on = "all"          # each bar lists "all" windows, or those on the "same-monitor"
autohide = false
over_full_screen = false    # show over full-screen apps
combine = "always"          # "always", "when-full" or "never"
taskbar_labels = false      # app names beside the icons
glass_panels = true         # network, sound, quick settings and clock open this app's panels, not Windows' own
own_launcher = false        # the Windows key opens this app's launcher, not Start
web_search = "https://www.bing.com/search?q=%s" # "" turns web search off
clock_format = ""           # such as "HH:mm" or "h:mm:ss tt"; "" follows Windows
size = "standard"           # "standard", "compact" or "touch"
docked = false              # true: attached to the screen edge, not floating
garden = true               # pixel art on the dock's top edge, by season and time of day
shelf = true                # small things standing in the bar's free space
shelf_items = ["chest 26", "crops 138", "can 286", "pumpkin 684"] # a name and a place, 0 to 1000 along the bar
wood_frame = true           # a wooden frame instead of glass, for the bar only
theme = "default"           # a theme's file name, not a path

[glass]
mode = "wallpaper"          # "live", "wallpaper" or "solid"
max_fps = 30                # 5 to 60
on_battery = "wallpaper"    # the mode used on battery power

[preview]
delay_ms = 400              # 0 to 2000

[tray]
show_all = false            # true: no hidden icons
"##;

/// The line the first start wrote while the panels were off by default.
const OLD_PANELS: &str = "glass_panels = false        # network, sound and clock open this app's panels, not Windows' own";

/// Whether the file still has that line, spacing aside: its `false` may be the first start's or a
/// person's, so it is asked about. A `false` written any other way is a person's and stays.
pub fn asks_for_panels(text: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace() && *c != '\u{feff}').collect::<String>();
    let old = bare(OLD_PANELS);
    text.lines().any(|line| bare(line) == old)
}

// ---------- Reading ----------

fn document(text: &str) -> Result<DocumentMut, String> {
    let text = text.trim_start_matches('\u{feff}');
    text.parse::<DocumentMut>().map_err(|e| {
        let line = e.span().map_or(1, |s| text.as_bytes()[..s.start.min(text.len())].iter().filter(|&&b| b == b'\n').count() + 1);
        // A key given twice, or half a line: the line itself names the key.
        let shown = text.lines().nth(line - 1).unwrap_or("").trim();
        let shown: String = shown.chars().take(60).collect();
        format!("line {line}: {} (`{shown}`)", e.message().trim())
    })
}

/// Reads and checks a whole file.
pub fn parse(text: &str) -> Result<Config, String> {
    read(&document(text)?)
}

fn read(doc: &DocumentMut) -> Result<Config, String> {
    let mut c = Config::default();
    for (key, item) in doc.iter() {
        match key {
            "edge" => c.edge = Edge::read(key, item)?,
            "monitors" => c.monitors = Monitors::read(key, item)?,
            "windows_on" => c.windows_on = WindowsOn::read(key, item)?,
            "autohide" => c.autohide = flag(key, item)?,
            "over_full_screen" => c.over_full_screen = flag(key, item)?,
            "combine" => c.combine = Combine::read(key, item)?,
            "taskbar_labels" => c.taskbar_labels = flag(key, item)?,
            "glass_panels" => c.glass_panels = flag(key, item)?,
            "own_launcher" => c.own_launcher = flag(key, item)?,
            "web_search" => c.web_search = checked(key, item, web_search)?,
            "clock_format" => c.clock_format = checked(key, item, clock_format)?,
            "size" => c.size = Size::read(key, item)?,
            "docked" => c.docked = flag(key, item)?,
            "garden" => c.garden = flag(key, item)?,
            "shelf" => c.shelf = flag(key, item)?,
            "shelf_items" => c.shelf_items = shelf_items(key, item)?,
            "wood_frame" => c.wood_frame = flag(key, item)?,
            "theme" => c.theme = checked(key, item, file_name)?,
            "glass" => {
                for (k, item) in table(key, item)?.iter() {
                    let key = &format!("glass.{k}");
                    match k {
                        "mode" => c.glass_mode = glass_mode(key, item)?,
                        "max_fps" => c.glass_max_fps = number(key, item, 5, 60)?,
                        "on_battery" => c.glass_on_battery = glass_mode(key, item)?,
                        _ => return Err(unknown(key)),
                    }
                }
            }
            "preview" => {
                for (k, item) in table(key, item)?.iter() {
                    let key = &format!("preview.{k}");
                    match k {
                        "delay_ms" => c.preview_delay_ms = number(key, item, 0, 2000)?,
                        _ => return Err(unknown(key)),
                    }
                }
            }
            "tray" => {
                for (k, item) in table(key, item)?.iter() {
                    let key = &format!("tray.{k}");
                    match k {
                        "show_all" => c.tray_show_all = flag(key, item)?,
                        _ => return Err(unknown(key)),
                    }
                }
            }
            "pins" => c.pins = Some(pins(item)?),
            _ => return Err(unknown(key)),
        }
    }
    Ok(c)
}

fn unknown(key: &str) -> String {
    format!("`{key}` is not a setting")
}

fn wrong(key: &str, item: &Item, want: &str) -> String {
    format!("`{key}` must be {want}, not a {}", item.type_name())
}

fn text<'a>(key: &str, item: &'a Item) -> Result<&'a str, String> {
    item.as_str().ok_or_else(|| wrong(key, item, "text in quotes"))
}

fn flag(key: &str, item: &Item) -> Result<bool, String> {
    item.as_bool().ok_or_else(|| wrong(key, item, "true or false"))
}

fn number(key: &str, item: &Item, min: u32, max: u32) -> Result<u32, String> {
    let n = item.as_integer().ok_or_else(|| wrong(key, item, "a whole number"))?;
    u32::try_from(n).ok().filter(|n| (min..=max).contains(n)).ok_or_else(|| format!("`{key}` is {n}, but must be from {min} to {max}"))
}

/// The most entries `shelf_items` may hold.
pub const SHELF_MAX: usize = 24;

fn shelf_items(key: &str, item: &Item) -> Result<Vec<(String, u32)>, String> {
    let list = item.as_array().ok_or_else(|| wrong(key, item, "a list of texts"))?;
    if list.len() > SHELF_MAX {
        return Err(format!("`{key}` may hold at most {SHELF_MAX} entries"));
    }
    let entry = |v: &Value| {
        let (name, at) = v.as_str()?.split_once(' ')?;
        let at = at.parse().ok().filter(|n| *n <= 1000)?;
        sprites::SHELF.iter().any(|s| s.0 == name).then(|| (name.to_owned(), at))
    };
    list.iter().map(|v| entry(v).ok_or_else(|| format!("`{key}` has {}, but an entry is a name of {} and a place from 0 to 1000, such as \"pot 20\"", v.to_string().trim(), sprites::SHELF.map(|s| s.0).join(", ")))).collect()
}

/// `shelf_items` as the file has them.
pub fn shelf_entries(items: &[(String, u32)]) -> Vec<String> {
    items.iter().map(|(name, at)| format!("{name} {at}")).collect()
}

fn table<'a>(key: &str, item: &'a Item) -> Result<&'a dyn TableLike, String> {
    item.as_table_like().ok_or_else(|| wrong(key, item, "a table"))
}

fn checked(key: &str, item: &Item, check: impl Fn(&str) -> Result<(), &'static str>) -> Result<String, String> {
    let s = text(key, item)?;
    check(s).map_err(|why| format!("`{key}` {why}"))?;
    Ok(s.to_owned())
}

/// The address is handed to Windows to open: only a web address may pass.
fn web_search(s: &str) -> Result<(), &'static str> {
    let web = s.starts_with("https://") || s.starts_with("http://");
    if s.is_empty() || (web && s.contains("%s") && !s.contains(|c: char| c.is_whitespace() || c.is_control())) { Ok(()) } else { Err("must be a web address with %s where the words go, or \"\"") }
}

fn file_name(s: &str) -> Result<(), &'static str> {
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    let bad = s.is_empty() || s.len() > 100 || s.starts_with('.') || s.ends_with(['.', ' ']) || s.contains(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c));
    if bad || device { Err("must be a plain file name, not a path") } else { Ok(()) }
}

/// A Windows time picture: h, H, m, s and t, separators, and text in single quotes.
fn clock_format(s: &str) -> Result<(), &'static str> {
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '\'' => quoted = !quoted,
            c if c.is_control() || (!quoted && c.is_alphabetic() && !"hHmst".contains(c)) => return Err("may use only h, H, m, s and t, with other words in 'single quotes'"),
            _ => {}
        }
    }
    if quoted || s.chars().count() > 40 { Err("has an open quote or is over 40 characters") } else { Ok(()) }
}

/// Whether a time picture shows seconds, so the clock must be drawn every second.
pub fn shows_seconds(format: &str) -> bool {
    format.split('\'').step_by(2).any(|part| part.contains('s'))
}

fn pins(item: &Item) -> Result<Vec<Pin>, String> {
    let list: Vec<&dyn TableLike> = match item {
        Item::ArrayOfTables(a) => a.iter().map(|t| t as &dyn TableLike).collect(),
        Item::Value(Value::Array(a)) => a.iter().enumerate().map(|(i, v)| v.as_inline_table().map(|t| t as &dyn TableLike).ok_or_else(|| format!("`pins[{}]` must be a table", i + 1))).collect::<Result<_, _>>()?,
        _ => return Err(wrong("pins", item, "a list of tables")),
    };
    list.iter().enumerate().map(|(i, t)| pin(&format!("pins[{}]", i + 1), *t)).collect()
}

fn pin(at: &str, t: &dyn TableLike) -> Result<Pin, String> {
    let (mut name, mut app_id, mut exe, mut link) = (None, None, None, None);
    for (k, item) in t.iter() {
        let key = &format!("{at}.{k}");
        let to = match k {
            "name" => &mut name,
            "app_id" => &mut app_id,
            "exe" => &mut exe,
            "link" => &mut link,
            _ => return Err(unknown(key)),
        };
        *to = Some(text(key, item)?.to_owned());
    }
    Pin::new(name, app_id, exe, link).ok_or_else(|| format!("`{at}` needs a `name`, and an `app_id`, `exe` or `link` to start"))
}

// ---------- Changing ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A setting by its key (`autohide`, `glass.mode`).
    Set(String, Json),
    Pins(Vec<Pin>),
    /// The answer to the question about the panels: nothing unless the file still asks it
    /// (`asks_for_panels`), so a line edited while the box was open wins.
    Panels(bool),
}

/// Applies a change to a file's text, keeping its comments, order and line ends. The result is
/// a valid file, or an error and no change.
pub fn edit(text: &str, change: &Edit) -> Result<(String, Config), String> {
    let mut doc = document(text)?;
    match change {
        Edit::Set(key, v) => set(&mut doc, key, v)?,
        Edit::Pins(p) => set_pins(&mut doc, p),
        Edit::Panels(on) if asks_for_panels(text) => answer_panels(&mut doc, *on)?,
        Edit::Panels(_) => {}
    }
    let config = read(&doc)?;
    let mut out = doc.to_string();
    if text.contains("\r\n") {
        out = out.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    Ok((out, config))
}

fn set(doc: &mut DocumentMut, key: &str, v: &Json) -> Result<(), String> {
    let mut new: Value = match v {
        Json::Bool(b) => (*b).into(),
        Json::String(s) => s.as_str().into(),
        Json::Number(n) if n.is_i64() => n.as_i64().unwrap_or(0).into(),
        Json::Array(a) if a.iter().all(Json::is_string) => Value::Array(a.iter().filter_map(Json::as_str).collect::<Array>()),
        _ => return Err(format!("`{key}` can't be set to {v}")),
    };
    let (table, leaf) = match key.split_once('.') {
        Some((t, leaf)) => (doc.entry(t).or_insert(Item::Table(Table::new())).as_table_like_mut().ok_or_else(|| unknown(key))?, leaf),
        None => (doc.as_table_mut() as &mut dyn TableLike, key),
    };
    match table.get_mut(leaf) {
        // The comment after a value belongs to the value.
        Some(Item::Value(old)) => {
            if let (Value::Array(a), Value::Array(b)) = (&mut *old, &new) {
                set_list(a, b);
                return Ok(());
            }
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        _ => {
            table.insert(leaf, Item::Value(new));
        }
    }
    Ok(())
}

/// Makes the list `a` hold `new`'s strings where it stands. An entry that stays (the same text,
/// or the same first word: a shelf item moved) keeps its lines and comments; the comments of one
/// that goes stay in the file.
fn set_list(a: &mut Array, new: &Array) {
    // Without a last comma, what closes the list is the last entry's own: it belongs to the list.
    if let Some(v) = a.len().checked_sub(1).and_then(|i| a.get_mut(i)) {
        let s = v.decor().suffix().and_then(|s| s.as_str()).unwrap_or("").to_owned();
        if s.contains('\n') {
            v.decor_mut().set_suffix("");
            let end = s + a.trailing().as_str().unwrap_or("");
            a.set_trailing(end);
        }
    }
    let mut old: Vec<Option<Value>> = a.iter().cloned().map(Some).collect();
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let name = |v: &Value| text(v).split(' ').next().unwrap_or("").to_owned();
    let found: Vec<Option<usize>> = {
        let at = |same: &dyn Fn(&Value) -> bool| old.iter().position(|o| o.as_ref().is_some_and(same));
        new.iter().map(|n| at(&|o| text(o) == text(n)).or_else(|| at(&|o| name(o) == name(n)))).collect()
    };
    let prefix = |v: &Value| v.decor().prefix().and_then(|s| s.as_str()).unwrap_or("").to_owned();
    let suffix = |v: &Value| v.decor().suffix().and_then(|s| s.as_str()).unwrap_or("").to_owned();
    // `after` behind `comment`, which must end its line.
    let join = |comment: &str, after: &str| match comment {
        "" => after.to_owned(),
        c if after.starts_with(['\n', '\r']) => format!("{}{after}", c.trim_end()),
        c => format!("{}\n{after}", c.trim_end()),
    };
    let first = a.iter().next().map(prefix);
    // How a new entry is set off, as the last one is.
    let gap = match a.iter().last().map(prefix) {
        Some(p) => p.rfind('\n').map_or(" ".to_owned(), |i| p[i..].to_owned()),
        None => String::new(),
    };
    let mut kept: Vec<Value> = new.iter().zip(&found).map(|(n, i)| match i.and_then(|i| old[i].take()) {
        Some(v) if text(&v) == text(n) => v,
        Some(v) => {
            let mut to = Value::from(text(n));
            *to.decor_mut() = v.decor().clone();
            to
        }
        None => {
            let mut v = Value::from(text(n));
            v.decor_mut().set_prefix(gap.clone());
            v
        }
    }).collect();
    // The comments of the entries that go, in front of what stood after each.
    let mut lost = String::new();
    for (i, v) in a.iter().enumerate() {
        if old[i].is_some() {
            lost += &comments(std::iter::once(v.decor()));
            if suffix(v).contains('#') {
                lost += &suffix(v);
            }
        } else if !lost.is_empty()
            && let Some(k) = found.iter().position(|f| *f == Some(i))
        {
            let p = join(&std::mem::take(&mut lost), &prefix(&kept[k]));
            kept[k].decor_mut().set_prefix(p);
        }
    }
    let mut end = a.trailing().as_str().unwrap_or("").to_owned();
    // A comment after the last entry stays above the ones added behind it.
    if found.last() == Some(&None) && end.contains('#') {
        let at = found.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        let p = format!("{}{}", end.trim_end(), if gap.contains('\n') { gap.as_str() } else { "\n  " });
        kept[at].decor_mut().set_prefix(p);
        end = "\n".to_owned();
    }
    // A comment after an entry without a comma would swallow the comma it now gets.
    for k in 1..kept.len() {
        let s = suffix(&kept[k - 1]);
        if s.contains('#') {
            let p = join(&s, &prefix(&kept[k]));
            kept[k - 1].decor_mut().set_suffix("");
            kept[k].decor_mut().set_prefix(p);
        }
    }
    if let (Some(v), Some(first)) = (kept.first_mut(), first)
        && !prefix(v).contains(['\n', '#'])
    {
        v.decor_mut().set_prefix(first);
    }
    a.clear();
    for v in kept {
        a.push_formatted(v);
    }
    a.set_trailing(join(&lost, &end));
}

/// Sets `glass_panels` with the template's comment, so it is not asked about again.
fn answer_panels(doc: &mut DocumentMut, on: bool) -> Result<(), String> {
    set(doc, "glass_panels", &Json::Bool(on))?;
    if let Some(v) = doc.get_mut("glass_panels").and_then(Item::as_value_mut) {
        let old = v.decor().suffix().and_then(|s| s.as_str()).unwrap_or("");
        let gap = old.split('#').next().unwrap_or("").to_owned();
        v.decor_mut().set_suffix(gap + "# network, sound, quick settings and clock open this app's panels, not Windows' own");
    }
    Ok(())
}

/// Takes the first of `old` that is this pin.
fn take<T>(old: &mut Vec<T>, p: &Pin, read: impl Fn(&T) -> Option<Pin>) -> Option<T> {
    let i = old.iter().position(|t| read(t).as_ref() == Some(p))?;
    Some(old.remove(i))
}

fn fields(p: &Pin) -> impl Iterator<Item = (&'static str, &str)> {
    [("name", Some(p.name.as_str())), ("app_id", p.app_id.as_deref()), ("exe", p.exe.as_deref()), ("link", p.link.as_deref())].into_iter().filter_map(|(k, v)| Some((k, v?)))
}

/// The comments in front of entries that go away, to keep in front of what comes next.
fn comments<'a>(decor: impl Iterator<Item = &'a toml_edit::Decor>) -> String {
    decor.filter_map(|d| d.prefix()?.as_str()).filter(|s| s.contains('#')).collect()
}

/// Makes the file's pins these. A pin that stays keeps its entry, comments included; a comment
/// above a pin that goes stays in the file.
fn set_pins(doc: &mut DocumentMut, pins: &[Pin]) {
    // Pins written as `pins = [{ … }]` stay so.
    if let Some(Item::Value(Value::Array(a))) = doc.get_mut("pins")
        && !a.is_empty()
    {
        let mut old: Vec<Value> = a.iter().cloned().collect();
        let new: Vec<Value> = pins.iter().map(|p| take(&mut old, p, |v| pin("", v.as_inline_table()?).ok()).unwrap_or_else(|| {
            let mut v = Value::InlineTable(fields(p).map(|(k, v)| (k, Value::from(v))).collect::<InlineTable>());
            v.decor_mut().set_prefix("\n  ");
            v
        })).collect();
        let lost = comments(old.iter().map(Value::decor));
        let end = a.trailing().as_str().unwrap_or("").to_owned();
        a.clear();
        for v in new {
            a.push_formatted(v);
        }
        a.set_trailing(lost + &end);
        return;
    }
    let mut old: Vec<Table> = doc.get("pins").and_then(Item::as_array_of_tables).map(|a| a.iter().cloned().collect()).unwrap_or_default();
    // Comments around an empty `pins = []`.
    let mut lead = String::new();
    if let Some((key, Item::Value(v))) = doc.get_key_value("pins") {
        lead = comments(std::iter::once(key.leaf_decor()));
        if let Some(after) = v.decor().suffix().and_then(|s| s.as_str()).filter(|s| s.contains('#')) {
            lead = format!("{lead}{}\n", after.trim());
        }
    }
    let mut new: Vec<Table> = pins.iter().map(|p| take(&mut old, p, |t| pin("", t).ok()).unwrap_or_else(|| {
        let mut t: Table = fields(p).map(|(k, v)| (k, value(v))).collect();
        t.decor_mut().set_prefix("\n");
        t
    })).collect();
    lead += &comments(old.iter().map(Table::decor));
    if let Some(first) = new.first_mut() {
        let own = first.decor().prefix().and_then(|s| s.as_str()).unwrap_or("").to_owned();
        first.decor_mut().set_prefix(lead + &own);
        let mut list = ArrayOfTables::new();
        for mut t in new {
            // In the list's order, not where each stood in the file.
            t.set_position(None);
            list.push(t);
        }
        doc.insert("pins", Item::ArrayOfTables(list));
        if let Some(mut k) = doc.key_mut("pins") {
            k.leaf_decor_mut().clear();
        }
    } else {
        // Written out even when empty: a file without the key gets the taskbar's pins.
        doc.insert("pins", value(Array::new()));
        if let Some(mut k) = doc.key_mut("pins")
            && !lead.is_empty()
        {
            k.leaf_decor_mut().set_prefix(lead);
        }
    }
}

// ---------- Glassbar's settings ----------

/// Glassbar's name for a setting and its value, as this file has them. Other names pass as they
/// are.
pub fn from_glassbar(key: &str, v: Json) -> (String, Json) {
    let key = match key {
        "autoHide" => "autohide",
        "allDisplays" => return ("monitors".into(), if v == Json::Bool(false) { "primary" } else { "all" }.into()),
        "overFullScreen" => "over_full_screen",
        "webSearch" => "web_search",
        "taskbarLabels" => "taskbar_labels",
        "glassPanels" => "glass_panels",
        k => k,
    };
    (key.into(), v)
}

/// A first `config.toml` from `glassbar.json`: its settings and pins, and the apps opened from
/// the launcher (kept elsewhere). A setting that would not be valid keeps its default.
pub fn import(json: &str) -> Result<(String, Config, Vec<String>), String> {
    let old: Json = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut text = TEMPLATE.to_owned();
    let mut config = parse(&text)?;
    let mut apply = |change: Edit| {
        if let Ok(done) = edit(&text, &change) {
            (text, config) = done;
        }
    };
    for (k, v) in old.get("settings").and_then(Json::as_object).into_iter().flatten() {
        if matches!(k.as_str(), "autoHide" | "allDisplays" | "overFullScreen" | "webSearch" | "glassPanels") {
            let (k, v) = from_glassbar(k, v.clone());
            apply(Edit::Set(k, v));
        }
    }
    let pins: Vec<Pin> = old.get("pins").and_then(Json::as_array).into_iter().flatten().filter_map(Pin::from_json).collect();
    // Glassbar marks that it took the taskbar's pins; without the mark they are still to come.
    if !pins.is_empty() || old.get("imported") == Some(&Json::Bool(true)) {
        apply(Edit::Pins(pins));
    }
    let recent = old.get("recent").and_then(Json::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    Ok((text, config, recent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pin(name: &str) -> Pin {
        Pin { name: name.into(), app_id: Some(format!("{name}.App")), ..Default::default() }
    }

    #[test]
    fn the_first_file_and_an_empty_one_are_the_defaults() {
        assert_eq!(parse(TEMPLATE), Ok(Config::default()));
        assert_eq!(parse(""), Ok(Config::default()));
    }

    const OLD_PANELS: &str = "glass_panels = false        # network, sound and clock open this app's panels, not Windows' own";
    const NEW_COMMENT: &str = "# network, sound, quick settings and clock open this app's panels, not Windows' own";

    #[test]
    fn the_garden_is_on_until_switched_off_and_comments_stay() {
        assert!(parse("edge = \"top\"").unwrap().garden);
        let (text, c) = edit("garden = true # mine\n", &Edit::Set("garden".into(), json!(false))).unwrap();
        assert_eq!((text.as_str(), c.garden), ("garden = false # mine\n", false));
    }

    #[test]
    fn panels_are_on_by_default() {
        assert!(Config::default().glass_panels);
        assert!(parse(TEMPLATE).unwrap().glass_panels && parse("edge = \"top\"").unwrap().glass_panels);
        assert!(TEMPLATE.contains(NEW_COMMENT));
    }

    #[test]
    fn panels_are_asked_about_only_for_the_first_starts_own_line() {
        assert!(asks_for_panels(OLD_PANELS));
        assert!(asks_for_panels(&format!("\u{feff}edge = \"top\"\r\n{OLD_PANELS}\r\n")));
        assert!(asks_for_panels("  glass_panels=false #network, sound and clock open this app's panels, not Windows' own"));
        for text in [
            "",
            TEMPLATE,
            "glass_panels = false",
            "glass_panels = false        # mine",
            "glass_panels = true        # network, sound and clock open this app's panels, not Windows' own",
            "# glass_panels = false        # network, sound and clock open this app's panels, not Windows' own",
        ] {
            assert!(!asks_for_panels(text), "{text}");
        }
    }

    #[test]
    fn either_answer_about_panels_stops_the_question_and_keeps_the_rest() {
        let text = format!("# top\r\nedge = \"top\" # why\r\n{OLD_PANELS}\r\nautohide = true\r\n");
        for yes in [true, false] {
            let (t, c) = edit(&text, &Edit::Panels(yes)).unwrap();
            assert_eq!(c.glass_panels, yes);
            assert!(!asks_for_panels(&t), "{t}");
            assert_eq!(t, text.replace(OLD_PANELS, &format!("glass_panels = {yes}        {NEW_COMMENT}")));
        }
    }

    #[test]
    fn an_answer_never_overrides_a_line_a_person_wrote_about_panels() {
        for text in ["glass_panels = false\n", "glass_panels = false # no\n", "glass_panels = true\n", "edge = \"top\"\n"] {
            assert_eq!(edit(text, &Edit::Panels(true)).unwrap().0, text);
        }
    }

    #[test]
    fn glassbars_panels_setting_comes_over_and_is_not_asked_about() {
        for on in [true, false] {
            let (text, c, _) = import(&format!("{{\"settings\":{{\"glassPanels\":{on}}}}}")).unwrap();
            assert_eq!((c.glass_panels, asks_for_panels(&text)), (on, false));
        }
    }

    #[test]
    fn the_shelf_keeps_its_items_through_the_switch_and_takes_only_known_ones() {
        let c = parse("edge = \"top\"").unwrap();
        assert_eq!((c.shelf, shelf_entries(&c.shelf_items)), (true, ["chest 26", "crops 138", "can 286", "pumpkin 684"].map(String::from).to_vec()));
        let (text, c) = edit("shelf = true # s\nshelf_items = [\"pot 0\"] # mine\n", &Edit::Set("shelf".into(), json!(false))).unwrap();
        assert_eq!((c.shelf, c.shelf_items.len()), (false, 1));
        let (text, c) = edit(&text, &Edit::Set("shelf_items".into(), json!(["cat 1000", "hen 5"]))).unwrap();
        assert_eq!(text, "shelf = false # s\nshelf_items = [\"cat 1000\", \"hen 5\"] # mine\n");
        assert_eq!(c.shelf_items, [("cat".to_owned(), 1000), ("hen".to_owned(), 5)]);
        assert_eq!(parse("shelf_items = []").unwrap().shelf_items, []);
        for bad in ["\"pot\"", "\"pot 1001\"", "\"pot -1\"", "\"dog 5\"", "\"pot  5\"", "5"] {
            let e = parse(&format!("shelf_items = [{bad}]")).unwrap_err();
            assert!(e.contains("`shelf_items`") && e.contains(bad), "{e}");
        }
        assert!(parse(&format!("shelf_items = [{}]", "\"pot 1\",".repeat(25))).is_err());
        assert!(parse("shelf_items = \"pot 1\"").is_err() && parse("shelf = []").is_err());
    }

    #[test]
    fn a_hand_written_shelf_keeps_its_lines_and_comments() {
        let set = |text: &str, items: &[&str]| edit(text, &Edit::Set("shelf_items".into(), json!(items))).unwrap().0;
        let hand = "shelf_items = [\n  # by the start button\n  \"chest 26\", # seeds\n  # the field\n  'crops 138',\n  \"can 286\" # water\n] # mine\n";
        // One goes, one is added, one moves.
        assert_eq!(set(hand, &["chest 26", "can 286"]), "shelf_items = [\n  # by the start button\n  \"chest 26\", # seeds\n  # the field\n  \"can 286\" # water\n] # mine\n");
        assert_eq!(set(hand, &["chest 26", "crops 138", "can 286", "hen 5"]), "shelf_items = [\n  # by the start button\n  \"chest 26\", # seeds\n  # the field\n  'crops 138',\n  \"can 286\", # water\n  \"hen 5\"\n] # mine\n");
        assert_eq!(set(hand, &["chest 900", "crops 138", "can 286"]), hand.replace("chest 26", "chest 900"));
        // With a comma after the last one, and with everything gone.
        let comma = "shelf_items = [\r\n  \"pot 1\", # a\r\n  \"hen 2\", # b\r\n]\r\n";
        assert_eq!(set(comma, &["pot 1", "hen 2", "cat 3"]), "shelf_items = [\r\n  \"pot 1\", # a\r\n  \"hen 2\", # b\r\n  \"cat 3\",\r\n]\r\n");
        for gone in [set(comma, &[]), set(hand, &[])] {
            assert!(gone.contains("# a") || gone.contains("# water"), "{gone}");
            assert_eq!(parse(&gone).unwrap().shelf_items, []);
            assert!(parse(&set(&gone, &["cat 3"])).unwrap().shelf_items.len() == 1);
        }
        // One line stays one line.
        assert_eq!(set("shelf_items = [\"pot 1\", \"hen 2\"]\n", &["hen 2", "cat 3"]), "shelf_items = [\"hen 2\", \"cat 3\"]\n");
    }

    #[test]
    fn the_wooden_frame_is_on_unless_switched_off() {
        assert!(parse("theme = \"default\"").unwrap().wood_frame);
        let (text, c) = edit("wood_frame = true # mine\n", &Edit::Set("wood_frame".into(), json!(false))).unwrap();
        assert_eq!((text.as_str(), c.wood_frame), ("wood_frame = false # mine\n", false));
    }

    #[test]
    fn errors_name_the_key() {
        for (text, key) in [
            ("edge = \"left\"", "`edge`"),
            ("edgee = \"top\"", "`edgee`"),
            ("autohide = 1", "`autohide`"),
            ("docked = \"yes\"", "`docked`"),
            ("[glass]\nmax_fps = 4", "`glass.max_fps`"),
            ("[glass]\nmax_fps = 61", "`glass.max_fps`"),
            ("[glass]\nmax_fps = 30.5", "`glass.max_fps`"),
            ("[glass]\nfps = 30", "`glass.fps`"),
            ("glass = 3", "`glass`"),
            ("[preview]\ndelay_ms = -1", "`preview.delay_ms`"),
            ("[preview]\ndelay_ms = 2001", "`preview.delay_ms`"),
            ("[tray]\nall = true", "`tray.all`"),
            ("web_search = \"calc.exe %s\"", "`web_search`"),
            ("clock_format = \"hh:mm x\"", "`clock_format`"),
            ("clock_format = \"hh 'o\"", "`clock_format`"),
            ("[[pins]]\nname = \"A\"", "`pins[1]`"),
            ("[[pins]]\nname = \"A\"\nexe = \"a\"\nargs = \"b\"", "`pins[1].args`"),
            ("pins = [1]", "`pins[1]`"),
            ("size = \"standard\"\n\nsize = \"touch\"", "size"),
            ("size = \"standard\"\nedge = ", "line 2"),
        ] {
            let e = parse(text).unwrap_err();
            assert!(e.contains(key), "{text}: {e}");
        }
    }

    #[test]
    fn a_theme_is_never_a_path() {
        for bad in ["", "..", "../x", r"a\\b", "c:x", "/etc/x", "x.", "nul", "COM1.toml", ".hidden"] {
            assert!(parse(&format!("theme = \"{bad}\"")).unwrap_err().contains("`theme`"), "{bad}");
        }
        for good in ["deep-sea", "Deep Sea.toml", "kính", "common"] {
            assert_eq!(parse(&format!("theme = \"{good}\"")).unwrap().theme, good);
        }
    }

    #[test]
    fn seconds_are_seen_outside_quotes_only() {
        assert!(shows_seconds("h:mm:ss tt"));
        assert!(!shows_seconds("HH 'hours' mm"));
        assert!(!shows_seconds(""));
    }

    #[test]
    fn changing_a_setting_keeps_its_comment_and_adds_missing_ones() {
        let (t, c) = edit(TEMPLATE, &Edit::Set("glass.mode".into(), json!("solid"))).unwrap();
        assert_eq!(c.glass_mode, GlassMode::Solid);
        assert_eq!(t, TEMPLATE.replace("mode = \"wallpaper\" ", "mode = \"solid\" "));
        let (t, c) = edit("# mine\n[tray]\nshow_all = true # all\n", &Edit::Set("autohide".into(), json!(true))).unwrap();
        assert!(c.autohide && c.tray_show_all && t.contains("# mine") && t.contains("# all"), "{t}");
        let (_, c) = edit("", &Edit::Set("preview.delay_ms".into(), json!(0))).unwrap();
        assert_eq!(c.preview_delay_ms, 0);
        assert!(edit("", &Edit::Set("glass.max_fps".into(), json!(99))).is_err());
        assert!(edit("", &Edit::Set("nothing".into(), json!(1))).is_err());
    }

    #[test]
    fn pin_edits_keep_comments_order_and_the_rest() {
        let text = "# top\nedge = \"top\" # why\n\n# my pins\n[[pins]]\nname = \"A\" # first\napp_id = \"A.App\"\n\n# about B\n[[pins]]\nname = \"B\"\napp_id = \"B.App\"\n\n# glass\n[glass]\nmax_fps = 60 # smooth\n# the end\n";
        let all = ["# top", "# why", "# my pins", "# about B", "# glass", "# smooth", "# the end"];
        let steps: [&[&str]; 6] = [&["B", "A"], &["B", "A", "C"], &["C"], &[], &["D"], &["D", "A"]];
        let mut t = text.to_owned();
        for step in steps {
            let want: Vec<Pin> = step.iter().map(|n| pin(n)).collect();
            let (next, c) = edit(&t, &Edit::Pins(want.clone())).unwrap();
            assert_eq!(c.pins, Some(want.clone()), "{next}");
            assert_eq!(parse(&next).unwrap(), c, "{next}");
            assert_eq!((c.edge, c.glass_max_fps), (Edge::Top, 60));
            for comment in all {
                assert_eq!(next.matches(comment).count(), 1, "{step:?} {comment}:\n{next}");
            }
            assert_eq!(next.contains("# first"), step.contains(&"A") && t.contains("# first"));
            t = next;
        }
        let same = Edit::Pins(vec![pin("A"), pin("B")]);
        assert_eq!(edit(text, &same).unwrap().0, text, "nothing to change, nothing changed");
    }

    #[test]
    fn inline_pins_stay_inline_with_their_comments() {
        let text = "pins = [\n  # one\n  { name = \"A\", app_id = \"A.App\" },\n  # two\n  { name = \"B\", app_id = \"B.App\" }, # after\n]\n";
        for names in [&["B"][..], &["A", "C"], &["B", "A"], &[]] {
            let want: Vec<Pin> = names.iter().map(|n| pin(n)).collect();
            let (t, c) = edit(text, &Edit::Pins(want.clone())).unwrap();
            assert_eq!(c.pins, Some(want));
            assert_eq!(parse(&t).unwrap(), c);
            for comment in ["# one", "# two", "# after"] {
                assert!(t.contains(comment), "{comment}:\n{t}");
            }
        }
    }

    #[test]
    fn line_ends_stay_as_they_were() {
        let (t, _) = edit("edge = \"top\"\r\n", &Edit::Pins(vec![pin("A")])).unwrap();
        assert_eq!(t.matches('\n').count(), t.matches("\r\n").count());
    }

    #[test]
    fn glassbar_settings_and_pins_come_over() {
        let old = json!({
            "settings": { "autoHide": true, "allDisplays": false, "launchAtLogin": true, "webSearch": "calc.exe", "other": 1 },
            "pins": [{ "name": "Calc", "appId": "Calc!App" }, { "name": "broken" }],
            "recent": ["Calc!App"], "imported": true
        });
        let (text, c, recent) = import(&format!("\u{feff}{old}")).unwrap();
        assert_eq!(parse(&text).unwrap(), c);
        assert!(c.autohide && !c.over_full_screen);
        assert_eq!(c.monitors, Monitors::Primary);
        assert_eq!(c.web_search, Config::default().web_search);
        assert_eq!(c.pins.as_ref().map(Vec::len), Some(1));
        assert_eq!(recent, ["Calc!App"]);
        assert_eq!(import("{\"pins\":[]}").unwrap().1.pins, None, "the taskbar's pins are still to come");
        assert_eq!(import("{\"pins\":[],\"imported\":true}").unwrap().1.pins, Some(vec![]));
        assert!(import("{ not json").is_err());
    }
}
