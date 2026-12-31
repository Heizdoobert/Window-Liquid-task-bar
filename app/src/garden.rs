//! The garden on a dock's top edge: a layered window the mouse passes through, over the picture
//! `liquid_look::garden` composes. The dock owns it, so it stays above the dock and goes with it.
//! Windows keeps the picture, so a lost graphics device takes nothing from it.

use std::sync::atomic::{AtomicBool, Ordering};

use liquid_look::garden::{ABOVE, ROWS, scene};
use liquid_look::motion::Animated;
use liquid_look::sprites::{Moment, cell, enlarge};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::logic::{Front, fade, garden_hidden};
use crate::ui::App;

pub struct Garden {
    pub window: Option<HWND>,
    /// What the picture was last made for (cells wide, cell size, moment), and whether Windows
    /// took it.
    key: Option<(u32, u32, Moment, bool)>,
    drawn: bool,
    at: (i32, i32),
    /// The window is on screen, also while it fades.
    pub shown: bool,
    /// The window's constant alpha, as Windows last took it.
    pub alpha: u8,
    strength: Animated,
    /// A fade waits for its next step (`slide_step`).
    pub fading: bool,
    /// The screen's front window is maximized or fills it (`front_changed`).
    blocked: bool,
    /// What fills the screen is a full-screen program, not a maximized one: no fade then.
    full: bool,
}

/// A failure is logged once; the dock works on without its garden.
static FAILED: AtomicBool = AtomicBool::new(false);

fn failed(what: &str, e: windows::core::Error) {
    if !FAILED.swap(true, Ordering::Relaxed) {
        crate::log(&format!("garden {what}: {e}"));
    }
}

pub extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Sized in pixels by `sync`: Windows' own resizing for a new scale would stretch it.
    if msg == WM_DPICHANGED {
        return LRESULT(0);
    }
    // SAFETY: default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The hidden garden window of the dock `owner`. (No `SetLayeredWindowAttributes` on it:
/// `UpdateLayeredWindow` would then fail.)
pub fn create(class: PCWSTR, owner: HWND) -> Garden {
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    // SAFETY: creates a popup of a class registered at the start, owned by our own window.
    let window = unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(ex, class, w!(""), WS_POPUP, 0, 0, 1, 1, Some(owner), None, Some(inst.into()), None)
    };
    let window = window.map_err(|e| failed("window", e)).ok();
    Garden { window, key: None, drawn: false, at: (0, 0), shown: false, alpha: 0, strength: Animated::new(0.0, false), fading: false, blocked: false, full: false }
}

