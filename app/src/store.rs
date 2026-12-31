//! `%APPDATA%\liquid-taskbar`: the settings and pins in `config.toml` (see `config`), and the
//! apps opened from the launcher in `state.json`. A `glassbar.json` from Glassbar is read once,
//! when there is no `config.toml` yet, and never written.
//!
//! The user edits `config.toml` too: a change here is made to the file as it is on disk, and a
//! file with a mistake in it is left alone.
//!
//! Changes are written on a thread (`Saver`): a slow disk must not hold up the docks.

use crate::config::{self, Config, Edit};
use liquid_look::themes::Themes;
use crate::pins::Pin;
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// What `reload` found.
#[derive(Clone, Debug, PartialEq)]
pub enum Reload {
    Same,
    Changed,
    /// The file has a mistake: the settings stay as they were. A message for the user.
    Bad(String),
}

/// What the UI thread and the threads that write and read the files share. Locked for a moment
/// only, never while a file is used.
#[derive(Default)]
struct Shared {
    /// The file as last read or written.
    disk: Option<String>,
    disk_pins: Option<Vec<Pin>>,
    /// Changes not written yet, oldest first.
    edits: Vec<Edit>,
    /// The settings' text with those changes: what a deleted file is made again from.
    text: String,
    /// `state.json`'s text, when it is not written yet.
    recent: Option<String>,
    problem: Option<String>,
    /// What the watching thread read last.
    read: Option<(String, Result<Config, String>)>,
    /// `flush` was called since the last writing began.
    wanted: bool,
    /// There is a writing thread: at most one, so what is written stays in order.
    running: bool,
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Writes the changes, on a thread that ends when there is nothing left to write.
pub struct Saver {
    file: PathBuf,
    shared: Mutex<Shared>,
    idle: Condvar,
    /// Held while the file is read or written, so the watching thread never leaves a text older
    /// than the last write. Never taken by the UI thread.
    io: Mutex<()>,
}

pub struct Store {
    file: PathBuf,
    config: Config,
    /// The text `config` came from, with the changes made since.
    text: String,
    /// Changes not handed to `saver` yet.
    edits: Vec<Edit>,
    saver: Arc<Saver>,
    /// The file could not be used at the start: its pins are unknown.
    broken: bool,
    problem: Option<String>,
    recent: Vec<String>,
    recent_dirty: bool,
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
        let saver = Saver { file: file.clone(), shared: Mutex::default(), idle: Condvar::new(), io: Mutex::new(()) };
        let mut s = Store {
            file,
            config: Config::default(),
            text: config::TEMPLATE.into(),
            edits: Vec::new(),
            saver: Arc::new(saver),
            broken: false,
            problem: None,
            recent: Vec::new(),
            recent_dirty: false,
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
                s.saver.lock().disk = Some(text);
            }
            Ok(None) => s.first_start(dir),
            Err(e) => {
                s.broken = true;
                s.problem = Some(format!("config.toml can't be read: {e}"));
            }
        }
        // A file that can't be used may say the panels are off: the keys and flyouts stay Windows'.
        s.config.glass_panels &= !s.broken;
        s.saver.lock().disk_pins = s.config.pins.clone();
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
            Ok(()) => self.saver.lock().disk = Some(self.text.clone()),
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
                "garden": c.garden,
                "shelf": c.shelf,
                "shelf_items": config::shelf_entries(&c.shelf_items),
                "wood_frame": c.wood_frame,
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

    /// Whether to ask the one-time question about the panels (`config::asks_for_panels`).
    pub fn asks_for_panels(&self) -> bool {
        config::asks_for_panels(&self.text)
    }

    /// Takes the answer; `flush` writes it.
    pub fn answer_panels(&mut self, yes: bool) {
        self.change(Edit::Panels(yes));
    }

