//! The window, its web view and the tray icon.

use std::error::Error;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::sync::mpsc::SyncSender;

#[cfg(windows)]
use liquid_mini::memory::{Level, Memory};
use liquid_mini::policy::{self, Decision};
use liquid_mini::place;
#[cfg(target_os = "linux")]
use liquid_mini::search::Request;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

use crate::platform::{self, Ask};

const HOME: &str = "https://music.youtube.com/";

enum Signal {
    Show,
    Quit,
    /// An allowed page asked for a window of its own: it goes in the one there is.
    Load(String),
    /// `--search` or `--play`.
    #[cfg(target_os = "linux")]
    Page(Request, SyncSender<platform::Answer>),
}

/// Lines of a QA run, for the script that checks it.
#[derive(Clone)]
struct Log(Option<PathBuf>);

impl Log {
    fn line(&self, text: &str) {
        let Some(path) = &self.0 else { return };
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{at} {text}");
        }
    }
}

/// Whether the window may load `address`; a web page elsewhere goes to the browser. `local`
/// is where a QA run's own page is served.
fn route(address: &str, local: Option<&str>, log: &Log) -> bool {
    if local.is_some_and(|origin| address.starts_with(origin)) {
        return true;
    }
    match policy::decide(address) {
        Decision::Stay => true,
        Decision::Browser => {
            if local.is_some() {
                log.line(&format!("action browser {address}"));
            } else {
                platform::open_in_browser(address);
            }
            false
        }
        Decision::Block => false,
    }
}

/// An amber play triangle, drawn here so there is no image file to decode.
fn icon_pixels() -> (Vec<u8>, u32) {
    const SIZE: u32 = 32;
    let mut rgba = vec![0; (SIZE * SIZE * 4) as usize];
    for y in 4..28u32 {
        let width = 2 * (12 - y.abs_diff(16).min(12));
        for x in 8..8 + width {
            let at = ((y * SIZE + x) * 4) as usize;
            rgba[at..at + 4].copy_from_slice(&[0xf5, 0xb3, 0x42, 0xff]);
        }
    }
    (rgba, SIZE)
}

fn show(window: &Window) {
    // A minimized window reports a size of its own.
    window.set_minimized(false);
    let scale = window.primary_monitor().map_or(1.0, |m| m.scale_factor());
    if let Some((work, screen)) = platform::primary_screen() {
        let (outer, inner) = (window.outer_size(), window.inner_size());
        let to = place::fit(work, screen, (outer.width as i32, outer.height as i32), scale);
        let size = ((to.right - to.left) as u32, (to.bottom - to.top) as u32);
        if size != (outer.width, outer.height) {
            // Sizes are set without the frame.
            let frame = (outer.width - inner.width, outer.height - inner.height);
            window.set_inner_size(PhysicalSize::new(size.0.saturating_sub(frame.0), size.1.saturating_sub(frame.1)));
        }
        window.set_outer_position(PhysicalPosition::new(to.left, to.top));
    }
    window.set_visible(true);
    window.set_focus();
}