/// Shows, moves, redraws, fades or hides dock `i`'s garden, as the dock now is. Does nothing
/// when that is what is on screen already.
pub fn sync(app: &mut App, i: usize) {
    let on = app.store.flag("garden") && crate::view::edge(app) == crate::layout::Edge::Bottom && !crate::liquid::style().high_contrast();
    let moment = app.status.moment;
    let still = app.gfx.away || !crate::glass::motion_allowed(app.gfx.software());
    let m = crate::view::metrics(app);
    let rounded = !m.frame && m.radius > 0.0;
    let b = &mut app.bars[i];
    let k = cell(b.h as f32);
    let cells = b.w.max(0) as u32 / k;
    // (An auto-hiding dock takes its garden down with it while it fades.)
    let at = (b.x, b.y + b.slide_y - ABOVE * k as i32);
    let g = &mut b.garden;
    let Some(window) = g.window else { return };
    let mut wanted = on && !b.covered && b.shown >= 1.0 && !g.blocked && cells > 0;
    if wanted && g.key != Some((cells, k, moment, rounded)) {
        g.key = Some((cells, k, moment, rounded));
        let picture = scene(moment, cells, rounded);
        let size = SIZE { cx: (cells * k) as i32, cy: (ROWS * k) as i32 };
        match show_picture(window, at, size, &enlarge(&picture, k), g.alpha) {
            Ok(()) => {
                (g.drawn, g.at) = (true, at);
                let (phase, season) = (format!("{:?}", moment.phase), format!("{:?}", moment.season));
                crate::log(&format!("garden drawn {cells}x{ROWS} k{k} {} {}", phase.to_lowercase(), season.to_lowercase()));
            }
            Err(e) => {
                g.drawn = false;
                failed("picture", e);
            }
        }
    }
    wanted &= g.drawn;
    let now = crate::now();
    // Never a fade over a full-screen program: the garden is topmost.
    let at_once = still || (!wanted && (b.covered || g.full));
    fade(&mut g.strength, now, wanted, at_once);
    // The frames of the docks' slide pace the fade too; with no thread for them there is none.
    if !g.fading && !g.strength.settled(now) && !crate::start_slide(app.main) {
        fade(&mut g.strength, now, wanted, true);
    }
    g.fading = !g.strength.settled(now);
    if wanted || g.fading {
        // Before the window shows: it keeps the alpha it had when it was last hidden.
        let alpha = (g.strength.value(now) * 255.0).round() as u8;
        if alpha != g.alpha {
            match set_alpha(window, alpha) {
                Ok(()) => g.alpha = alpha,
                // No fade then: the next draw sends the whole picture at where it was going.
                // (With the alpha noted as that, nothing asks for this change again.)
                Err(e) => {
                    failed("fade", e);
                    fade(&mut g.strength, now, wanted, true);
                    (g.fading, g.key, g.alpha) = (false, None, if wanted { 255 } else { 0 });
                    b.dirty = true;
                }
            }
        }
    }
    if !wanted && !g.fading {
        if g.shown {
            g.shown = false;
            // SAFETY: hides our own window.
            unsafe {
                let _ = ShowWindow(window, SW_HIDE);
            }
        }
        return;
    }
    // Switched off: it fades where it is.
    let at = if on { at } else { g.at };
    if g.shown && g.at == at {
        return;
    }
    let came = !g.shown;
    (g.shown, g.at) = (true, at);
    // SAFETY: moves and shows our own window without activating it.
    let moved = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), at.0, at.1, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW) };
    if let Err(e) = moved {
        failed("place", e);
    }
    if came {
        under_popups(app, i);
    }
}

