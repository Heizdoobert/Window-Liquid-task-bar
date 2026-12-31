//! The dock's glass: the look in force, the wallpaper behind each screen, and the pictures
//! `gfx.rs` draws with. The material itself (shapes, light, blur, colours) is in the
//! `liquid-look` crate, which has no Windows in it and is tested everywhere.
//!
//! Live glass bends the screen on the GPU (`gfx::Gfx::draw_glass`). Wallpaper and solid glass
//! are one picture made here, again only when the dock moves or the wallpaper changes.

use crate::draw::Color;
use crate::glass::{self, Screen};
use liquid_look::glass::{Pane, bend, bend_map, light};
use liquid_look::mode::{GlassMode, ModeConfig, choose};
use liquid_look::style::Style;
use liquid_look::theme::{self, Theme};
pub use liquid_look::wallpaper::Backdrop;
use liquid_look::wallpaper::{self, Area, Fit};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

thread_local! {
    /// The look in force. Only the UI thread draws.
    static STYLE: RefCell<Option<Rc<Style>>> = const { RefCell::new(None) };
}

/// The look in force; the default theme until `restyle` is called.
pub fn style() -> Rc<Style> {
    if let Some(s) = STYLE.with_borrow(Clone::clone) {
        return s;
    }
    restyle(Theme::default(), ModeConfig::default(), 30, glass::system());
    style()
}

/// The wooden frame's look (`Style::framed`), in force until this is dropped. For `draw_bar`
/// alone: panels, menus and the launcher draw with the look kept here.
pub struct Framed(Rc<Style>);

pub fn framed(phase: liquid_look::sprites::Phase) -> Framed {
    let kept = style();
    STYLE.with_borrow_mut(|s| *s = Some(Rc::new(kept.framed(phase))));
    Framed(kept)
}

impl Drop for Framed {
    fn drop(&mut self) {
        STYLE.with_borrow_mut(|s| *s = Some(self.0.clone()));
    }
}

/// Works out the look from the settings and the system's state (`glass::system`, with `no_gpu`
/// and `capture_lost` filled in). True when it changed: everything must then be drawn again.
pub fn restyle(theme: Theme, config: ModeConfig, max_fps: u32, sys: glass::System) -> bool {
    let new = Style::new(theme, sys.dark, choose(config, sys.env), max_fps, sys.contrast);
    STYLE.with_borrow_mut(|s| {
        let changed = s.as_deref() != Some(&new);
        if changed {
            *s = Some(Rc::new(new));
        }
        changed
    })
}

/// Theme colours for `gfx`: `style().text(Fill::None).into()`.
impl From<theme::Color> for Color {
    fn from(c: theme::Color) -> Color {
        Color(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, 1.0)
    }
}

impl From<theme::Paint> for Color {
    fn from(p: theme::Paint) -> Color {
        Color::from(p.color).alpha(p.opacity)
    }
}

// ---------- Wallpaper ----------

/// A text value under HKEY_CURRENT_USER.
fn user_text(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: reads into a local buffer of the size given.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    if r.is_err() {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// A wallpaper file, how Windows fits it, and the colour around it (BGR).
type Wallpaper = (Option<String>, Fit, [u8; 3]);

/// This screen's own wallpaper, as Windows' `IDesktopWallpaper` gives it.
fn screen_wallpaper(screen: &Screen) -> Result<Wallpaper> {
    // SAFETY: COM calls on an object owned here; the strings it returns are freed once read.
    unsafe {
        let take = |p: PWSTR| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0.cast()));
            s
        };
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let fit = match dw.GetPosition()? {
            DWPOS_CENTER => Fit::Center,
            DWPOS_TILE => Fit::Tile,
            DWPOS_STRETCH => Fit::Stretch,
            DWPOS_FIT => Fit::Fit,
            DWPOS_SPAN => Fit::Span,
            _ => Fit::Fill,
        };
        let c = dw.GetBackgroundColor()?.0; // 0x00BBGGRR
        let bg = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        for i in 0..dw.GetMonitorDevicePathCount()? {
            let id = HSTRING::from(take(dw.GetMonitorDevicePathAt(i)?));
            // (A screen that is known but not attached has no rectangle.)
            if dw.GetMonitorRECT(&id).is_ok_and(|r| r == screen.area) {
                let path = take(dw.GetWallpaper(&id)?);
                return Ok((Some(path).filter(|p| !p.is_empty()), fit, bg));
            }
        }
        Err(Error::from(E_FAIL))
    }
}

