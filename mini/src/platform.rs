//! What only Windows can answer: one running copy, the data folder, the web view, the
//! screen's free area, the default browser and an error box. `platform_linux.rs` is the
//! same for Linux.

use std::borrow::Cow;
use std::cell::RefCell;
use std::error::Error;
use std::mem::ManuallyDrop;
use std::path::PathBuf;

use liquid_mini::memory::Level;
use liquid_mini::place::Rect;
use liquid_mini::qa as test_page;
use liquid_mini::track::{CLEAR_AFTER, Songs};
use tao::window::Window;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, ICoreWebView2_13, ICoreWebView2Profile2,
};
use webview2_com::{ClearBrowsingDataCompletedHandler, DocumentTitleChangedEventHandler, take_pwstr};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, POINT, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GA_ROOT, GetAncestor, IsIconic, IsWindowVisible, KillTimer, MB_ICONERROR,
    MessageBoxW, SW_SHOWNORMAL, SetTimer,
};
use windows::core::{HSTRING, Interface as _, PCWSTR, PWSTR, w};
use wry::http::{Response, header};
use wry::{MemoryUsageLevel, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

/// Where WebView2 serves the `qa` protocol.
const QA_ORIGIN: &str = "http://qa.localhost/";
/// wry's own default switches SmartScreen off; this leaves it on.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";

/// Nothing to set up before the event loop.
pub fn prepare() -> Result<(), Box<dyn Error>> {
    Ok(())
}

pub fn data_dir(qa: bool) -> Result<PathBuf, Box<dyn Error>> {
    if qa {
        return Ok(std::env::temp_dir().join("liquid-mini-qa"));
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("liquid-taskbar").join("mini"))
}

/// A builder for the web view that keeps its data in `data`.
pub fn web_view_builder(context: &mut Option<WebContext>, data: PathBuf) -> WebViewBuilder<'_> {
    WebViewBuilder::new_with_web_context(context.insert(WebContext::new(Some(data))))
}

/// Serves the page of a QA run and its clip, and says where.
pub fn qa_page(builder: WebViewBuilder<'_>) -> Result<(WebViewBuilder<'_>, String), Box<dyn Error>> {
    let clip = test_page::silence(test_page::CLIP_SECONDS);
    let builder = builder.with_custom_protocol("qa".into(), move |_, request| {
        let (kind, body) = if request.uri().path() == "/clip.wav" {
            ("audio/wav", clip.clone())
        } else {
            ("text/html", test_page::PAGE.as_bytes().to_vec())
        };
        let mut response = Response::new(Cow::Owned(body));
        response.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static(kind));
        response
    });
    Ok((builder, QA_ORIGIN.into()))
}

/// The web view in `window`. `route` says whether the window may load an address.
pub fn build_web_view(
    builder: WebViewBuilder<'_>,
    window: &Window,
    route: impl Fn(&str) -> bool + 'static,
) -> wry::Result<WebView> {
    builder
        .with_additional_browser_args(BROWSER_ARGS)
        .with_navigation_handler(move |address| route(&address))
        .build(window)
}

/// Asks WebView2 to use less memory, or its usual amount. Scripts and sound go on. Fails on a
/// runtime older than 114.
pub fn set_memory_level(view: &WebView, level: Level) -> wry::Result<()> {
    view.set_memory_usage_level(match level {
        Level::Normal => MemoryUsageLevel::Normal,
        Level::Low => MemoryUsageLevel::Low,
    })
}

type Clear = Box<dyn FnOnce()>;

thread_local! {
    /// The clear that waits for its timer, on the UI thread. Never dropped with the thread: one
    /// still waiting at Quit would release COM objects while the process is being torn down.
    static PENDING: RefCell<ManuallyDrop<Option<Clear>>> = const { RefCell::new(ManuallyDrop::new(None)) };
}

/// Runs the pending clear. The message loop calls this on the thread that set the timer, which
/// is the one WebView2 wants.
unsafe extern "system" fn timer_fired(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: the thread's own timer, which would fire again.
    let _ = unsafe { KillTimer(None, timer) };
    if let Some(clear) = ManuallyDrop::into_inner(PENDING.take()) {
        clear();
    }
}

