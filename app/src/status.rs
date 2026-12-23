//! The dock's right end: network, volume, battery, and the clock, read from Windows. Clicking
//! them opens Glassbar's control center and calendar; Windows' notifications stay one click
//! away in the calendar (`open_notifications`).

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HWND, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::*;
use windows::core::{PCWSTR, implement};

/// WM_APP + 35: the network, the volume or the input language changed (`watch`).
#[allow(dead_code)] // until main.rs handles it
pub const WM_STATUS: u32 = 0x8000 + 35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Net {
    None,
    Wired,
    Wireless,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub net: Net,
    /// Volume from 0 to 100, and muted. None without a sound output.
    pub volume: Option<(u32, bool)>,
    /// Battery percent and charging. None on a PC without a battery.
    pub battery: Option<(u32, bool)>,
    /// The keyboard's language in the window in front ("ENG"). None with only one keyboard
    /// layout installed, or before `watch`.
    pub input: Option<String>,
    pub time: String,
    pub date: String,
}

impl Status {
    pub fn read() -> Status {
        let (time, date) = clock();
        let live = LIVE.lock().ok().and_then(|l| l.clone()).unwrap_or_else(|| Live { net: network(), volume: volume(), input: None });
        Status { net: live.net, volume: live.volume, battery: battery(), input: live.input, time, date }
    }

    /// Made-up values for QA runs (the PC's own change under the run).
    pub fn qa() -> Status {
        Status { net: Net::Wireless, volume: Some((40, false)), battery: Some((80, false)), input: Some("ENG".into()), time: "1:08 PM".into(), date: "12/15/2026".into() }
    }

    pub fn tip(&self) -> String {
        let net = match self.net {
            Net::None => "No internet",
            Net::Wired => "Ethernet",
            Net::Wireless => "Wi-Fi",
        };
        let vol = match self.volume {
            Some((_, true)) => "Muted".to_owned(),
            Some((v, false)) => format!("Volume {v}%"),
            None => "No sound output".into(),
        };
        match self.battery {
            Some((p, c)) => format!("{net}  ·  {vol}  ·  Battery {p}%{}", if c { ", charging" } else { "" }),
            None => format!("{net}  ·  {vol}"),
        }
    }
}

static CLOCK_FORMAT: Mutex<String> = Mutex::new(String::new());

/// The time picture from the settings (`clock_format`); empty for Windows' own.
#[allow(dead_code)] // until main.rs passes it
pub fn set_clock_format(format: &str) {
    if let Ok(mut f) = CLOCK_FORMAT.lock() {
        *f = format.to_owned();
    }
}

/// Milliseconds until the clock shows something else. It is the only thing left to time: Windows
/// has no notice for a new minute.
#[allow(dead_code)] // until main.rs sets its timer with it
pub fn clock_due() -> u32 {
    let seconds = CLOCK_FORMAT.lock().is_ok_and(|f| crate::config::shows_seconds(&f));
    // SAFETY: reads the clock.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    until_next(t.wSecond, t.wMilliseconds, seconds)
}

/// A little after the change, never before it.
fn until_next(second: u16, ms: u16, seconds: bool) -> u32 {
    let whole = if seconds { 0 } else { 59 - u32::from(second.min(59)) };
    whole * 1000 + 1000 - u32::from(ms.min(999)) + 15
}

/// The time and the short date, as the settings or else Windows formats them for this user.
pub fn clock() -> (String, String) {
    use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    let mut t = [0u16; 64];
    let mut d = [0u16; 64];
    // SAFETY: writes into local buffers of the given sizes; null locale and time mean the
    // user's and now.
    unsafe {
        let own = CLOCK_FORMAT.lock().map(|f| f.clone()).unwrap_or_default();
        let nt = if own.is_empty() {
            GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut t))
        } else {
            GetTimeFormatEx(None, Default::default(), None, &windows::core::HSTRING::from(own), Some(&mut t))
        };
        let nd = GetDateFormatEx(None, DATE_SHORTDATE, None, None, Some(&mut d), None);
        let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        (s(&t, nt), s(&d, nd))
    }
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    endpoint_of(eRender)
}