    /// Something to tell the user, once: a mistake in the file, or a change that was not saved.
    pub fn take_problem(&mut self) -> Option<String> {
        self.problem.take().or_else(|| self.saver.lock().problem.take())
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

    /// Writes what changed, on a thread. A change that can't go into the file is a problem to
    /// show (`watch`'s `notify` says so); it stays in use until the next start or reload.
    pub fn flush(&mut self) {
        let mut d = self.saver.lock();
        d.edits.append(&mut self.edits);
        if std::mem::take(&mut self.recent_dirty) {
            d.recent = Some(json!({ "recent": self.recent }).to_string());
        }
        if d.edits.is_empty() && d.recent.is_none() {
            return;
        }
        d.text.clone_from(&self.text);
        d.wanted = true;
        if std::mem::replace(&mut d.running, true) {
            return; // the thread there is sees `wanted`
        }
        drop(d);
        let saver = self.saver.clone();
        if std::thread::Builder::new().name("save".into()).spawn(move || saver.run()).is_err() {
            self.saver.run();
        }
    }

    /// `flush`, and waits until it is done: before the process ends.
    pub fn finish(&mut self) {
        self.flush();
        self.saver.wait();
    }

    pub fn saver(&self) -> Arc<Saver> {
        self.saver.clone()
    }

    /// Takes what the watching thread read. The file wins over changes not saved yet.
    /// While changes are being written nothing is taken: `notify` runs again after that.
    pub fn reload(&mut self) -> Reload {
        let mut d = self.saver.lock();
        if d.running {
            return Reload::Same;
        }
        let Some((text, result)) = d.read.take() else { return Reload::Same };
        if d.disk.as_ref() == Some(&text) {
            return Reload::Same;
        }
        d.disk = Some(text.clone());
        match result {
            Ok(c) => {
                d.edits.clear();
                d.disk_pins = c.pins.clone();
                drop(d);
                self.edits.clear();
                self.broken = false;
                self.problem = None;
                self.text = text;
                let changed = c != self.config;
                self.config = c;
                self.show();
                if changed { Reload::Changed } else { Reload::Same }
            }
            Err(e) => Reload::Bad(mistake(&e)),
        }
    }

    /// Starts the thread that reads the file when it changes. `notify` runs on that thread, and
    /// on the one that writes when it leaves something for `reload` or `take_problem`: it
    /// should post `WM_CONFIG`. Waiting costs nothing: Windows wakes the thread.
    #[cfg(windows)]
    pub fn watch(&self, notify: impl Fn() + Send + Sync + 'static) {
        let (saver, notify) = (self.saver.clone(), Arc::new(notify));
        let mut d = saver.lock();
        d.notify = Some(notify.clone());
        let mut last = d.disk.clone();
        drop(d);
        let _ = std::thread::Builder::new().name("config".into()).spawn(move || {
            let changes = watch::Changes::of(saver.file.parent().unwrap_or(&saver.file));
            loop {
                let again = look(&saver, &mut last, &*notify);
                changes.wait(again);
            }
        });
    }
}

impl Saver {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until all that was flushed is written, or could not be.
    pub fn wait(&self) {
        let _idle = self.idle.wait_while(self.lock(), |d| d.running);
    }

    /// The writing thread.
    fn run(&self) {
        loop {
            let mut d = self.lock();
            if !std::mem::take(&mut d.wanted) {
                d.running = false;
                self.idle.notify_all();
                let notify = d.notify.clone().filter(|_| d.problem.is_some() || d.read.is_some());
                drop(d);
                if let Some(notify) = notify {
                    notify();
                }
                return;
            }
            drop(d);
            self.save();
        }
    }