/// The one wallpaper in the user's settings, for when the shell does not answer.
fn saved_wallpaper() -> Wallpaper {
    let path = user_text("Control Panel\\Desktop", "WallPaper").filter(|s| !s.is_empty());
    let tile = user_text("Control Panel\\Desktop", "TileWallpaper").as_deref() == Some("1");
    let fit = match user_text("Control Panel\\Desktop", "WallpaperStyle").as_deref() {
        _ if tile => Fit::Tile,
        Some("6") => Fit::Fit,
        Some("2") => Fit::Stretch,
        Some("0") => Fit::Center,
        Some("22") => Fit::Span,
        _ => Fit::Fill,
    };
    let bg = user_text("Control Panel\\Colors", "Background")
        .and_then(|s| {
            let v: Vec<u8> = s.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            (v.len() == 3).then(|| [v[2], v[1], v[0]])
        })
        .unwrap_or([0x24, 0x20, 0x20]);
    let path = path.filter(|p| std::path::Path::new(p).exists()).or_else(|| {
        // A slideshow or Spotlight: Windows keeps the picture shown last here.
        let t = std::env::var("APPDATA").ok()? + "\\Microsoft\\Windows\\Themes\\TranscodedWallpaper";
        std::path::Path::new(&t).exists().then_some(t)
    });
    (path, fit, bg)
}

fn wallpaper_of(screen: &Screen) -> Wallpaper {
    // A QA run can be given a picture to stand in for the wallpaper (qa\media.ps1 uses its own
    // backdrop, so README pictures show nothing of this PC's).
    if crate::qa()
        && let Ok(p) = std::env::var("GLASSBAR_WALLPAPER")
    {
        return (Some(p), Fit::Fill, [0, 0, 0]);
    }
    screen_wallpaper(screen).unwrap_or_else(|e| {
        crate::log(&format!("wallpaper from the settings: {e}"));
        saved_wallpaper()
    })
}

/// Reads the wallpaper behind `band` of `screen` (screen pixels, cut to the screen), and
/// blurs it. One file decoded and up to a few million pixels: call it when the wallpaper or
/// the band changes, not per frame. Solid glass shows none of it, so nothing is read then: call
/// it again when the mode changes (`restyle`). Any thread with COM may call it: the look is
/// `style`, as `style()` holds it on the UI thread only.
pub fn backdrop(screen: &Screen, band: RECT, style: &Style) -> Backdrop {
    let a = screen.area;
    let (sw, sh) = ((a.right - a.left).max(1) as usize, (a.bottom - a.top).max(1) as usize);
    let x0 = (band.left - a.left).clamp(0, sw as i32 - 1) as usize;
    let x1 = ((band.right - a.left).clamp(x0 as i32 + 1, sw as i32)) as usize;
    let y0 = (band.top - a.top).clamp(0, sh as i32 - 1) as usize;
    let y1 = ((band.bottom - a.top).clamp(y0 as i32 + 1, sh as i32)) as usize;
    let (x, y, w, h) = (a.left + x0 as i32, a.top + y0 as i32, x1 - x0, y1 - y0);
    if style.mode == GlassMode::Solid {
        return Backdrop::unread(x, y, w, h);
    }
    let (path, fit, bg) = wallpaper_of(screen);
    let mut px = [bg[0], bg[1], bg[2], 255].repeat(sw * (y1 - y0));
    if let Some(path) = path
        && let Err(e) = paint_wallpaper(&path, fit, screen, y0, &mut px)
    {
        crate::log(&format!("wallpaper not read: {e}"));
    }
    // (The wallpaper is painted in whole rows, then cut.)
    if w < sw {
        px = crate::layout::crop_columns(&px, sw, x0, x1);
    }
    Backdrop::new(x, y, w, h, px, style, screen.scale)
}