fn endpoint_of(flow: EDataFlow) -> Option<IAudioEndpointVolume> {
    // SAFETY: COM objects created and released here (COM is initialized on the UI thread).
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = e.GetDefaultAudioEndpoint(flow, eConsole).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

pub fn volume() -> Option<(u32, bool)> {
    let v = endpoint().and_then(|ep| volume_of(&ep));
    // The dock may draw before the watching thread hears of a change made here.
    if let Ok(mut l) = LIVE.lock()
        && let Some(l) = l.as_mut()
    {
        l.volume = v;
    }
    v
}

fn volume_of(ep: &IAudioEndpointVolume) -> Option<(u32, bool)> {
    // SAFETY: plain getters.
    unsafe {
        let level = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round() as u32, muted))
    }
}

/// Changes the volume by `step` points (the mouse wheel over the volume icon).
pub fn nudge_volume(step: i32) -> Option<(u32, bool)> {
    if crate::qa() {
        crate::log(&format!("action volume {step:+}"));
        return None;
    }
    let ep = endpoint()?;
    let (now, _) = volume()?;
    let to = (now as i32 + step).clamp(0, 100) as f32 / 100.0;
    // SAFETY: plain setters on the default output.
    unsafe {
        let _ = ep.SetMasterVolumeLevelScalar(to, std::ptr::null());
        if to > 0.0 {
            let _ = ep.SetMute(false, std::ptr::null());
        }
    }
    volume()
}

/// Sets the volume (the control center's slider), unmuting above 0.
pub fn set_volume(pct: u32) -> Option<(u32, bool)> {
    let pct = pct.min(100);
    if crate::qa() {
        crate::log(&format!("action set-volume {pct}"));
        return Some((pct, false));
    }
    let ep = endpoint()?;
    // SAFETY: plain setters on the default output.
    unsafe {
        let _ = ep.SetMasterVolumeLevelScalar(pct as f32 / 100.0, std::ptr::null());
        let _ = ep.SetMute(pct == 0, std::ptr::null());
    }
    volume()
}

/// Mutes the sound, or brings it back.
pub fn toggle_mute(now: Option<(u32, bool)>) -> Option<(u32, bool)> {
    if crate::qa() {
        crate::log("action mute");
        return now.map(|(v, m)| (v, !m));
    }
    let ep = endpoint()?;
    let (_, muted) = volume()?;
    // SAFETY: a plain setter on the default output.
    unsafe {
        let _ = ep.SetMute(!muted, std::ptr::null());
    }
    volume()
}

pub fn battery() -> Option<(u32, bool)> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes into a local struct.
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // 128: no system battery; 255: unknown.
    if s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some((u32::from(s.BatteryLifePercent), s.ACLineStatus == 1))
}

/// How this PC reaches the network: an adapter that is up and has a gateway.
pub fn network() -> Net {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_UNSPEC;
    const IF_TYPE_IEEE80211: u32 = 71;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64> = Vec::new();
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    for _ in 0..3 {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer is `size` bytes, 8-byte aligned; Windows writes a linked list
        // inside it.
        let r = unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size) };
        if r == 0 {
            break;
        }
        if r != 111 {
            // Not ERROR_BUFFER_OVERFLOW: give up.
            return Net::None;
        }
    }
    let mut best = Net::None;
    // SAFETY: walks the list Windows wrote into `buf`, which outlives the walk.
    unsafe {
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() {
                if a.IfType == IF_TYPE_IEEE80211 {
                    if best == Net::None {
                        best = Net::Wireless;
                    }
                } else {
                    best = Net::Wired;
                }
            }
            p = a.Next;
        }
    }
    best
}

// ---------- Changes, as Windows tells of them ----------

/// What the `status` thread keeps up to date.
#[derive(Clone, Debug, PartialEq)]
struct Live {
    net: Net,
    volume: Option<(u32, bool)>,
    input: Option<String>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Volume,
    Device,
    Net,
    Seen(bool),
}

