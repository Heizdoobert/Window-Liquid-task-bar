//! What makes a window glass, and the screens Glassbar draws on.
//!
//! The blur comes from the accent policy (`SetWindowCompositionAttribute`, what Windows' own
//! taskbar and Start use). It is not documented, but unlike the documented system backdrops it
//! keeps blurring while the window is inactive, which a taskbar always is. The corners come
//! from DWM's rounded-corner preference. Only the launcher uses these: the dock and the pop-ups
//! draw their own glass, corners and shadow (`liquid.rs`, on `plain` windows).

use liquid_look::mode::{Environment, GlassMode};
use liquid_look::style::Contrast;
use liquid_look::theme::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    /// AABBGGRR.
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

/// Blurs what is behind `hwnd` with the theme's tint (opaque in solid mode and high contrast),
/// and rounds its corners. Again after the look changed. `small` asks for the smaller corner
/// radius (menus, tooltips).
pub fn make_glass(hwnd: HWND, small: bool) {
    let style = crate::liquid::style();
    let tint = style.palette().tint;
    let opacity = if style.mode == GlassMode::Solid { 1.0 } else { tint.opacity };
    let (a, r, g, b) = ((opacity * 255.0) as u32, tint.color.r as u32, tint.color.g as u32, tint.color.b as u32);
    let mut policy = AccentPolicy { state: ACCENT_ENABLE_ACRYLICBLURBEHIND, flags: 2, color: (a << 24) | (b << 16) | (g << 8) | r, animation: 0 };
    // SAFETY: user32's exported function, called with a struct laid out as it expects and
    // alive for the call; DWM attributes on our own window.
    unsafe {
        if let Ok(user32) = GetModuleHandleW(w!("user32.dll"))
            && let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))
        {
            let set: SetWca = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetWca>(f);
            let mut data = CompositionData { attribute: WCA_ACCENT_POLICY, data: (&mut policy as *mut AccentPolicy).cast(), size: std::mem::size_of::<AccentPolicy>() };
            let _ = set(hwnd, &mut data);
        }
        // DWM rounds the corners (smoothly: it is DWM that clips the blur), and draws no border:
        // the drawn rim is the edge.
        let corner = if small { DWMWCP_ROUNDSMALL } else { DWMWCP_ROUND };
        corners(hwnd, corner, 0xFFFF_FFFE);
    }
}

/// A window that draws everything itself, transparent parts included (the dock's liquid
/// glass): square, no border, no blur behind it.
pub fn plain(hwnd: HWND) {
    corners(hwnd, DWMWCP_DONOTROUND, 0xFFFF_FFFE);
}

fn corners(hwnd: HWND, corner: DWM_WINDOW_CORNER_PREFERENCE, border: u32) {
    // SAFETY: DWM attributes on our own window, from locals of the sizes given.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(), 4);
        let dark: BOOL = TRUE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const BOOL).cast(), 4);
        // DWMWA_COLOR_NONE: no border.
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&border as *const u32).cast(), 4);
    }
}

/// Leaves our windows out of screen captures, their own live glass included, or lets them back
/// in. Pass every window that shows live glass, hidden ones too. It also keeps them out of
/// screenshots and screen sharing, so: on before `Gfx::behind_open`, off once no `Behind` is
/// left. Cheap when nothing changes.
///
/// False when Windows refused (all are then let back in): live glass would show itself, so treat
/// the capture as lost.
pub fn hide_from_capture(windows: &[HWND], hide: bool) -> bool {
    let want = if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    let mut changed = false;
    for &hwnd in windows {
        let mut now = 0;
        // SAFETY: a display setting on our own window.
        unsafe {
            if GetWindowDisplayAffinity(hwnd, &mut now).is_ok() && now == want.0 {
                continue;
            }
            if SetWindowDisplayAffinity(hwnd, want).is_err() {
                if hide {
                    hide_from_capture(windows, false);
                }
                return false;
            }
        }
        changed = true;
    }
    if hide && changed {
        // The desktop is put together without them only from its next frame on, and the glass's
        // first picture (`Gfx::behind_seed`) is taken right after this.
        // SAFETY: waits for that frame.
        let _ = unsafe { DwmFlush() };
    }
    true
}

/// Asks for WM_WTSSESSION_CHANGE messages (`liquid_look::watch::session_away`) for `hwnd`, or
/// ends that, which must be done before the window goes. False when Windows refused.
pub fn watch_session(hwnd: HWND, on: bool) -> bool {
    // Declared here: the `windows` crate has them in a feature nothing else needs.
    windows::core::link!("wtsapi32.dll" "system" fn WTSRegisterSessionNotification(hwnd: HWND, flags: u32) -> BOOL);
    windows::core::link!("wtsapi32.dll" "system" fn WTSUnRegisterSessionNotification(hwnd: HWND) -> BOOL);
    const NOTIFY_FOR_THIS_SESSION: u32 = 0;
    // SAFETY: wtsapi32's documented functions, given our own window.
    unsafe { if on { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } else { WTSUnRegisterSessionNotification(hwnd) }.as_bool() }
}