pub fn run(qa: bool, ask: Ask) -> Result<(), Box<dyn Error>> {
    #[cfg(target_os = "linux")]
    let background = matches!(ask, Ask::Background);
    #[cfg(not(target_os = "linux"))]
    let background = false;
    let Some(instance) = platform::claim(qa, ask)? else { return Ok(()) };

    platform::prepare()?;
    let data = platform::data_dir(qa)?;
    std::fs::create_dir_all(&data)?;
    let log = Log(qa.then(|| data.join("qa.log")));

    let event_loop = EventLoopBuilder::<Signal>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let proxy = proxy.clone();
        instance.listen(move |ask| {
            let _ = proxy.send_event(match ask {
                Ask::Show => Signal::Show,
                Ask::Quit => Signal::Quit,
                #[cfg(target_os = "linux")]
                Ask::Background => return,
                #[cfg(target_os = "linux")]
                Ask::Page(request, reply) => Signal::Page(request, reply),
            });
        });
    }

    let (rgba, side) = icon_pixels();
    let window = WindowBuilder::new()
        .with_title(if qa { "liquid-mini QA" } else { "YouTube Music" })
        .with_inner_size(LogicalSize::new(place::WIDTH, place::HEIGHT))
        .with_window_icon(tao::window::Icon::from_rgba(rgba.clone(), side, side).ok())
        // A maximized window would come back large after a hide.
        .with_maximizable(false)
        .with_visible(false)
        .build(&event_loop)?;

    let mut context = WebContext::new(Some(data.join("webview")));
    let mut builder = WebViewBuilder::new_with_web_context(&mut context);
    let mut local = None;
    if qa {
        let (served, origin) = platform::qa_page(builder)?;
        builder = served.with_url(&origin).with_document_title_changed_handler({
            let log = log.clone();
            move |title| log.line(&format!("title {title}"))
        });
        local = Some(origin);
    } else {
        builder = builder.with_url(HOME);
    }
    let builder = builder.with_new_window_req_handler({
        let (log, proxy, local) = (log.clone(), proxy.clone(), local.clone());
        move |address, _| {
            if route(&address, local.as_deref(), &log) && address != "about:blank" {
                let _ = proxy.send_event(Signal::Load(address));
            }
            NewWindowResponse::Deny
        }
    });
    let webview = platform::build_web_view(builder, &window, {
        let log = log.clone();
        move |address| route(address, local.as_deref(), &log)
    })?;
    #[cfg(target_os = "linux")]
    platform::clear_cache_on_new_song(&webview, {
        let log = log.clone();
        move |text| log.line(text)
    });
    if !background {
        show(&window);
    }
    log.line("started");

    {
        let proxy = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = proxy.send_event(if e.id == "quit" { Signal::Quit } else { Signal::Show });
        })));
    }
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = proxy.send_event(Signal::Show);
        }
    }));

    let menu = Menu::new();
    menu.append(&MenuItem::with_id("show", "Show", true, None))?;
    menu.append(&MenuItem::with_id("quit", "Quit", true, None))?;
    let mut tray_builder = Some(
        TrayIconBuilder::new()
            .with_id("liquid-mini")
            .with_title(if qa { "liquid-mini QA" } else { "YouTube Music" })
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(if qa { "liquid-mini QA" } else { "YouTube Music" })
            .with_icon(Icon::from_rgba(rgba, side, side)?),
    );

    // Held in options so Quit can drop them: `run` never returns, so nothing else would.
    let mut webview = Some(webview);
    let mut tray = None;
    #[cfg(windows)]
    let mut memory = Memory::default();
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            // The tray icon needs a running message loop.
            Event::NewEvents(StartCause::Init) => {
                if let Some(builder) = tray_builder.take() {
                    match builder.build() {
                        Ok(icon) => tray = Some(icon),
                        // Without an icon there is no Quit; `--quit` and a second start still work.
                        Err(e) => log.line(&format!("tray failed {e}")),
                    }
                    log.line(&format!("tray {}", tray.is_some()));
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                window.set_visible(false);
                log.line("hidden");
            }
            Event::UserEvent(Signal::Show) => {
                show(&window);
                log.line("shown");
            }
            Event::UserEvent(Signal::Load(address)) => {
                if let Some(view) = &webview {
                    let _ = view.load_url(&address);
                }
            }
            #[cfg(target_os = "linux")]
            Event::UserEvent(Signal::Page(request, reply)) => {
                if let Some(view) = &webview {
                    // A QA run never goes to the real site.
                    if qa {
                        let _ = reply.send(Err("not in a QA run".into()));
                    } else {
                        platform::ask_page(view, request, reply);
                    }
                }
            }
            Event::UserEvent(Signal::Quit) => {
                log.line("quit");
                tray.take();
                webview.take();
                *flow = ControlFlow::Exit;
            }
            // Every way to hide, minimize or show the window ends here, also from outside.
            #[cfg(windows)]
            Event::MainEventsCleared => {
                if let Some(view) = &webview
                    && let Some(level) = memory.change(window.is_visible(), window.is_minimized())
                {
                    match platform::set_memory_level(view, level) {
                        Ok(()) => log.line(match level {
                            Level::Low => "memory low",
                            Level::Normal => "memory normal",
                        }),
                        Err(e) if memory.failed() => log.line(&format!("memory level not set: {e}")),
                        Err(_) => {}
                    }
                }
            }
            _ => {}
        }
    })
}