/// Called on Windows' threads: only passes it on.
fn tell(e: Event) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(e);
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeSink;

impl IAudioEndpointVolumeCallback_Impl for VolumeSink_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        tell(Event::Volume);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceSink;

impl IMMNotificationClient_Impl for DeviceSink_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        tell(Event::Device);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            tell(Event::Device);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The default sound output, telling of its changes.
#[derive(Default)]
struct Sound {
    devices: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
    output: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
    /// Windows would not tell (at sign-in its audio service may not run yet).
    deaf: bool,
}

impl Sound {
    /// Follows the output that is the default now.
    fn follow(&mut self) {
        self.deaf = false;
        // SAFETY: COM objects of this thread, kept as long as they are registered.
        unsafe {
            if self.devices.is_none() {
                let sink: IMMNotificationClient = DeviceSink.into();
                self.devices = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok().filter(|e| e.RegisterEndpointNotificationCallback(&sink).is_ok()).map(|e| (e, sink));
                self.deaf = self.devices.is_none();
            }
            if let Some((ep, sink)) = self.output.take() {
                let _ = ep.UnregisterControlChangeNotify(&sink);
            }
            if let Some(ep) = endpoint() {
                let sink: IAudioEndpointVolumeCallback = VolumeSink.into();
                self.deaf |= ep.RegisterControlChangeNotify(&sink).is_err();
                self.output = Some((ep, sink));
            }
        }
    }
    fn volume(&self) -> Option<(u32, bool)> {
        self.output.as_ref().and_then(|(ep, _)| volume_of(ep))
    }
}

/// Asks Windows to tell of network changes, for as long as the program runs.
fn follow_network() -> bool {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::Networking::WinSock::AF_UNSPEC;
    unsafe extern "system" fn route(_: *const core::ffi::c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
        tell(Event::Net);
    }
    unsafe extern "system" fn interface(_: *const core::ffi::c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
        tell(Event::Net);
    }
    let (mut a, mut b) = (HANDLE::default(), HANDLE::default());
    // SAFETY: the callbacks are plain functions and take no context.
    unsafe { NotifyRouteChange2(AF_UNSPEC, Some(route), std::ptr::null(), false, &mut a).is_ok() && NotifyIpInterfaceChange(AF_UNSPEC, Some(interface), None, false, &mut b).is_ok() }
}

/// Keeps the network, the volume and the input language up to date on a thread of its own, and
/// posts `WM_STATUS` to the main window when one changed; `Status::read` then no longer asks
/// Windows for them. Battery changes come to the window itself, as `WM_POWERBROADCAST`.
#[allow(dead_code)] // until main.rs starts it
pub fn watch(hwnd: HWND) {
    use windows::Win32::System::Power::RegisterPowerSettingNotification;
    use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING};
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
    let (tx, rx) = channel();
    if crate::qa() || EVENTS.set(tx).is_err() {
        return;
    }
    for what in [&GUID_BATTERY_PERCENTAGE_REMAINING, &GUID_ACDC_POWER_SOURCE] {
        // SAFETY: our own window; Windows drops the registration with it.
        let _ = unsafe { RegisterPowerSettingNotification(HANDLE(hwnd.0), what, DEVICE_NOTIFY_WINDOW_HANDLE) };
    }
    let target = hwnd.0 as isize;
    let _ = std::thread::Builder::new().name("status".into()).spawn(move || {
        // SAFETY: COM for this thread. Multithreaded: the sinks are called on Windows' threads.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        keep_live(target, &rx);
    });
}

/// Whether a dock is on screen. With none, the input language is not looked at.
#[allow(dead_code)] // until main.rs calls it
pub fn set_seen(seen: bool) {
    tell(Event::Seen(seen));
}