/// Drops WebView2's disk cache a moment after each new song, while the window is hidden or
/// minimized. Only that: cookies, storage and service workers stay.
pub fn clear_cache_on_new_song(view: &WebView, log: impl Fn(&str) + Clone + Send + 'static) {
    let (page, controller) = (view.webview(), view.controller());
    // SAFETY: COM calls on the UI thread, which made the web view.
    let profile = page
        .cast::<ICoreWebView2_13>()
        .and_then(|page| unsafe { page.Profile() })
        .and_then(|profile| profile.cast::<ICoreWebView2Profile2>());
    // An older runtime cannot clear: said once, here.
    let profile = match profile {
        Ok(profile) => profile,
        Err(e) => return log(&format!("cache not cleared: {e}")),
    };
    let failed = log.clone();
    let mut songs = Songs::default();
    let heard = DocumentTitleChangedEventHandler::create(Box::new(move |page, _| {
        let Some(page) = page else { return Ok(()) };
        let mut title = PWSTR::null();
        // SAFETY: WebView2 allocates the string; `take_pwstr` frees it.
        unsafe { page.DocumentTitle(&mut title)? };
        // One at a time, so skipping through songs clears no more than once every `CLEAR_AFTER`.
        if !songs.is_new(&take_pwstr(title)) || PENDING.with_borrow(|clear| clear.is_some()) {
            return Ok(());
        }
        let (controller, profile, log) = (controller.clone(), profile.clone(), log.clone());
        let clear = move || {
            let mut parent = HWND::default();
            // SAFETY: COM and window calls on the UI thread.
            let shown = unsafe {
                controller.ParentWindow(&mut parent).is_ok() && {
                    let window = GetAncestor(parent, GA_ROOT);
                    IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool()
                }
            };
            // A window that is shown stays as it is.
            if shown {
                return;
            }
            let done = log.clone();
            let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
                match result {
                    Ok(()) => done("cache cleared"),
                    Err(e) => done(&format!("cache not cleared: {e}")),
                }
                Ok(())
            }));
            // SAFETY: as above.
            if let Err(e) = unsafe { profile.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, &handler) }
            {
                log(&format!("cache not cleared: {e}"));
            }
        };
        // SAFETY: a timer of this thread, with no window.
        if unsafe { SetTimer(None, 0, CLEAR_AFTER.as_millis() as u32, Some(timer_fired)) } != 0 {
            PENDING.set(ManuallyDrop::new(Some(Box::new(clear))));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: as above; the web view keeps the handler.
    if let Err(e) = unsafe { page.add_DocumentTitleChanged(&heard, &mut token) } {
        failed(&format!("cache not cleared: {e}"));
    }
}

/// What another start asks of the running copy.
#[derive(Clone, Copy)]
pub enum Ask {
    Show,
    Quit,
}

/// The named events of the running copy. A QA run has names of its own.
pub struct Instance {
    show: HANDLE,
    quit: HANDLE,
}

fn event(name: &str) -> windows::core::Result<(HANDLE, bool)> {
    // SAFETY: an auto-reset event with a name that outlives the call. The handle is kept
    // until the process ends.
    unsafe {
        let handle = CreateEventW(None, false, false, &HSTRING::from(name))?;
        Ok((handle, GetLastError() == ERROR_ALREADY_EXISTS))
    }
}

/// `Some` for the first copy. A later one passes `ask` on to it and gets `None`.
pub fn claim(qa: bool, ask: Ask) -> windows::core::Result<Option<Instance>> {
    let base = if qa { "Local\\liquid-mini-qa" } else { "Local\\liquid-mini" };
    let (show, running) = event(&format!("{base}-show"))?;
    let (quit, _) = event(&format!("{base}-quit"))?;
    if !running {
        return Ok(matches!(ask, Ask::Show).then_some(Instance { show, quit }));
    }
    // SAFETY: our own handles to the running copy's events. This process was just started by
    // the user, so it may hand its right to take the foreground on.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(match ask {
            Ask::Show => show,
            Ask::Quit => quit,
        })?;
    }
    Ok(None)
}

impl Instance {
    /// Calls `heard` on a thread of its own for everything later starts ask.
    pub fn listen(self, heard: impl Fn(Ask) + Send + 'static) {
        let (show, quit) = (self.show.0 as usize, self.quit.0 as usize);
        std::thread::spawn(move || {
            let handles = [HANDLE(show as *mut _), HANDLE(quit as *mut _)];
            loop {
                // SAFETY: two event handles that stay open for the life of the process.
                let which = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                match which.0.wrapping_sub(WAIT_OBJECT_0.0) {
                    0 => heard(Ask::Show),
                    1 => heard(Ask::Quit),
                    _ => return,
                }
            }
        });
    }
}

/// The primary screen's work area (without the taskbar or the dock) and its whole area.
pub fn primary_screen() -> Option<(Rect, Rect)> {
    let rect = |r: RECT| Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: a struct of the size it says, for the primary monitor.
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
    }
    Some((rect(info.rcWork), rect(info.rcMonitor)))
}

/// Opens a web address in the default browser. Only pass what `policy` calls `Browser`.
pub fn open_in_browser(address: &str) {
    // SAFETY: strings that live through the call, no parameters and no directory.
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(address), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub fn error_box(text: &str) {
    // SAFETY: strings that live through the call, no owner window.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("liquid-mini"), MB_ICONERROR);
    }
}