/// Draws the wallpaper, fitted as Windows does, into `out`: the screen's rows from `y0` on.
fn paint_wallpaper(path: &str, fit: Fit, screen: &Screen, y0: usize, out: &mut [u8]) -> Result<()> {
    let a = screen.area;
    let (sw, sh) = ((a.right - a.left).max(1) as usize, (a.bottom - a.top).max(1) as usize);
    let h = out.len() / 4 / sw;
    let on: Area = (a.left, a.top, sw as u32, sh as u32);
    // SAFETY: WIC objects owned here; buffers sized from the sizes passed to CopyPixels.
    unsafe {
        let metric = |m| GetSystemMetrics(m);
        let all: Area = (metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN).max(1) as u32, metric(SM_CYVIRTUALSCREEN).max(1) as u32);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut iw, mut ih) = (0u32, 0u32);
        frame.GetSize(&mut iw, &mut ih)?;
        if iw == 0 || ih == 0 {
            return Err(Error::from(E_FAIL));
        }
        let (ox, oy, dw, dh) = wallpaper::place(fit, (iw, ih), on, all);
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
        if fit == Fit::Tile {
            let mut tile = vec![0u8; dw as usize * dh as usize * 4];
            conv.CopyPixels(std::ptr::null(), dw * 4, &mut tile)?;
            for (i, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (tx, ty) = (i % sw % dw as usize, (y0 + i / sw) % dh as usize);
                p.copy_from_slice(&tile[(ty * dw as usize + tx) * 4..][..4]);
            }
            return Ok(());
        }
        // Only the part of the picture that overlaps the band.
        let (left, right) = (ox.max(0), (ox + dw as i32).min(sw as i32));
        let (top, bottom) = (oy.max(y0 as i32), (oy + dh as i32).min((y0 + h) as i32));
        if right <= left || bottom <= top {
            return Ok(());
        }
        let (cw, ch) = ((right - left) as usize, (bottom - top) as usize);
        let rect = WICRect { X: left - ox, Y: top - oy, Width: cw as i32, Height: ch as i32 };
        let mut part = vec![0u8; cw * ch * 4];
        conv.CopyPixels(&rect, (cw * 4) as u32, &mut part)?;
        for (y, row) in part.chunks(cw * 4).enumerate() {
            let dst = ((top as usize - y0 + y) * sw + left as usize) * 4;
            for (d, s) in out[dst..dst + cw * 4].as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
                // Premultiplied: a see-through picture shows the background colour.
                for c in 0..3 {
                    d[c] = (s[c] as u32 + d[c] as u32 * (255 - s[3] as u32) / 255).min(255) as u8;
                }
            }
        }
        Ok(())
    }
}

// ---------- Glass ----------

/// A pane of glass inside its window, in window pixels. `radius` 0 is a docked bar: it spans
/// the screen and only its inner edge is glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// `Pane::edge_below`.
    pub edge_below: bool,
    /// `Pane::panel`.
    pub panel: bool,
}

impl Shape {
    /// A `w` x `h` pane `room` pixels below its window's top, its glass edge at the top if docked.
    pub fn new(room: f32, w: f32, h: f32, radius: f32, _s: f32, _bold: bool) -> Shape {
        Shape { x: 0.0, y: room, w, h, radius, edge_below: false, panel: false }
    }

    /// The outline, as points around it, for the mask that cuts the glass.
    pub fn outline(&self) -> Vec<(f32, f32)> {
        let (x0, y0, x1, y1) = (self.x, self.y, self.x + self.w, self.y + self.h);
        let r = self.radius.min(self.h / 2.0).min(self.w / 2.0);
        if r <= 0.0 {
            return vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        }
        let corners = [(x0 + r, y0 + r, 180.0f32), (x1 - r, y0 + r, 270.0), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, 90.0)];
        corners
            .into_iter()
            .flat_map(|(cx, cy, from)| {
                (0..=24).map(move |k| {
                    let a = (from + 90.0 * k as f32 / 24.0).to_radians();
                    (cx + r * a.cos(), cy + r * a.sin())
                })
            })
            .collect()
    }

    fn pane(&self, ww: usize, wh: usize, s: f32) -> Pane {
        Pane { window: (ww, wh), x: self.x, y: self.y, w: self.w, h: self.h, radius: self.radius, edge_below: self.edge_below, panel: self.panel, scale: s }
    }
}

/// A pane's two pictures (see `glass_maps`): how it bends, and its light.
pub type Maps = (Vec<u8>, Vec<u8>);

/// The live glass's two pictures for a `ww` x `wh` window at `s` pixels per DIP: the map for
/// Direct2D's displacement effect, and the shadow, tint and rim drawn over the result. `scale`
/// is always `bend_scale(s)`.
pub fn glass_maps(ww: usize, wh: usize, shape: &Shape, s: f32, _scale: f32) -> Maps {
    let (pane, style) = (shape.pane(ww, wh, s), style());
    (bend_map(&pane, &style.theme.glass), light(&pane, &style.theme.glass, style.palette(), false))
}

/// The displacement effect's scale at `s` pixels per DIP.
pub fn bend_scale(s: f32) -> f32 {
    bend(&style().theme.glass, s).scale
}

/// Wallpaper or solid glass for a `ww` x `wh` window at screen point (`wx`, `wy`), as
/// premultiplied BGRA rows. Solid does not read the backdrop.
pub fn picture(b: &Backdrop, wx: i32, wy: i32, ww: usize, wh: usize, shape: &Shape, s: f32) -> Vec<u8> {
    wallpaper::compose(b, (wx, wy), &shape.pane(ww, wh, s), &style())
}