fn keep_live(target: isize, rx: &Receiver<Event>) {
    // Where Windows would not tell, everything is read again this often.
    const RETRY: Duration = Duration::from_secs(5);
    let net_deaf = !follow_network();
    let mut sound = Sound::default();
    sound.follow();
    let mut seen = true;
    let mut read_at = Instant::now();
    let mut live = Live { net: network(), volume: sound.volume(), input: input_label().unwrap_or(None) };
    if let Ok(mut l) = LIVE.lock() {
        *l = Some(live.clone());
    }
    crate::post(target, WM_STATUS, 0);
    loop {
        let deaf = net_deaf || sound.deaf;
        // Polled, as Windows tells only the window that has the keyboard of a new input
        // language: `GetKeyboardLayout`, twice a second, while a dock shows it.
        let wait = if seen { Duration::from_millis(500) } else if deaf { RETRY } else { Duration::from_secs(3600) };
        let mut events: Vec<Event> = rx.recv_timeout(wait).into_iter().collect();
        // A volume slider or a new network sends many at once: read once for all.
        events.extend(rx.try_iter());
        for e in &events {
            if let Event::Seen(s) = e {
                seen = *s;
            }
        }
        let again = deaf && read_at.elapsed() >= RETRY;
        if again {
            read_at = Instant::now();
        }
        let mut new = live.clone();
        if again || events.contains(&Event::Device) {
            sound.follow();
            new.volume = sound.volume();
        } else if events.contains(&Event::Volume) {
            new.volume = sound.volume();
        }
        if again || events.contains(&Event::Net) {
            new.net = network();
        }
        if seen && let Some(input) = input_label() {
            new.input = input;
        }
        if new != live {
            live = new;
            if let Ok(mut l) = LIVE.lock() {
                *l = Some(live.clone());
            }
            crate::post(target, WM_STATUS, 0);
        }
    }
}

/// The short name of the keyboard's language in the window in front, as Windows' taskbar shows
/// it ("ENG"): Some(None) when there is only one layout to use, None when it can't be told now.
fn input_label() -> Option<Option<String>> {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SISO639LANGNAME2};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId};
    // SAFETY: plain queries that write into locals.
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return Some(None);
        }
        // A Store app's frame belongs to another program: the window with the keyboard counts.
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = if GetGUIThreadInfo(0, &mut gui).is_ok() && !gui.hwndFocus.is_invalid() { gui.hwndFocus } else { GetForegroundWindow() };
        let thread = GetWindowThreadProcessId(focus, None);
        // Thread 0 would mean this one.
        if thread == 0 {
            return None;
        }
        // The low word is the language.
        let language = GetKeyboardLayout(thread).0 as usize as u32 & 0xFFFF;
        let mut name = [0u16; 85];
        let mut label = [0u16; 16];
        if language == 0 || LCIDToLocaleName(language, Some(&mut name), 0) == 0 {
            return None;
        }
        let n = GetLocaleInfoEx(PCWSTR(name.as_ptr()), LOCALE_SISO639LANGNAME2, Some(&mut label));
        (n > 1).then(|| Some(String::from_utf16_lossy(&label[..n as usize - 1]).to_uppercase()))
    }
}

/// Goes to the next input language, as Win+Space does: Windows shows its own switcher, and
/// input methods that share a language are reached too.
#[allow(dead_code)] // until ui.rs has the button
pub fn switch_input() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_SPACE};
    crate::log("action input-switch");
    if !crate::qa() {
        crate::platform::press(&[VK_LWIN, VK_SPACE]);
    }
}

/// Windows' own Notification Center.
pub fn open_notifications() {
    open("ms-actioncenter:");
}

/// Opens a Settings page or other URI (logged, and only logged in a QA run).
pub fn open(uri: &str) {
    crate::log(&format!("action open {uri}"));
    if !crate::qa() {
        crate::platform::shell(uri, None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::until_next;

    #[test]
    fn the_clock_wakes_just_after_it_changes() {
        assert_eq!(until_next(0, 0, false), 60_015);
        assert_eq!(until_next(59, 999, false), 16);
        assert_eq!(until_next(30, 250, true), 765);
        assert!(until_next(60, 1000, false) >= 15, "a leap second");
    }
}
