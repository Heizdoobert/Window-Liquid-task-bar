//! `%APPDATA%\liquid-taskbar`: the settings and pins in `config.toml` (see `config`), and the
//! apps opened from the launcher in `state.json`. A `glassbar.json` from Glassbar is read once,
//! when there is no `config.toml` yet, and never written.
//!
//! The user edits `config.toml` too: a change here is made to the file as it is on disk, and a
//! file with a mistake in it is left alone.

use crate::config::{self, Config, Edit};
use liquid_look::themes::Themes;
use crate::pins::Pin;
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What `reload` found.
#[derive(Clone, Debug, PartialEq)]
pub enum Reload {
    Same,
    Changed,
    /// The file has a mistake: the settings stay as they were. A message for the user.
    Bad(String),
}

type Read = Arc<Mutex<Option<(String, Result<Config, String>)>>>;

pub struct Store {
    file: PathBuf,
    config: Config,
    /// The text `config` came from, with the changes made since.
    text: String,
    /// The file as last read or written.
    disk: Option<String>,
    disk_pins: Option<Vec<Pin>>,
    /// Changes not written yet.
    edits: Vec<Edit>,
    /// The file could not be used at the start: its pins are unknown.
    broken: bool,
    problem: Option<String>,
    recent: Vec<String>,
    recent_dirty: bool,
    /// What the watching thread read last.
    read: Read,
    /// `config` under Glassbar's names ("settings", "pins", "recent").
    pub data: Map<String, Value>,
}

