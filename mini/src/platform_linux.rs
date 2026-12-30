//! What Linux answers: one running copy, the data folder, the web view, the default browser
//! and an error box. `platform.rs` is the same for Windows.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use javascriptcore::ValueExt as _;
use liquid_mini::place::Rect;
use liquid_mini::search::{self, Request};
use liquid_mini::track::Songs;
use liquid_mini::{policy, qa as test_page, xdg};
use tao::platform::unix::WindowExtUnix as _;
use tao::window::Window;
use webkit2gtk::{
    CookieManagerExt as _, CookiePersistentStorage, MemoryPressureSettings, NavigationPolicyDecision,
    NavigationPolicyDecisionExt as _, NetworkError, PolicyDecisionExt as _,
    PolicyDecisionType, PolicyError, ResponsePolicyDecision, ResponsePolicyDecisionExt as _, URIRequestExt as _, URIResponseExt as _, WebViewExt as _,
    WebsiteDataManager, WebsiteDataManagerExt as _, WebsiteDataManagerExtManual as _, WebsiteDataTypes,
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix as _, WebViewExtUnix as _};

/// The name of the program to the desktop: the window's application ID and
/// `liquid-mini.desktop`.
const APP_ID: &str = "liquid-mini";

/// How many queues to the graphics card CUDA sets up, 8 if not told. NVIDIA's video decoder runs
/// on CUDA and one is enough for it; each of the others takes about 10 MB of memory.
const CUDA_QUEUES: &str = "CUDA_DEVICE_MAX_CONNECTIONS";

/// In MB. WebKit starts to drop what it can make again (decoded pictures, compiled scripts,
/// garbage) when the web process uses a third of this, and drops more at half.
const MEMORY_LIMIT: u32 = 1500;

/// What another start asks of the running copy.
pub enum Ask {
    Show,
    Quit,
    /// A start with `--background`: it asks a running copy for nothing.
    Background,
    /// `--search` or `--play`, and where its answer goes.
    Page(Request, SyncSender<Answer>),
}

/// The line to print, or why there is none yet.
pub type Answer = Result<String, String>;

/// How long the running copy tries, and how long the asking one waits for it.
const PAGE_WAIT: Duration = Duration::from_secs(9);
const CLIENT_WAIT: Duration = Duration::from_secs(10);
/// How many connections are served at once.
const MAX_CLIENTS: usize = 8;

/// The runtime folder, or the data folder without one, and the name of the files there.
fn endpoint(qa: bool) -> Result<(PathBuf, &'static str), Box<dyn Error>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = match runtime {
        Some(dir) => dir,
        None => data_dir(qa)?,
    };
    Ok((dir, if qa { "liquid-mini-qa" } else { "liquid-mini" }))
}

/// The lock and the socket of the running copy. A QA run has names of its own.
pub struct Instance {
    socket: UnixListener,
    lock: File,
}