    /// Writes the changes there are now. `reload` waits for it, so `disk` and `disk_pins` do not
    /// change meanwhile.
    fn save(&self) {
        let _io = self.io.lock();
        let mut d = self.lock();
        let (mut edits, recent) = (std::mem::take(&mut d.edits), d.recent.take());
        let (mine, disk_pins) = (d.text.clone(), d.disk_pins.clone());
        drop(d);
        if let Some(text) = recent
            && write(&self.file.with_file_name("state.json"), &text).is_err()
        {
            // Tried again the next time, unless there is a newer one by then.
            self.lock().recent.get_or_insert(text);
        }
        if edits.is_empty() {
            return;
        }
        // Tried again with the next change, or on quitting.
        let keep = |edits: &mut Vec<Edit>, why: String| {
            let mut d = self.lock();
            edits.append(&mut d.edits);
            d.edits = std::mem::take(edits);
            d.problem = Some(why);
        };
        let on_disk = match read(&self.file) {
            Ok(t) => t,
            Err(e) => return keep(&mut edits, format!("That change was not saved: config.toml can't be read: {e}")),
        };
        // Deleted: made again from what is in use.
        let base = on_disk.clone().unwrap_or(mine);
        let mut config = match config::parse(&base) {
            Ok(c) => c,
            Err(e) => {
                self.lock().problem = Some(format!("That change was not saved: config.toml has a mistake: {e}."));
                return;
            }
        };
        let mut text = base;
        // The list of pins is written whole: over pins the user edited meanwhile it would undo
        // their edit. Theirs stays, and the reload that follows shows it.
        let moved = on_disk.is_some() && config.pins != disk_pins;
        for e in &edits {
            if moved && matches!(e, Edit::Pins(_)) {
                self.lock().problem = Some("That change to the pins was not saved: config.toml was edited at the same time.".into());
                continue;
            }
            match config::edit(&text, e) {
                Ok(done) => (text, config) = done,
                Err(why) => self.lock().problem = Some(format!("That change was not saved: {why}")),
            }
        }
        if on_disk.as_ref() != Some(&text)
            && let Err(e) = write(&self.file, &text)
        {
            return keep(&mut edits, format!("That change was not saved: config.toml can't be written: {e}"));
        }
        let mut d = self.lock();
        // Our write before this one, read and not taken yet: out of date now, and not an edit.
        if d.read.as_ref().is_some_and(|(t, _)| d.disk.as_ref() == Some(t)) {
            d.read = None;
        }
        if !moved {
            d.disk_pins = config.pins;
        }
        // With an edit of the user's in it, `disk` stays behind, so `reload` reports it.
        if on_disk == d.disk || on_disk.is_none() {
            d.disk = Some(text);
        }
    }
}

/// Reads the file; if it is not as it was, checks it, leaves it in `read` and tells. True when
/// it could not be read now and is worth another look.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn look(saver: &Saver, last: &mut Option<String>, notify: &impl Fn()) -> bool {
    let io = saver.io.lock();
    let (text, result) = match read(&saver.file) {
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
        saver.lock().read = Some((text, result));
        drop(io);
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
        look(&s.saver, &mut last, &|| ());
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
        s.finish();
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
        s.finish();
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
        s.finish();
        assert_eq!(changed(&mut s), Reload::Same, "its own write");
        std::fs::write(&s.file, "autohide = 7").unwrap();
        let Reload::Bad(why) = changed(&mut s) else { panic!() };
        assert!(why.contains("`autohide`") && s.flag("autoHide"));
        // Nothing is written over the mistake.
        s.set("overFullScreen", Value::Bool(true));
        s.finish();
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
        s.finish();
        assert_eq!(on_disk(&s), text);
    }

    #[test]
    fn changes_go_into_the_file_as_the_user_left_it() {
        let mut s = Store::open(&dir("both"));
        s.set_list("pins", vec![pin("A")]);
        s.finish();
        // Edited, and not reloaded yet.
        let edited = on_disk(&s).replace("edge = \"bottom\"", "edge = \"top\"") + "# mine\n";
        std::fs::write(&s.file, &edited).unwrap();
        s.set("autoHide", Value::Bool(true));
        s.set_list("pins", vec![pin("A"), pin("B")]);
        s.finish();
        assert_eq!(s.take_problem(), None);
        assert!(on_disk(&s).contains("# mine"));
        assert_eq!(changed(&mut s), Reload::Changed);
        assert_eq!(s.config().edge, config::Edge::Top);
        assert!(s.flag("autoHide") && s.list("pins").len() == 2);
        // Pins edited on both sides: the user's stay.
        let edited = on_disk(&s) + "\n[[pins]]\nname = \"C\"\nexe = \"c\"\n";
        std::fs::write(&s.file, &edited).unwrap();
        s.set_list("pins", vec![pin("B")]);
        s.finish();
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
        s.finish();
        let c = config::parse(&on_disk(&s)).unwrap();
        assert_eq!((c.glass_mode, c.glass_max_fps), (config::GlassMode::Solid, 30));
        assert!(c.glass_panels && c.taskbar_labels);
    }

    const OLD_PANELS: &str = "glass_panels = false        # network, sound and clock open this app's panels, not Windows' own\n";

    #[test]
    fn the_panels_question_is_answered_once() {
        for yes in [true, false] {
            let d = dir(if yes { "panels-yes" } else { "panels-no" });
            std::fs::write(d.join("config.toml"), OLD_PANELS).unwrap();
            let mut s = Store::open(&d);
            assert!(s.asks_for_panels() && !s.flag("glassPanels"));
            // Quit while the box is open: asked again.
            drop(s);
            s = Store::open(&d);
            assert!(s.asks_for_panels());
            s.answer_panels(yes);
            assert_eq!(s.config().glass_panels, yes);
            s.finish();
            let s = Store::open(&d);
            assert_eq!((s.asks_for_panels(), s.flag("glassPanels")), (false, yes));
        }
    }

    #[test]
    fn a_panels_line_edited_while_the_box_is_open_wins() {
        let d = dir("panels-edited");
        std::fs::write(d.join("config.toml"), OLD_PANELS).unwrap();
        let mut s = Store::open(&d);
        std::fs::write(&s.file, "glass_panels = false\n").unwrap();
        s.answer_panels(true);
        s.finish();
        assert_eq!(on_disk(&s), "glass_panels = false\n");
        assert_eq!(changed(&mut s), Reload::Changed);
        assert!(!s.flag("glassPanels"));
    }