/// What the system asks of the look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct System {
    /// `no_gpu` and `capture_lost` are the caller's to fill in.
    pub env: Environment,
    pub dark: bool,
    pub contrast: Option<Contrast>,
}

/// A number under the user's `Themes\Personalize` key.
fn personalize(name: PCWSTR) -> Option<u32> {
    let (mut v, mut size) = (0u32, 4u32);
    // SAFETY: reads four bytes into a local.
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), name, RRF_RT_REG_DWORD, None, Some((&mut v as *mut u32).cast()), Some(&mut size))
    };
    r.is_ok().then_some(v)
}

/// Reads the system's state. Again on WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_POWERBROADCAST
/// and WM_WTSSESSION_CHANGE.
pub fn system() -> System {
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let mut power = SYSTEM_POWER_STATUS::default();
    let color = |i| {
        // SAFETY: a plain lookup.
        let c = unsafe { GetSysColor(i) }; // 0x00BBGGRR
        Color { r: c as u8, g: (c >> 8) as u8, b: (c >> 16) as u8 }
    };
    // SAFETY: reads into local structs of the sizes given.
    let remote = unsafe {
        let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some((&mut hc as *mut HIGHCONTRASTW).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let _ = GetSystemPowerStatus(&mut power);
        GetSystemMetrics(SM_REMOTESESSION) != 0
    };
    let high_contrast = hc.dwFlags.contains(HCF_HIGHCONTRASTON);
    System {
        env: Environment {
            high_contrast,
            reduced_transparency: personalize(w!("EnableTransparency")) == Some(0),
            battery_saver: power.SystemStatusFlag == 1,
            on_battery: power.ACLineStatus == 0,
            remote_session: remote,
            no_gpu: false,
            capture_lost: false,
        },
        // The taskbar's setting, not the apps'. (Windows' own default is light.)
        dark: personalize(w!("SystemUsesLightTheme")) == Some(0),
        contrast: high_contrast.then(|| Contrast { window: color(COLOR_WINDOW), text: color(COLOR_WINDOWTEXT), highlight: color(COLOR_HIGHLIGHT), highlight_text: color(COLOR_HIGHLIGHTTEXT) }),
    }
}

/// Whether panels may move now (`motion::allowed`): Windows' "Animation effects" on (taken as
/// on when it cannot be asked), a local session, and a GPU (not `software`).
pub fn motion_allowed(software: bool) -> bool {
    let mut on = TRUE;
    // SAFETY: the setting is a BOOL, read into a local.
    let remote = unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut on as *mut BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        GetSystemMetrics(SM_REMOTESESSION) != 0
    };
    liquid_look::motion::allowed(on.as_bool(), remote, software)
}

/// A screen: its whole area, the part not reserved by app bars, and its scale (1.0 at 96 dpi).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub handle: isize,
    pub area: RECT,
    pub work: RECT,
    pub scale: f32,
    pub primary: bool,
}

unsafe extern "system" fn add_screen(m: HMONITOR, _dc: HDC, _r: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the Vec passed by `screens`, alive for the enumeration.
    let list = unsafe { &mut *(data.0 as *mut Vec<Screen>) };
    if let Some(s) = screen_of(m) {
        list.push(s);
    }
    TRUE
}

fn screen_of(m: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: reads into local structs whose sizes they are given.
    unsafe {
        if !GetMonitorInfoW(m, &mut info).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    Some(Screen { handle: m.0 as isize, area: info.rcMonitor, work: info.rcWork, scale: dx as f32 / 96.0, primary: info.dwFlags & 1 != 0 })
}

/// The scale of the screen at `area`.
pub fn scale_at(area: RECT) -> f32 {
    // SAFETY: a plain lookup.
    let m = unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST) };
    screen_of(m).map_or(1.0, |s| s.scale)
}

/// Every screen, the main one first.
pub fn screens() -> Vec<Screen> {
    let mut list: Vec<Screen> = Vec::new();
    // SAFETY: the callback writes into `list`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add_screen), LPARAM((&mut list as *mut Vec<Screen>) as isize));
    }
    list.sort_by_key(|s| !s.primary);
    list
}

/// The screen a window is on.
pub fn screen_of_window(hwnd: HWND) -> Option<Screen> {
    // SAFETY: a plain lookup.
    let m = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    screen_of(m)
}
