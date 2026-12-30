//! What only Windows can answer: one running copy, the data folder, the web view, the
//! screen's free area, the default browser and an error box. `platform_linux.rs` is the
//! same for Linux.

use std::borrow::Cow;
use std::error::Error;
use std::path::PathBuf;

use liquid_mini::memory::Level;
use liquid_mini::place::Rect;
use liquid_mini::qa as test_page;
use tao::window::Window;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, POINT, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};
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