/// After dock `i` or its garden went to the top: the open launcher goes over them again, then its pop-up.
pub fn under_popups(app: &App, i: usize) {
    if !app.bars[i].garden.shown {
        return;
    }
    for window in [app.launcher.hwnd, app.popup.hwnd] {
        // SAFETY: restacks our own visible window without moving or activating it.
        unsafe {
            if IsWindowVisible(window).as_bool() {
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }
}

/// Notes for each screen whether its front window is maximized or fills it, for the next `sync`
/// of each dock. The window in front (`front`) speaks for its screen when it is one the dock
/// lists or fills the screen; else, and for the other screens, the topmost listed window does.
pub fn front_changed(app: &mut App, front: isize) {
    let listed = |h: HWND| app.tracker.tasks.iter().any(|t| t.hwnd == h.0 as isize);
    let at = |h: HWND, pinned| {
        let screen = crate::glass::screen_of_window(h)?.handle;
        // SAFETY: reads which window owns this one.
        let owner = unsafe { GetAncestor(h, GA_ROOTOWNER) };
        // A dialog keeps its maximized program's garden away.
        let owner_blocks = owner != h && blocks(owner) && crate::glass::screen_of_window(owner).is_some_and(|s| s.handle == screen);
        let fills = crate::ui::covers_screen(h) || (owner_blocks && crate::ui::covers_screen(owner));
        Some((Front { screen, blocks: blocks(h) || owner_blocks, pinned }, fills))
    };
    let front = HWND(front as *mut _);
    let mut noted = Vec::new();
    if !front.is_invalid() && (listed(front) || crate::ui::covers_screen(front)) {
        noted.extend(at(front, false));
    }
    // SAFETY: walks the top-level windows from the top down.
    let top = unsafe { GetTopWindow(None) }.ok();
    // SAFETY: the window under one. (Bounded: the order can change during the walk.)
    let all = std::iter::successors(top, |&h| unsafe { GetWindow(h, GW_HWNDNEXT) }.ok()).take(10_000);
    for h in all.filter(|&h| listed(h)) {
        // SAFETY: reads a window's state and style.
        let (away, ex) = unsafe { (IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool(), GetWindowLongW(h, GWL_EXSTYLE) as u32) };
        if !away && !crate::tasks::cloaked(h) {
            noted.extend(at(h, ex & WS_EX_TOPMOST.0 != 0));
        }
    }
    let (windows, fills): (Vec<Front>, Vec<bool>) = noted.into_iter().unzip();
    let screens: Vec<isize> = app.bars.iter().map(|b| b.screen.handle).collect();
    for (b, hidden) in app.bars.iter_mut().zip(garden_hidden(&screens, &windows)) {
        b.garden.blocked = hidden;
    }
    let full: Vec<Front> = windows.iter().zip(&fills).map(|(w, &blocks)| Front { blocks, ..*w }).collect();
    for (b, full) in app.bars.iter_mut().zip(garden_hidden(&screens, &full)) {
        b.garden.full = full;
    }
}

/// Ends dock `i`'s fade where it was going.
pub fn finish_fade(app: &mut App, i: usize) {
    let g = &mut app.bars[i].garden;
    if g.fading {
        g.strength = Animated::new(g.strength.target(), false);
        // Or a fade this `sync` starts would count as running, with no frames to pace it.
        g.fading = false;
        sync(app, i);
    }
}

fn blocks(h: HWND) -> bool {
    // SAFETY: reads a window's state.
    let maximized = unsafe { IsZoomed(h).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    (maximized && !crate::tasks::cloaked(h)) || crate::ui::covers_screen(h)
}

/// The picture under the pointer while a shelf item is dragged: a window like the garden's, on
/// top of everything, that the mouse passes through. Moved without drawing again.
pub fn ghost(class: PCWSTR, at: (i32, i32), size: (i32, i32), pixels: &[u8]) -> Option<HWND> {
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    // SAFETY: creates a popup of a class registered at the start.
    let window = unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(ex, class, w!("shelf-drag"), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None)
    };
    let window = window.map_err(|e| failed("drag window", e)).ok()?;
    if let Err(e) = show_picture(window, at, SIZE { cx: size.0, cy: size.1 }, pixels, 255) {
        failed("drag picture", e);
        drop_ghost(window);
        return None;
    }
    move_ghost(window, at);
    Some(window)
}

pub fn move_ghost(window: HWND, at: (i32, i32)) {
    // SAFETY: moves and shows our own window without activating it.
    let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), at.0, at.1, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW) };
}

pub fn drop_ghost(window: HWND) {
    // SAFETY: destroys our own window.
    let _ = unsafe { DestroyWindow(window) };
}

/// The constant alpha over the picture's own.
fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 }
}

/// Changes the layered window's constant alpha alone: Windows keeps the picture it has.
fn set_alpha(window: HWND, alpha: u8) -> Result<()> {
    // SAFETY: our own window; with no source only the blending changes.
    unsafe { UpdateLayeredWindow(window, None, None, None, None, None, COLORREF(0), Some(&blend(alpha)), ULW_ALPHA) }
}

/// Gives the layered window its picture (premultiplied BGRA rows, `size`) at `at`.
fn show_picture(window: HWND, at: (i32, i32), size: SIZE, pixels: &[u8], alpha: u8) -> Result<()> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.cx, biHeight: -size.cy, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    // SAFETY: GDI objects made and released here on every path; the section holds `size` pixels
    // of 4 bytes, as many as are copied into it.
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let done = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|dib| {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len().min((size.cx * size.cy * 4) as usize));
            let old = SelectObject(mem, dib.into());
            let (to, from) = (POINT { x: at.0, y: at.1 }, POINT::default());
            let done = UpdateLayeredWindow(window, Some(screen), Some(&to), Some(&size), Some(mem), Some(&from), COLORREF(0), Some(&blend(alpha)), ULW_ALPHA);
            SelectObject(mem, old);
            let _ = DeleteObject(dib.into());
            done
        });
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        done
    }
}