/// The file's text; None when there is no file.
fn read(file: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes a whole file or nothing: a temp file beside it takes its place.
fn write(file: &Path, text: &str) -> io::Result<()> {
    // A link (settings kept in another folder) stays a link.
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = file.clone().into_os_string();
    tmp.push(".tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    // On the disk before the name moves: a power cut leaves the old file or the new one.
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, &file)
}

fn mistake(why: &str) -> String {
    format!("config.toml has a mistake: {why}. The last good settings stay in use.")
}

impl Store {
    pub fn open(dir: &Path) -> Store {
        let file = dir.join("config.toml");
        let mut s = Store {
            file,
            config: Config::default(),
            text: config::TEMPLATE.into(),
            disk: None,
            disk_pins: None,
            edits: Vec::new(),
            broken: false,
            problem: None,
            recent: Vec::new(),
            recent_dirty: false,
            read: Read::default(),
            data: Map::new(),
        };
        if let Ok(Some(t)) = read(&dir.join("state.json"))
            && let Ok(v) = serde_json::from_str::<Value>(&t)
        {
            s.recent = v.get("recent").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        }
        match read(&s.file) {
            Ok(Some(text)) => {
                match config::parse(&text) {
                    Ok(c) => (s.config, s.text) = (c, text.clone()),
                    Err(e) => {
                        s.broken = true;
                        s.problem = Some(mistake(&e));
                    }
                }
                s.disk = Some(text);
            }
            Ok(None) => s.first_start(dir),
            Err(e) => {
                s.broken = true;
                s.problem = Some(format!("config.toml can't be read: {e}"));
            }
        }
        s.disk_pins = s.config.pins.clone();
        s.show();
        s
    }

    /// Takes the settings' theme from the `themes` folder beside `config.toml`; what to tell
    /// the user when it could not be taken.
    pub fn load_theme(&self, themes: &mut Themes) -> Option<String> {
        themes.load(&self.config.theme, |name| {
            let file = self.file.with_file_name("themes").join(name);
            match read(&file) {
                Ok(Some(text)) => Ok(text),
                Ok(None) => Err("there is no such file in the themes folder".into()),
                Err(e) => Err(e.to_string()),
            }
        })
    }

    /// No `config.toml`: Glassbar's settings if it was used here, else the defaults.
    fn first_start(&mut self, dir: &Path) {
        let beside = dir.parent().unwrap_or(dir).join("glassbar").join("glassbar.json");
        let old = [dir.join("glassbar.json"), beside].iter().find_map(|f| read(f).transpose());
        match old.map(|r| r.map_err(|e| e.to_string()).and_then(|t| config::import(&t))) {
            Some(Ok((text, config, recent))) => {
                (self.text, self.config) = (text, config);
                self.recent_dirty = !recent.is_empty();
                self.recent = recent;
            }
            Some(Err(e)) => self.problem = Some(format!("Glassbar's settings can't be read, so the defaults are used: {e}")),
            None => {}
        }
        match write(&self.file, &self.text) {
            Ok(()) => self.disk = Some(self.text.clone()),
            Err(e) => self.problem = Some(format!("config.toml can't be written: {e}")),
        }
    }

    /// Brings `data` up to `config`.
    fn show(&mut self) {
        let c = &self.config;
        let pins: Vec<Value> = c.pins.iter().flatten().map(Pin::to_json).collect();
        let v = json!({
            "settings": {
                "autoHide": c.autohide,
                "allDisplays": c.monitors == config::Monitors::All,
                "overFullScreen": c.over_full_screen,
                "webSearch": c.web_search,
                "taskbarLabels": c.taskbar_labels,
                "glassPanels": c.glass_panels,
            },
            "pins": pins,
            "recent": self.recent,
        });
        if let Value::Object(m) = v {
            self.data = m;
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Something to tell the user, once: a mistake in the file, or a change that was not saved.
    pub fn take_problem(&mut self) -> Option<String> {
        self.problem.take()
    }

    pub fn setting(&self, key: &str) -> Option<&Value> {
        self.data.get("settings")?.get(key)
    }
    pub fn flag(&self, key: &str) -> bool {
        self.setting(key).and_then(Value::as_bool).unwrap_or(false)
    }
    /// Changes a setting, by its key in `config.toml` ("glass.mode") or Glassbar's name for it.
    /// A value the setting can't have is a problem to show, and no change.
    pub fn set(&mut self, key: &str, value: Value) {
        let (key, value) = config::from_glassbar(key, value);
        self.change(Edit::Set(key, value));
    }
    fn change(&mut self, e: Edit) {
        match config::edit(&self.text, &e) {
            Ok((text, config)) => {
                (self.text, self.config) = (text, config);
                self.edits.push(e);
                self.show();
            }
            Err(why) => self.problem = Some(why),
        }
    }
    /// A list: `pins` or `recent`.
    pub fn list(&self, key: &str) -> Vec<Value> {
        self.data.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
    }
    pub fn set_list(&mut self, key: &str, list: Vec<Value>) {
        match key {
            "pins" => self.change(Edit::Pins(list.iter().filter_map(Pin::from_json).collect())),
            "recent" => {
                self.recent = list.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
                self.recent_dirty = true;
                self.show();
            }
            _ => {}
        }
    }
    /// `imported`: the taskbar's pins were taken over, so the file has pins of its own (or is
    /// broken, and may have). Other names are false.
    pub fn top_flag(&self, key: &str) -> bool {
        key == "imported" && (self.broken || self.config.pins.is_some())
    }
    pub fn set_top(&mut self, key: &str, value: Value) {
        if key == "imported" && value == Value::Bool(true) && !self.top_flag(key) {
            self.change(Edit::Pins(Vec::new()));
        }
    }

    /// Writes what changed. A change that can't go into the file is a problem to show; it stays
    /// in use until the next start or reload.
    pub fn flush(&mut self) {
        if self.recent_dirty {
            let text = json!({ "recent": self.recent }).to_string();
            self.recent_dirty = write(&self.file.with_file_name("state.json"), &text).is_err();
        }
        if self.edits.is_empty() {
            return;
        }
        let on_disk = match read(&self.file) {
            Ok(t) => t,
            Err(e) => {
                self.problem = Some(format!("That change was not saved: config.toml can't be read: {e}"));
                return;
            }
        };
        // Deleted: made again from what is in use.
        let base = on_disk.clone().unwrap_or_else(|| self.text.clone());
        let mut config = match config::parse(&base) {
            Ok(c) => c,
            Err(e) => {
                self.edits.clear();
                self.problem = Some(format!("That change was not saved: config.toml has a mistake: {e}."));
                return;
            }
        };
        let mut text = base;
        // The list of pins is written whole: over pins the user edited meanwhile it would undo
        // their edit. Theirs stays, and the reload that follows shows it.
        let moved = on_disk.is_some() && config.pins != self.disk_pins;
        for e in &self.edits {
            if moved && matches!(e, Edit::Pins(_)) {
                self.problem = Some("That change to the pins was not saved: config.toml was edited at the same time.".into());
                continue;
            }
            match config::edit(&text, e) {
                Ok(done) => (text, config) = done,
                Err(why) => self.problem = Some(format!("That change was not saved: {why}")),
            }
        }
        if on_disk.as_ref() != Some(&text)
            && let Err(e) = write(&self.file, &text)
        {
            // Tried again with the next change, or on quitting.
            self.problem = Some(format!("That change was not saved: config.toml can't be written: {e}"));
            return;
        }
        self.edits.clear();
        if !moved {
            self.disk_pins = config.pins;
        }
        // With an edit of the user's in it, `disk` stays behind, so `reload` reports it.
        if on_disk == self.disk || on_disk.is_none() {
            self.disk = Some(text.clone());
            self.text = text;
        }
    }

    /// Takes what the watching thread read. The file wins over changes not saved yet.
    pub fn reload(&mut self) -> Reload {
        let Some((text, result)) = self.read.lock().ok().and_then(|mut r| r.take()) else { return Reload::Same };
        if self.disk.as_ref() == Some(&text) {
            return Reload::Same;
        }
        self.disk = Some(text.clone());
        match result {
            Ok(c) => {
                self.edits.clear();
                self.broken = false;
                self.problem = None;
                self.text = text;
                self.disk_pins = c.pins.clone();
                let changed = c != self.config;
                self.config = c;
                self.show();
                if changed { Reload::Changed } else { Reload::Same }
            }
            Err(e) => Reload::Bad(mistake(&e)),
        }
    }

    /// Starts the thread that reads the file when it changes. `notify` runs on that thread: it
    /// should post `WM_CONFIG`. Waiting costs nothing: Windows wakes the thread.
    #[cfg(windows)]
    pub fn watch(&self, notify: impl Fn() + Send + 'static) {
        let (file, out, mut last) = (self.file.clone(), self.read.clone(), self.disk.clone());
        let _ = std::thread::Builder::new().name("config".into()).spawn(move || {
            let changes = watch::Changes::of(file.parent().unwrap_or(&file));
            loop {
                let again = look(&file, &mut last, &out, &notify);
                changes.wait(again);
            }
        });
    }
}

/// Reads the file; if it is not as it was, checks it, leaves it in `out` and tells. True when
/// it could not be read now and is worth another look.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn look(file: &Path, last: &mut Option<String>, out: &Read, notify: &impl Fn()) -> bool {
    let (text, result) = match read(file) {
        Ok(Some(t)) => {
            let r = config::parse(&t);
            (t, r)
        }
        // Gone (an editor may be about to put a new one in its place): nothing changes.
        Ok(None) => return false,
        Err(e) if e.kind() == io::ErrorKind::InvalidData => (String::from("\0"), Err("it is not UTF-8 text".into())),
        // Held by the program writing it.
        Err(_) => return true,
    };
    if last.as_ref() != Some(&text) {
        *last = Some(text.clone());
        if let Ok(mut o) = out.lock() {
            *o = Some((text, result));
        }
        notify();
    }
    false
}

#[cfg(windows)]
mod watch {
    use std::path::Path;
    use std::time::Duration;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification};
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    use windows::core::HSTRING;

    /// Windows' notice that a file in a folder changed.
    pub struct Changes(Option<HANDLE>);

    impl Changes {
        pub fn of(dir: &Path) -> Changes {
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
            // SAFETY: the path lives until the call returns; the handle is closed on drop.
            Changes(unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, what) }.ok())
        }

        /// Waits for a change, then until none came for 200 ms: editors write in steps.
        /// `soon`: at most a second.
        pub fn wait(&self, soon: bool) {
            let Some(h) = self.0 else {
                // Not every network folder can tell.
                std::thread::sleep(Duration::from_secs(2));
                return;
            };
            let mut ms = if soon { 1000 } else { INFINITE };
            // SAFETY: a handle this struct owns.
            unsafe {
                while WaitForSingleObject(h, ms) == WAIT_OBJECT_0 {
                    if FindNextChangeNotification(h).is_err() {
                        std::thread::sleep(Duration::from_secs(2));
                        return;
                    }
                    ms = 200;
                }
            }
        }
    }

    impl Drop for Changes {
        fn drop(&mut self) {
            if let Some(h) = self.0 {
                // SAFETY: closes the handle made in `of`.
                let _ = unsafe { FindCloseChangeNotification(h) };
            }
        }
    }
}