    #[test]
    fn a_file_with_a_mistake_leaves_the_panels_to_windows() {
        let d = dir("panels-broken");
        std::fs::write(d.join("config.toml"), "edge = 1\nglass_panels = false\n").unwrap();
        let s = Store::open(&d);
        assert_eq!((s.config().glass_panels, s.flag("glassPanels"), s.asks_for_panels()), (false, false, false));
    }

    #[test]
    fn flush_does_not_wait_for_the_disk_and_the_latest_change_wins() {
        let d = dir("order");
        let mut s = Store::open(&d);
        let saver = s.saver();
        // A disk that does not answer.
        let slow = saver.io.lock().unwrap();
        for (on, app) in [(true, "A"), (false, "B"), (true, "C")] {
            s.set("autoHide", Value::Bool(on));
            s.set_list("pins", vec![pin(app)]);
            s.set_list("recent", vec![json!(app)]);
            s.flush();
        }
        s.set("overFullScreen", Value::Bool(true));
        s.flush();
        assert_eq!(on_disk(&s), config::TEMPLATE, "nothing written yet, and flush came back");
        drop(slow);
        s.finish();
        let s = Store::open(&d);
        assert!(s.flag("autoHide") && s.flag("overFullScreen"));
        assert_eq!((s.list("pins"), s.list("recent")), (vec![pin("C")], vec![json!("C")]));
    }

    #[test]
    fn quitting_waits_for_what_was_flushed() {
        let d = dir("quit");
        let mut s = Store::open(&d);
        let saver = s.saver();
        let slow = saver.io.lock().unwrap();
        s.set("autoHide", Value::Bool(true));
        s.flush();
        s.set("overFullScreen", Value::Bool(true));
        s.flush();
        // As the end of the session does, without the store.
        let (tx, rx) = std::sync::mpsc::channel();
        let other = s.saver();
        let waiting = std::thread::spawn(move || {
            other.wait();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(), "it waits");
        drop(slow);
        waiting.join().unwrap();
        let s = Store::open(&d);
        assert!(s.flag("autoHide") && s.flag("overFullScreen"));
    }

    #[test]
    fn a_failed_write_is_told_and_tried_again() {
        let d = dir("fails");
        let mut s = Store::open(&d);
        let (tx, told) = std::sync::mpsc::channel();
        s.saver.lock().notify = Some(Arc::new(move || tx.send(()).unwrap()));
        let tmp = d.join("config.toml.tmp");
        std::fs::create_dir(&tmp).unwrap();
        s.set("autoHide", Value::Bool(true));
        s.flush();
        told.recv_timeout(std::time::Duration::from_secs(10)).expect("the UI is told");
        assert!(s.take_problem().is_some_and(|p| p.contains("can't be written")));
        assert_eq!(s.take_problem(), None, "once");
        assert!(s.flag("autoHide"), "still in use");
        assert_eq!(on_disk(&s), config::TEMPLATE);
        std::fs::remove_dir(&tmp).unwrap();
        s.finish();
        assert_eq!(s.take_problem(), None);
        assert!(Store::open(&d).flag("autoHide"));
    }

    #[test]
    fn a_reload_during_a_write_waits_and_loses_nothing() {
        let mut s = Store::open(&dir("during"));
        s.set("autoHide", Value::Bool(true));
        s.finish();
        // Our own write was read, and not taken before the next one.
        look(&s.saver, &mut None, &|| ());
        let saver = s.saver();
        let slow = saver.io.lock().unwrap();
        s.set("autoHide", Value::Bool(false));
        s.flush();
        assert_eq!(s.reload(), Reload::Same);
        drop(slow);
        s.saver.wait();
        assert_eq!(s.reload(), Reload::Same, "an old write of its own is not an edit");
        assert!(!s.flag("autoHide"));
        // The user's pins, read while ours are being written: theirs stay, and it is told.
        let edited = on_disk(&s) + "\n[[pins]]\nname = \"C\"\nexe = \"c\"\n";
        std::fs::write(&s.file, &edited).unwrap();
        look(&s.saver, &mut None, &|| ());
        let slow = saver.io.lock().unwrap();
        s.set_list("pins", vec![pin("B")]);
        s.flush();
        assert_eq!(s.reload(), Reload::Same);
        drop(slow);
        s.saver.wait();
        assert_eq!(s.reload(), Reload::Changed);
        assert!(s.take_problem().is_some_and(|p| p.contains("pins")), "the reload does not hide it");
        assert_eq!((on_disk(&s), s.list("pins").len()), (edited, 1));
    }
}