/// `Some` for the first copy. A later one passes `ask` on to it and gets `None`.
pub fn claim(qa: bool, ask: Ask) -> Result<Option<Instance>, Box<dyn Error>> {
    let (dir, base) = endpoint(qa)?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{base}.sock"));
    // The lock, not the socket file, says whether a copy runs: it goes when the process does.
    let lock = OpenOptions::new().write(true).create(true).truncate(false).open(dir.join(format!("{base}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {
            if matches!(ask, Ask::Quit) {
                return Ok(None);
            }
            // Left over from the copy before.
            let _ = std::fs::remove_file(&path);
            Ok(Some(Instance { socket: UnixListener::bind(&path)?, lock }))
        }
        Err(TryLockError::WouldBlock) => {
            if matches!(ask, Ask::Background) {
                return Ok(None);
            }
            // The first copy may have the lock and not yet the socket.
            let mut tries = 0;
            let mut running = loop {
                match UnixStream::connect(&path) {
                    Ok(stream) => break stream,
                    Err(_) if tries < 50 => tries += 1,
                    Err(e) => return Err(e.into()),
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            running.write_all(if matches!(ask, Ask::Quit) { b"q" } else { b"s" })?;
            Ok(None)
        }
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

impl Instance {
    /// Calls `heard` off the UI thread for everything later starts ask. Each connection has a
    /// thread of its own, so a slow one holds up no other.
    pub fn listen(self, heard: impl Fn(Ask) + Clone + Send + 'static) {
        std::thread::spawn(move || {
            let _held = self.lock;
            let clients = Arc::new(AtomicUsize::new(0));
            for stream in self.socket.incoming().flatten() {
                if clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
                    clients.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let (heard, clients) = (heard.clone(), clients.clone());
                std::thread::spawn(move || {
                    serve(stream, heard);
                    clients.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
    }
}

/// Reads until `done` says so, the other end closes, `limit` bytes or `deadline`.
fn read_bounded(stream: &mut UnixStream, limit: usize, deadline: Instant, done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut all = Vec::new();
    let mut part = [0; 4096];
    while all.len() <= limit && !done(&all) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut part) {
            Ok(0) | Err(_) => break,
            Ok(n) => all.extend_from_slice(&part[..n]),
        }
    }
    all
}

fn serve(mut stream: UnixStream, heard: impl Fn(Ask)) {
    let deadline = Instant::now() + Duration::from_secs(1);
    let line = read_bounded(&mut stream, search::MAX_LINE, deadline, |read| {
        matches!(read.first(), Some(b's' | b'q')) || read.ends_with(b"\n")
    });
    match line.first() {
        Some(b's') => heard(Ask::Show),
        Some(b'q') => heard(Ask::Quit),
        _ => {
            let Some(request) = Request::parse(&line) else { return };
            let reply = match answer(&request, heard) {
                Ok(line) => format!("+{line}\n"),
                Err(e) => format!("-{e}\n"),
            };
            let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = stream.write_all(reply.as_bytes());
        }
    }
}

/// Asks the UI thread, again while the page is not ready. Every try has a channel of its own,
/// so a late answer goes nowhere.
fn answer(request: &Request, heard: impl Fn(Ask)) -> Answer {
    let deadline = Instant::now() + PAGE_WAIT;
    let mut why = String::from("timed out");
    while Instant::now() < deadline {
        let (reply, answered) = sync_channel(1);
        heard(Ask::Page(request.clone(), reply));
        match answered.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(line)) => return Ok(line),
            Ok(Err(e)) => why = e,
            Err(_) => break,
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(why)
}

/// What `--search` and `--play` do: hand `request` to the running copy and return its answer.
pub fn request(qa: bool, request: &Request) -> Result<String, Box<dyn Error>> {
    if !request.is_valid() {
        return Err(match request {
            Request::Search(_) => "the query is empty or too long",
            Request::Play(_) => "not a video id",
        }
        .into());
    }
    let (dir, base) = endpoint(qa)?;
    let mut stream = UnixStream::connect(dir.join(format!("{base}.sock"))).map_err(|_| "no copy is running")?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    stream.write_all(request.encode().as_bytes())?;
    // JSON from `search::results` is never more than a few times what the page may send.
    let reply = read_bounded(&mut stream, 4 * search::MAX_PAGE, Instant::now() + CLIENT_WAIT, |read| read.ends_with(b"\n"));
    let reply = String::from_utf8(reply)?;
    match reply.strip_suffix('\n').and_then(|line| line.split_at_checked(1)) {
        Some(("+", line)) => Ok(line.to_owned()),
        Some(("-", why)) => Err(why.into()),
        _ => Err("no answer from the running copy".into()),
    }
}

/// Does `request` in the page, on the UI thread, without touching the window.
pub fn ask_page(view: &WebView, request: Request, reply: SyncSender<Answer>) {
    let page = view.webview();
    let ours = |address: Option<gtk::glib::GString>| {
        address.is_some_and(|a| a.strip_prefix(search::ORIGIN).is_some_and(|path| path.starts_with('/')))
    };
    if !ours(page.uri()) {
        let _ = reply.send(Err("the page is not ready".into()));
        return;
    }
    let (script, name, value) = match &request {
        Request::Search(query) => (search::SCRIPT, "query", query),
        Request::Play(id) => (search::PLAY_SCRIPT, "id", id),
    };
    // Passed as a value, never as part of the script.
    let arguments = gtk::glib::VariantDict::new(None);
    arguments.insert(name, value);
    let after = page.clone();
    page.call_async_javascript_function(
        script,
        Some(&arguments.end()),
        None,
        None,
        None::<&gtk::gio::Cancellable>,
        move |value| {
            let found = match value {
                Ok(value) if value.is_string() && ours(after.uri()) => match request {
                    Request::Search(_) => search::results(&value.to_str()),
                    Request::Play(_) => Some(String::new()),
                }
                .ok_or_else(|| "bad answer from the page".into()),
                Ok(_) => Err("bad answer from the page".into()),
                // One line, and short: it goes to stderr as it is.
                Err(e) => Err(e.message().chars().filter(|c| !c.is_control()).take(200).collect()),
            };
            let _ = reply.send(found);
        },
    );
}

/// The limit on open files the program was started with, once it has been raised.
static OPEN_FILES: OnceLock<libc::rlimit> = OnceLock::new();

/// Raises the soft limit on open files to the hard one, for the web process to inherit. On
/// failure the program carries on with what it had.
// ponytail: mitigation only. The sync_file descriptors pile up in WebKit or the driver; a
// long enough session can still reach the hard limit until that is fixed there.
fn raise_open_files() {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: the kernel writes to the struct above and nothing else.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return;
    }
    let raised = libc::rlimit { rlim_cur: limit.rlim_max, ..limit };
    // SAFETY: the kernel only reads the struct.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } == 0 {
        let _ = OPEN_FILES.set(limit);
    }
}

/// GTK, and the names the desktop knows the program by. Before the event loop, which would
/// end the process if there were no display.
pub fn prepare() -> Result<(), Box<dyn Error>> {
    if std::env::var_os(CUDA_QUEUES).is_none() {
        // SAFETY: no other thread runs yet. The web process gets it from here.
        unsafe { std::env::set_var(CUDA_QUEUES, "1") };
    }
    raise_open_files();
    // Not a GApplication ID, which must have a dot: the program name is what Wayland and
    // X11 take as the application ID.
    gtk::glib::set_prgname(Some(APP_ID));
    gtk::glib::set_application_name("YouTube Music");
    gtk::init()?;
    Ok(())
}

pub fn data_dir(qa: bool) -> Result<PathBuf, Box<dyn Error>> {
    if qa {
        // The runtime folder is this user's alone. The temporary folder is everyone's, where
        // another user could have left a link under the same name.
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
        return Ok(match runtime {
            Some(dir) => dir.join("liquid-mini-qa"),
            None => {
                let dir = std::env::temp_dir().join("liquid-mini-qa");
                xdg::private_dir(&dir, std::fs::metadata("/proc/self")?.uid())?;
                dir
            }
        });
    }
    let data = xdg::data_home(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
        .ok_or("neither XDG_DATA_HOME nor HOME is set")?;
    Ok(data.join("liquid-taskbar").join("mini"))
}

/// A builder for the web view that keeps its data in `data`, where wry would keep it.
///
/// WebKit takes the memory limit only while its context is made, and wry makes its own with no
/// way in. A view does take the context of a view it is related to, so there is one of those,
/// never shown. wry's context goes unused: `incognito` only keeps that one off the disk.
pub fn web_view_builder(_: &mut Option<WebContext>, data: PathBuf) -> WebViewBuilder<'_> {
    let mut memory = MemoryPressureSettings::new();
    memory.set_memory_limit(MEMORY_LIMIT);
    // Never end the page, and the music with it.
    memory.set_kill_threshold(0.0);
    // The folders, the cookie file and its format are those of wry's own context: with others
    // the user would be signed out.
    let folder = data.to_string_lossy();
    let store = WebsiteDataManager::builder().base_cache_directory(&*folder).base_data_directory(&*folder).build();
    if let Some(cookies) = store.cookie_manager() {
        cookies.set_persistent_storage(&data.join("cookies").to_string_lossy(), CookiePersistentStorage::Text);
    }
    let context =
        webkit2gtk::WebContext::builder().website_data_manager(&store).memory_pressure_settings(&memory).build();
    WebViewBuilder::new().with_incognito(true).with_related_view(webkit2gtk::WebView::with_context(&context))
}

/// Serves the page of a QA run and its clip, and says where. On the loopback address:
/// WebKitGTK's player does not read a protocol of the program's own.
pub fn qa_page(builder: WebViewBuilder<'_>) -> Result<(WebViewBuilder<'_>, String), Box<dyn Error>> {
    Ok((builder, test_page::serve(test_page::silence(test_page::CLIP_SECONDS))?))
}

/// The web view in `window`. `route` says whether the window may load an address.
///
/// WebKitGTK asks about frames as well as pages before it loads them, with nothing to tell
/// them apart, so wry's navigation handler would send a page's frames to the browser. The
/// answer to a request does say which it is, so `route` judges the answers for the page
/// itself, after any redirects, and nothing of another site is shown. Another program's
/// links never get an answer, so those are refused when they are asked for. A page that fails
/// to load (no such host, a bad certificate) gets no answer either: `route` judges it then,
/// or WebKit's error page would take the music's place.
pub fn build_web_view(
    builder: WebViewBuilder<'_>,
    window: &Window,
    route: impl Fn(&str) -> bool + 'static,
) -> wry::Result<WebView> {
    // The box tao puts in every window. GTK is the only way in on Wayland.
    let container = window.default_vbox().expect("a tao window has a box");
    let web_view = builder.build_gtk(container)?;
    let route = Rc::new(route);
    web_view.webview().connect_load_failed({
        let route = route.clone();
        move |_, _, address, error| {
            // Our own refusals end up here too, and were dealt with: routing them again would
            // open a link twice.
            if error.matches(PolicyError::FrameLoadInterruptedByPolicyChange) || error.matches(NetworkError::Cancelled)
            {
                return false;
            }
            !route(address)
        }
    });
    web_view.webview().connect_decide_policy(move |_, decision, kind| {
        if kind == PolicyDecisionType::NavigationAction {
            let asked = decision
                .downcast_ref::<NavigationPolicyDecision>()
                .and_then(|d| d.navigation_action())
                .and_then(|a| a.clone().request())
                .and_then(|r| r.uri());
            if asked.is_some_and(|address| !policy::is_web(&address)) {
                decision.ignore();
                return true;
            }
        }
        if kind != PolicyDecisionType::Response {
            return false;
        }
        let Some(answer) = decision.downcast_ref::<ResponsePolicyDecision>() else { return false };
        if !answer.is_main_frame_main_resource() {
            return false;
        }
        let Some(address) = answer.response().and_then(|r| r.uri()) else { return false };
        if route(&address) {
            return false;
        }
        decision.ignore();
        true
    });
    Ok(web_view)
}

/// How long after a new song's title the cache is cleared: the song is playing by then.
const CLEAR_AFTER: Duration = Duration::from_secs(5);

/// Drops WebKit's cached responses a moment after each new song, while the window is hidden.
/// Only the two caches: cookies, storage and service workers stay.
pub fn clear_cache_on_new_song(view: &WebView, log: impl Fn(&str) + Clone + Send + 'static) {
    let songs = RefCell::new(Songs::default());
    // One at a time, so skipping through songs clears no more than once every `CLEAR_AFTER`.
    let waiting = Rc::new(Cell::new(false));
    view.webview().connect_title_notify(move |page| {
        if !page.title().is_some_and(|title| songs.borrow_mut().is_new(&title)) || waiting.replace(true) {
            return;
        }
        let (page, waiting, log) = (page.clone(), waiting.clone(), log.clone());
        gtk::glib::timeout_add_local_once(CLEAR_AFTER, move || {
            waiting.set(false);
            // A window that is shown stays as it is.
            if page.is_mapped() {
                return;
            }
            let Some(store) = page.website_data_manager() else { return };
            store.clear(
                WebsiteDataTypes::MEMORY_CACHE | WebsiteDataTypes::DISK_CACHE,
                // All of it: the span only reaches back from now, never to older entries alone.
                gtk::glib::TimeSpan::from_seconds(0),
                None::<&gtk::gio::Cancellable>,
                move |done| match done {
                    Ok(()) => log("cache cleared"),
                    Err(e) => log(&format!("cache not cleared: {e}")),
                },
            );
        });
    });
}

/// A Wayland window cannot place itself, so nothing is asked about the screen and the window
/// stays where the desktop puts it.
pub fn primary_screen() -> Option<(Rect, Rect)> {
    None
}

/// Opens a web address in the default browser. Only pass what `policy` calls `Browser`.
pub fn open_in_browser(address: &str) {
    // One argument and no shell. The number of queues was meant for the web view alone.
    let mut browser = Command::new("xdg-open");
    if let Some(&limit) = OPEN_FILES.get() {
        // The browser gets the limit this program was given: a high soft limit breaks programs
        // that use select().
        // SAFETY: between fork and exec, one system call and no allocation.
        unsafe {
            browser.pre_exec(move || {
                libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
                Ok(())
            })
        };
    }
    match browser.arg(address).env_remove(CUDA_QUEUES).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!("liquid-mini: xdg-open did not start: {e}"),
    }
}

pub fn error_box(text: &str) {
    eprintln!("liquid-mini: {text}");
    if gtk::is_initialized() {
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Error,
            gtk::ButtonsType::Close,
            text,
        );
        dialog.run();
    }
}
