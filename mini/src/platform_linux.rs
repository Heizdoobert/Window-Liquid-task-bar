//! What Linux answers: one running copy, the data folder, the web view, the default browser
//! and an error box. `platform.rs` is the same for Windows.

use std::error::Error;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use liquid_mini::place::Rect;
use liquid_mini::{policy, qa as test_page, xdg};
use tao::platform::unix::WindowExtUnix as _;
use tao::window::Window;
use webkit2gtk::{
    NavigationPolicyDecision, NavigationPolicyDecisionExt as _, NetworkError, PolicyDecisionExt as _,
    PolicyDecisionType, PolicyError, ResponsePolicyDecision, ResponsePolicyDecisionExt as _, URIRequestExt as _, URIResponseExt as _, WebViewExt as _,
};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtUnix as _, WebViewExtUnix as _};

/// The name of the program to the desktop: the window's application ID and
/// `liquid-mini.desktop`.
const APP_ID: &str = "liquid-mini";

/// How many queues to the graphics card CUDA sets up, 8 if not told. NVIDIA's video decoder runs
/// on CUDA and one is enough for it; each of the others takes about 10 MB of memory.
const CUDA_QUEUES: &str = "CUDA_DEVICE_MAX_CONNECTIONS";

/// What another start asks of the running copy.
#[derive(Clone, Copy)]
pub enum Ask {
    Show,
    Quit,
}

/// The lock and the socket of the running copy. A QA run has names of its own.
pub struct Instance {
    socket: UnixListener,
    lock: File,
}

/// `Some` for the first copy. A later one passes `ask` on to it and gets `None`.
pub fn claim(qa: bool, ask: Ask) -> Result<Option<Instance>, Box<dyn Error>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = match runtime {
        Some(dir) => dir,
        None => data_dir(qa)?,
    };
    std::fs::create_dir_all(&dir)?;
    let base = if qa { "liquid-mini-qa" } else { "liquid-mini" };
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
            running.write_all(match ask {
                Ask::Show => b"s",
                Ask::Quit => b"q",
            })?;
            Ok(None)
        }
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

impl Instance {
    /// Calls `heard` on a thread of its own for everything later starts ask.
    pub fn listen(self, heard: impl Fn(Ask) + Send + 'static) {
        std::thread::spawn(move || {
            let _held = self.lock;
            for mut stream in self.socket.incoming().flatten() {
                let mut asked = [0];
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                if stream.read_exact(&mut asked).is_ok() {
                    match &asked {
                        b"s" => heard(Ask::Show),
                        b"q" => heard(Ask::Quit),
                        _ => {}
                    }
                }
            }
        });
    }
}

/// GTK, and the names the desktop knows the program by. Before the event loop, which would
/// end the process if there were no display.
pub fn prepare() -> Result<(), Box<dyn Error>> {
    if std::env::var_os(CUDA_QUEUES).is_none() {
        // SAFETY: no other thread runs yet. The web process gets it from here.
        unsafe { std::env::set_var(CUDA_QUEUES, "1") };
    }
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

/// A Wayland window cannot place itself, so nothing is asked about the screen and the window
/// stays where the desktop puts it.
pub fn primary_screen() -> Option<(Rect, Rect)> {
    None
}

/// Opens a web address in the default browser. Only pass what `policy` calls `Browser`.
pub fn open_in_browser(address: &str) {
    // One argument and no shell. The number of queues was meant for the web view alone.
    let mut browser = Command::new("xdg-open");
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