/// `%APPDATA%\liquid-taskbar`: the only place that says where the data is. A `taskbar.txt` left in
/// Glassbar's folder is brought along first, so whoever hides the taskbar or gives it back sees it.
/// Not in a QA run.
pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("liquid-taskbar");
    #[cfg(windows)]
    if !crate::qa() && !running() {
        bring_taskbar_file(&dir);
    }
    dir
}

/// Brings Glassbar's `taskbar.txt` along to `dir`. Only when no older Glassbar runs.
#[cfg(windows)]
pub fn bring_taskbar_file(dir: &Path) {
    let old = dir.with_file_name("glassbar").join("taskbar.txt");
    if let Err(e) = carry_over(&old, &dir.join("taskbar.txt")) {
        // Still in the old folder: tried again the next time.
        crate::log(&format!("taskbar.txt was not carried over: {e}"));
    }
}

/// Whether a dock is up. If it is a Glassbar from before the folder changed, it still needs its
/// `taskbar.txt`, or it would leave the taskbar hidden when it quits.
#[cfg(windows)]
fn running() -> bool {
    use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    // SAFETY: opens the mutex `host::run` holds, by name, and closes it again.
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, windows::core::w!("Local\\Glassbar")).map(|h| CloseHandle(h)) } {
        Ok(_) => true,
        // Any other error, such as access denied: one started as administrator has it.
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}

