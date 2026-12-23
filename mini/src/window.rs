//! The window, its web view and the tray icon.

use std::borrow::Cow;
use std::error::Error;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use liquid_mini::policy::{self, Decision};
use liquid_mini::{place, qa as test_page};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::http::{Response, header};
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

use crate::platform::{self, Ask};

const HOME: &str = "https://music.youtube.com/";
/// Where WebView2 serves the `qa` protocol.
const QA_ORIGIN: &str = "http://qa.localhost/";
/// wry's own default switches SmartScreen off; this leaves it on.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";

enum Signal {
    Show,
    Quit,
    /// An allowed page asked for a window of its own: it goes in the one there is.
    Load(String),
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

/// Whether the window may load `address`; a web page elsewhere goes to the browser.
fn route(address: &str, qa: bool, log: &Log) -> bool {
    if qa && address.starts_with(QA_ORIGIN) {
        return true;
    }
    match policy::decide(address) {
        Decision::Stay => true,
        Decision::Browser => {
            if qa {
                log.line(&format!("action browser {address}"));
            } else {
                platform::open_in_browser(address);
            }
            false
        }
        Decision::Block => false,
    }
}

fn data_dir(qa: bool) -> Result<PathBuf, Box<dyn Error>> {
    if qa {
        return Ok(std::env::temp_dir().join("liquid-mini-qa"));
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("liquid-taskbar").join("mini"))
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
    let Some(instance) = platform::claim(qa, ask)? else { return Ok(()) };

    let data = data_dir(qa)?;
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
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_url(if qa { QA_ORIGIN } else { HOME })
        .with_navigation_handler({
            let log = log.clone();
            move |address| route(&address, qa, &log)
        })
        .with_new_window_req_handler({
            let (log, proxy) = (log.clone(), proxy.clone());
            move |address, _| {
                if route(&address, qa, &log) && address != "about:blank" {
                    let _ = proxy.send_event(Signal::Load(address));
                }
                NewWindowResponse::Deny
            }
        });
    if qa {
        let clip = test_page::silence(test_page::CLIP_SECONDS);
        builder = builder
            .with_custom_protocol("qa".into(), move |_, request| {
                let (kind, body) = if request.uri().path() == "/clip.wav" {
                    ("audio/wav", clip.clone())
                } else {
                    ("text/html", test_page::PAGE.as_bytes().to_vec())
                };
                let mut response = Response::new(Cow::Owned(body));
                response.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static(kind));
                response
            })
            .with_document_title_changed_handler({
                let log = log.clone();
                move |title| log.line(&format!("title {title}"))
            });
    }
    let webview = builder.build(&window)?;
    show(&window);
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
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(if qa { "liquid-mini QA" } else { "YouTube Music" })
            .with_icon(Icon::from_rgba(rgba, side, side)?),
    );

    // Held in options so Quit can drop them: `run` never returns, so nothing else would.
    let mut webview = Some(webview);
    let mut tray = None;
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
            Event::UserEvent(Signal::Quit) => {
                log.line("quit");
                tray.take();
                webview.take();
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}