/// Moves the taskbar's saved setting from the `old` file to the `new` one. The old file goes only
/// once the new one is on the disk.
pub fn carry_over(old: &Path, new: &Path) -> io::Result<()> {
    let Some(from) = read(old)? else { return Ok(()) };
    let state = |t: &str| t.trim().parse::<u32>().ok();
    let better = match read(new)?.map(|t| state(&t)) {
        None => true,
        // Both: a hidden taskbar is on auto-hide (1), so the one saved second says that whatever
        // the user had. One that says otherwise is the user's own.
        Some(have) => state(&from).is_some_and(|s| have.is_none_or(|h| h & 1 != 0 && s & 1 == 0)),
    };
    if better {
        write(new, &from)?;
    }
    std::fs::remove_file(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty `liquid-taskbar` folder in a folder of its own.
    fn dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("liquid-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("liquid-taskbar");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn pin(name: &str) -> Value {
        json!({ "name": name, "appId": format!("{name}.App") })
    }
    fn on_disk(s: &Store) -> String {
        std::fs::read_to_string(&s.file).unwrap()
    }
    /// The watching thread's turn, then the UI's.
    fn changed(s: &mut Store) -> Reload {
        let mut last = None;
        look(&s.file, &mut last, &s.read, &|| ());
        s.reload()
    }

    #[test]
    fn the_settings_theme_comes_from_the_themes_folder() {
        let d = dir("theme");
        std::fs::write(d.join("config.toml"), "theme = \"wide\"").unwrap();
        let s = Store::open(&d);
        let mut themes = Themes::default();
        assert!(s.load_theme(&mut themes).unwrap().contains("wide.toml"));
        std::fs::create_dir(d.join("themes")).unwrap();
        std::fs::write(d.join("themes").join("wide.toml"), "[size.standard]\nbar = 52").unwrap();
        assert_eq!(s.load_theme(&mut themes), None);
        assert_eq!(themes.current().size.standard.bar, 52.0);
    }

    #[test]
    fn first_start_writes_the_file_and_waits_for_the_taskbars_pins() {
        let d = dir("first");
        let mut s = Store::open(&d);
        assert_eq!(on_disk(&s), config::TEMPLATE);
        assert!(!s.top_flag("imported") && s.flag("allDisplays") && !s.flag("autoHide"));
        s.set_top("imported", Value::Bool(true));
        s.flush();
        assert!(Store::open(&d).top_flag("imported"), "no pins is a choice too");
    }

    #[test]
    fn glassbar_is_read_once_and_left_alone() {
        let d = dir("import");
        let old = d.parent().unwrap().join("glassbar");
        std::fs::create_dir_all(&old).unwrap();
        let json = json!({ "settings": { "autoHide": true }, "pins": [pin("A")], "recent": ["A.App"], "imported": true }).to_string();
        std::fs::write(old.join("glassbar.json"), &json).unwrap();
        let mut s = Store::open(&d);
        assert!(s.flag("autoHide") && s.top_flag("imported"));
        assert_eq!((s.list("pins"), s.list("recent")), (vec![pin("A")], vec![json!("A.App")]));
        s.set("autoHide", Value::Bool(false));
        s.flush();
        let s = Store::open(&d);
        assert!(!s.flag("autoHide"), "not read a second time");
        assert_eq!(s.list("recent"), [json!("A.App")]);
        assert_eq!(std::fs::read_to_string(old.join("glassbar.json")).unwrap(), json);
        assert_eq!(std::fs::read_dir(&old).unwrap().count(), 1);
    }

    #[test]
    fn the_saved_taskbar_setting_is_never_lost() {
        let new = dir("taskbar").join("taskbar.txt");
        let old = new.parent().unwrap().with_file_name("glassbar").join("taskbar.txt");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        // In the old folder, in the new one; what is kept.
        for (was, have, want) in [
            (Some("0"), None, Some("0")),
            (Some("3"), None, Some("3")),
            (Some("?"), None, Some("?")),
            (None, Some("0"), Some("0")),
            (None, None, None),
            (Some("0"), Some("1"), Some("0")),
            (Some("1"), Some("2"), Some("2")),
            (Some("1"), Some("1"), Some("1")),
            (Some("?"), Some("1"), Some("1")),
            (Some("1"), Some(""), Some("1")),
        ] {
            for (file, text) in [(&old, was), (&new, have)] {
                let _ = std::fs::remove_file(file);
                if let Some(t) = text {
                    std::fs::write(file, t).unwrap();
                }
            }
            carry_over(&old, &new).unwrap();
            assert_eq!(read(&new).unwrap().as_deref(), want, "{was:?} {have:?}");
            assert!(!old.exists());
        }
        // It can't be written: the old one stays, for the next time.
        std::fs::write(&old, "0").unwrap();
        let blocked = old.join("no folder").join("taskbar.txt");
        assert!(carry_over(&old, &blocked).is_err());
        assert_eq!(read(&old).unwrap().as_deref(), Some("0"));
    }

    #[test]
    fn a_bad_reload_keeps_the_settings_and_a_good_one_wins() {
        let mut s = Store::open(&dir("reload"));
        s.set("autoHide", Value::Bool(true));
        s.flush();
        assert_eq!(changed(&mut s), Reload::Same, "its own write");
        std::fs::write(&s.file, "autohide = 7").unwrap();
        let Reload::Bad(why) = changed(&mut s) else { panic!() };
        assert!(why.contains("`autohide`") && s.flag("autoHide"));
        // Nothing is written over the mistake.
        s.set("overFullScreen", Value::Bool(true));
        s.flush();
        assert_eq!(on_disk(&s), "autohide = 7");
        assert!(s.take_problem().is_some_and(|p| p.contains("not saved")));
        std::fs::write(&s.file, "size = \"touch\"").unwrap();
        assert_eq!(changed(&mut s), Reload::Changed);
        assert_eq!(s.config().size, config::Size::Touch);
        assert!(!s.flag("autoHide") && !s.flag("overFullScreen"));
    }

    #[test]
    fn a_broken_file_at_the_start_is_not_written_over() {
        let d = dir("broken");
        let text = "edgy = 1\n[[pins]]\nname = \"A\"\nexe = \"a\"\n";
        std::fs::write(d.join("config.toml"), text).unwrap();
        let mut s = Store::open(&d);
        assert!(s.take_problem().is_some_and(|p| p.contains("`edgy`")));
        assert!(s.top_flag("imported"), "its pins are not replaced by the taskbar's");
        s.set_list("pins", vec![pin("B")]);
        s.flush();
        assert_eq!(on_disk(&s), text);
    }

    #[test]
    fn changes_go_into_the_file_as_the_user_left_it() {
        let mut s = Store::open(&dir("both"));
        s.set_list("pins", vec![pin("A")]);
        s.flush();
        // Edited, and not reloaded yet.
        let edited = on_disk(&s).replace("edge = \"bottom\"", "edge = \"top\"") + "# mine\n";
        std::fs::write(&s.file, &edited).unwrap();
        s.set("autoHide", Value::Bool(true));
        s.set_list("pins", vec![pin("A"), pin("B")]);
        s.flush();
        assert_eq!(s.take_problem(), None);
        assert!(on_disk(&s).contains("# mine"));
        assert_eq!(changed(&mut s), Reload::Changed);
        assert_eq!(s.config().edge, config::Edge::Top);
        assert!(s.flag("autoHide") && s.list("pins").len() == 2);
        // Pins edited on both sides: the user's stay.
        let edited = on_disk(&s) + "\n[[pins]]\nname = \"C\"\nexe = \"c\"\n";
        std::fs::write(&s.file, &edited).unwrap();
        s.set_list("pins", vec![pin("B")]);
        s.flush();
        assert_eq!(on_disk(&s), edited);
        assert!(s.take_problem().is_some());
        assert_eq!(changed(&mut s), Reload::Changed);
        assert_eq!(s.list("pins").len(), 3);
    }

    #[test]
    fn a_setting_can_be_changed_by_its_own_key_and_only_to_a_valid_value() {
        let mut s = Store::open(&dir("keys"));
        s.set("glass.mode", json!("solid"));
        s.set("glassPanels", json!(true));
        s.set("taskbarLabels", json!(true));
        assert!(s.flag("glassPanels") && s.flag("taskbarLabels"), "the dock's names for them");
        s.set("glass.max_fps", json!(500));
        assert!(s.take_problem().is_some_and(|p| p.contains("`glass.max_fps`")));
        s.flush();
        let c = config::parse(&on_disk(&s)).unwrap();
        assert_eq!((c.glass_mode, c.glass_max_fps), (config::GlassMode::Solid, 30));
        assert!(c.glass_panels && c.taskbar_labels);
    }
}
