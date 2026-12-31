//! The dock's right end: network, volume, battery, and the clock, read from Windows. Clicking
//! them opens Glassbar's control center and calendar; Windows' notifications stay one click
//! away in the calendar (`open_notifications`).

use crate::logic::hushed;
use crate::messages::WM_STATUS;
use crate::mixer::{self, Mixer};
use liquid_look::sprites::Moment;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HWND, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::*;
use windows::core::{PCWSTR, implement};

// Every audio call runs on the `status` thread. The functions the UI calls send it a `Cmd`, show
// the wanted value at once and never wait.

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
    /// The season and time of day the decor is drawn for.
    pub moment: Moment,
}

impl Status {
    pub fn read() -> Status {
        let (time, date) = clock();
        // Until the thread has read it, there is no volume to show.
        let live = BOARD.live.lock().ok().and_then(|l| l.clone()).unwrap_or_else(|| Live { net: network(), volume: None, input: None });
        Status { net: live.net, volume: live.volume, battery: battery(), input: live.input, time, date, moment: moment() }
    }

    /// Made-up values for QA runs (the PC's own change under the run).
    pub fn qa() -> Status {
        // The clock text's hour; `GLASSBAR_DECOR_TIME=hour-day` for another.
        let moment = std::env::var("GLASSBAR_DECOR_TIME").ok().and_then(|t| Moment::parse(&t)).unwrap_or_else(|| Moment::at(13, 15));
        Status { net: Net::Wireless, volume: Some((40, false)), battery: Some((80, false)), input: Some("ENG".into()), time: "1:08 PM".into(), date: "12/15/2026".into(), moment }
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

fn moment() -> Moment {
    // SAFETY: reads the clock.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Moment::at(t.wHour.into(), t.wDay.into())
}

static CLOCK_FORMAT: Mutex<String> = Mutex::new(String::new());

/// The time picture from the settings (`clock_format`); empty for Windows' own.
pub fn set_clock_format(format: &str) {
    if let Ok(mut f) = CLOCK_FORMAT.lock() {
        *f = format.to_owned();
    }
}

/// Milliseconds until the clock shows something else. It is the only thing left to time: Windows
/// has no notice for a new minute.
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
    // SAFETY: COM objects created and released here, on the `status` thread.
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = e.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn volume_of(ep: &IAudioEndpointVolume) -> Option<(u32, bool)> {
    // SAFETY: plain getters.
    unsafe {
        let level = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round() as u32, muted))
    }
}

/// Changes the volume by `step` points (the mouse wheel over the volume icon). Returns what it
/// will be (a QA run works it out from `now`).
pub fn nudge_volume(step: i32, now: Option<(u32, bool)>) -> Option<(u32, bool)> {
    if crate::qa() {
        crate::log(&format!("action volume {step:+}"));
        return now.map(|v| stepped(v, step));
    }
    ask(Cmd::Step(step))
}

/// A volume `step` points on: it unmutes above 0. Turning down while muted changes nothing.
fn stepped((level, muted): (u32, bool), step: i32) -> (u32, bool) {
    if hushed(muted, step) {
        return (level, muted);
    }
    let to = (level as i32 + step).clamp(0, 100) as u32;
    (to, muted && to == 0)
}

/// Sets the volume (the control center's slider), unmuting above 0.
pub fn set_volume(pct: u32) -> Option<(u32, bool)> {
    let pct = pct.min(100);
    if crate::qa() {
        crate::log(&format!("action set-volume {pct}"));
        return Some((pct, false));
    }
    ask(Cmd::Volume(pct))
}

/// Mutes the sound, or brings it back.
pub fn toggle_mute(now: Option<(u32, bool)>) -> Option<(u32, bool)> {
    if crate::qa() {
        crate::log("action mute");
        return now.map(|(v, m)| (v, !m));
    }
    // A change already asked for counts; `now` may be older.
    let (_, muted) = BOARD.live.lock().ok().and_then(|l| l.as_ref().and_then(|l| l.volume)).or(now)?;
    ask(Cmd::Mute(!muted))
}

/// Sends an audio change to the `status` thread. Returns the volume to show.
pub(crate) fn ask(cmd: Cmd) -> Option<(u32, bool)> {
    BOARD.send(EVENTS.get()?, cmd)
}

/// The outputs and apps as last read, and a request to read them again.
pub(crate) fn mixer_snapshot() -> Mixer {
    ask(Cmd::ReadMixer);
    BOARD.mixer.lock().map(|m| m.clone()).unwrap_or_default()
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

/// An audio change, or a read, asked of the `status` thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cmd {
    /// The output's volume, 0 to 100; 0 mutes.
    Volume(u32),
    Step(i32),
    Mute(bool),
    /// By the session's key (`mixer::AppSound::key`); true: a level above 0 unmutes.
    AppVolume(String, u32, bool),
    /// By the player's name (`mixer::playing_key`).
    AppStep(String, i32),
    AppMute(String, bool),
    /// Makes this output id the default.
    Output(String),
    ReadMixer,
}

impl Cmd {
    /// Whether running `self` later leaves nothing of `earlier`.
    fn replaces(&self, earlier: &Cmd) -> bool {
        match (self, earlier) {
            (Cmd::Volume(_), Cmd::Volume(_)) | (Cmd::ReadMixer, Cmd::ReadMixer) => true,
            // (A set that does not unmute leaves the unmuting of an earlier one to be done.)
            (Cmd::AppVolume(a, _, later), Cmd::AppVolume(b, _, earlier)) => a == b && (*later || !*earlier),
            _ => false,
        }
    }
}

/// Of several sets for one target only the last runs; everything else keeps its order. A set
/// before a change of output was meant for the old one, so it stays.
fn merge(queue: Vec<Cmd>) -> Vec<Cmd> {
    // Newest first while merging.
    let mut kept: Vec<Cmd> = Vec::new();
    for c in queue.into_iter().rev() {
        if !kept.iter().rev().take_while(|later| !matches!(later, Cmd::Output(_))).any(|later| later.replaces(&c)) {
            kept.push(c);
        }
    }
    kept.reverse();
    kept
}

/// What the UI reads. Its locks are never held over a call to Windows.
struct Board {
    live: Mutex<Option<Live>>,
    mixer: Mutex<Mixer>,
    /// Changes sent and not yet made: until then what is read is older than what is shown.
    waiting: AtomicUsize,
}

impl Board {
    const fn new() -> Board {
        Board { live: Mutex::new(None), mixer: Mutex::new(Mixer { outputs: Vec::new(), default: None, apps: Vec::new() }), waiting: AtomicUsize::new(0) }
    }

    /// The UI's side: sends `cmd` and shows the wanted value. Returns the volume now shown.
    fn send(&self, tx: &Sender<Event>, cmd: Cmd) -> Option<(u32, bool)> {
        if cmd != Cmd::ReadMixer {
            self.waiting.fetch_add(1, Ordering::SeqCst);
        }
        let mut volume = None;
        if let Ok(mut l) = self.live.lock()
            && let Some(v) = l.as_mut().and_then(|l| l.volume.as_mut())
        {
            match cmd {
                Cmd::Volume(p) => *v = (p, p == 0),
                Cmd::Step(step) => *v = stepped(*v, step),
                Cmd::Mute(m) => v.1 = m,
                _ => {}
            }
            volume = Some(*v);
        }
        if let Ok(mut m) = self.mixer.lock() {
            match &cmd {
                Cmd::AppVolume(key, p, unmute) => {
                    if let Some(a) = m.apps.iter_mut().find(|a| a.key == *key) {
                        a.volume = *p;
                        a.muted &= !*unmute || *p == 0;
                    }
                }
                Cmd::AppMute(key, muted) => {
                    if let Some(a) = m.apps.iter_mut().find(|a| a.key == *key) {
                        a.muted = *muted;
                    }
                }
                Cmd::Output(id) => m.default = Some(id.clone()),
                _ => {}
            }
        }
        let _ = tx.send(Event::Cmd(cmd));
        volume
    }

    /// Stores what was read. True if the UI should look again.
    fn publish(&self, mut new: Live) -> bool {
        let Ok(mut l) = self.live.lock() else { return false };
        if self.waiting.load(Ordering::SeqCst) > 0
            && let Some(old) = l.as_ref()
        {
            new.volume = old.volume;
        }
        let changed = l.as_ref() != Some(&new);
        *l = Some(new);
        changed
    }

    fn publish_mixer(&self, new: Mixer) -> bool {
        let Ok(mut m) = self.mixer.lock() else { return false };
        // With a change on its way, the next read brings it.
        let changed = self.waiting.load(Ordering::SeqCst) == 0 && *m != new;
        if changed {
            *m = new;
        }
        changed
    }
}

static BOARD: Board = Board::new();
static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();
static MIXER_MESSAGE: AtomicU32 = AtomicU32::new(0);

/// The message to post to the main window when the outputs or apps changed; none until this is
/// called.
pub fn post_mixer_as(msg: u32) {
    MIXER_MESSAGE.store(msg, Ordering::SeqCst);
}

/// Ends the `status` thread once it has made the changes already asked for. Does not wait.
pub fn stop() {
    tell(Event::Quit);
}

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Volume,
    Device,
    Net,
    Seen(bool),
    Cmd(Cmd),
    Quit,
}

/// The sound system, as the thread uses it (made up in tests).
trait Audio {
    /// Follows the output that is the default now.
    fn follow(&mut self);
    /// None without a sound output.
    fn volume(&mut self) -> Option<(u32, bool)>;
    fn apply(&mut self, cmd: &Cmd);
    fn mixer(&mut self) -> Mixer;
}

/// What one pass over the queue changed.
#[derive(Default, Debug, PartialEq)]
struct Turn {
    /// The output's volume, if it was read again.
    volume: Option<Option<(u32, bool)>>,
    /// The mixer read differs from the one the UI had.
    mixer: bool,
    quit: bool,
}

/// The audio part of one pass: follows a changed device first, then makes what was asked.
fn turn(events: &[Event], again: bool, audio: &mut impl Audio, board: &Board) -> Turn {
    let quit = events.iter().position(|e| *e == Event::Quit);
    let cmds: Vec<Cmd> = events[..quit.unwrap_or(events.len())].iter().filter_map(|e| if let Event::Cmd(c) = e { Some(c.clone()) } else { None }).collect();
    let changes = cmds.iter().filter(|c| **c != Cmd::ReadMixer).count();
    let moved = again || events.contains(&Event::Device);
    if moved {
        audio.follow();
    }
    let mut read = false;
    for c in merge(cmds) {
        if c == Cmd::ReadMixer {
            read = true;
        } else {
            audio.apply(&c);
        }
    }
    board.waiting.fetch_sub(changes, Ordering::SeqCst);
    let volume = (moved || changes > 0 || events.contains(&Event::Volume)).then(|| audio.volume());
    // Read after the changes, so it has them.
    let mixer = read && quit.is_none() && board.publish_mixer(audio.mixer());
    Turn { volume, mixer, quit: quit.is_some() }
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

/// An output that is held but can no longer be read is gone for good: Windows' audio service was
/// restarted, and its objects with it. No output held is a PC without one.
fn lost(held: bool, read: bool) -> bool {
    held && !read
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
}

impl Audio for Sound {
    fn follow(&mut self) {
        Sound::follow(self);
    }

    fn volume(&mut self) -> Option<(u32, bool)> {
        let read = self.output.as_ref().and_then(|(ep, _)| volume_of(ep));
        if lost(self.output.is_some(), read.is_some()) {
            // `keep_live` follows again every few seconds while deaf; the devices' registration
            // is made anew too.
            self.deaf = true;
            if let Some((e, sink)) = self.devices.take() {
                // SAFETY: unregisters what `follow` registered, on the same thread.
                let _ = unsafe { e.UnregisterEndpointNotificationCallback(&sink) };
            }
        }
        read
    }

    fn apply(&mut self, cmd: &Cmd) {
        // Windows told of no output, or would not tell: look again.
        if self.deaf || self.output.is_none() {
            Sound::follow(self);
        }
        let ep = self.output.as_ref().map(|(ep, _)| ep);
        match cmd {
            Cmd::Volume(pct) => {
                if let Some(ep) = ep {
                    // SAFETY: plain setters on the default output.
                    unsafe {
                        let _ = ep.SetMasterVolumeLevelScalar(*pct as f32 / 100.0, std::ptr::null());
                        let _ = ep.SetMute(*pct == 0, std::ptr::null());
                    }
                }
            }
            Cmd::Step(step) => {
                if let Some((ep, (now, _))) = ep.and_then(|ep| Some((ep, volume_of(ep)?))).filter(|(_, (_, muted))| !hushed(*muted, *step)) {
                    let to = (now as i32 + step).clamp(0, 100) as f32 / 100.0;
                    // SAFETY: plain setters on the default output.
                    unsafe {
                        let _ = ep.SetMasterVolumeLevelScalar(to, std::ptr::null());
                        if to > 0.0 {
                            let _ = ep.SetMute(false, std::ptr::null());
                        }
                    }
                }
            }
            Cmd::Mute(muted) => {
                if let Some(ep) = ep {
                    // SAFETY: a plain setter on the default output.
                    unsafe {
                        let _ = ep.SetMute(*muted, std::ptr::null());
                    }
                }
            }
            Cmd::AppVolume(key, pct, unmute) => mixer::apply_app_volume(key, *pct, *unmute),
            Cmd::AppStep(app, step) => mixer::apply_app_step(app, *step),
            Cmd::AppMute(key, muted) => mixer::apply_app_mute(key, *muted),
            Cmd::Output(id) => {
                mixer::apply_output(id);
                // What is queued after this is for the new output.
                Sound::follow(self);
            }
            Cmd::ReadMixer => {}
        }
    }

    fn mixer(&mut self) -> Mixer {
        crate::part("mixer-load", Mixer::load)
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        // SAFETY: unregisters what `follow` registered, on the same thread.
        unsafe {
            if let Some((ep, sink)) = self.output.take() {
                let _ = ep.UnregisterControlChangeNotify(&sink);
            }
            if let Some((e, sink)) = self.devices.take() {
                let _ = e.UnregisterEndpointNotificationCallback(&sink);
            }
        }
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
/// Windows for them. The same thread makes every audio change and reads the mixer (`Cmd`). Battery and battery saver changes come to the window itself, as
/// `WM_POWERBROADCAST`.
pub fn watch(hwnd: HWND) {
    use windows::Win32::System::Power::RegisterPowerSettingNotification;
    use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS};
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
    let (tx, rx) = channel();
    if crate::qa() || EVENTS.set(tx).is_err() {
        return;
    }
    for what in [&GUID_BATTERY_PERCENTAGE_REMAINING, &GUID_ACDC_POWER_SOURCE, &GUID_POWER_SAVING_STATUS] {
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
    let mut live = Live { net: network(), volume: Audio::volume(&mut sound), input: input_label().unwrap_or(None) };
    BOARD.publish(live.clone());
    crate::post(target, WM_STATUS, 0);
    // The first read of the mixer, so the sound page has it when it opens.
    let mut events = vec![Event::Cmd(Cmd::ReadMixer)];
    loop {
        for e in &events {
            if let Event::Seen(s) = e {
                seen = *s;
            }
        }
        let deaf = net_deaf || sound.deaf;
        let again = deaf && read_at.elapsed() >= RETRY;
        if again {
            read_at = Instant::now();
        }
        let done = turn(&events, again, &mut sound, &BOARD);
        if done.mixer {
            let msg = MIXER_MESSAGE.load(Ordering::SeqCst);
            if msg != 0 {
                crate::post(target, msg, 0);
            }
        }
        if done.quit {
            return;
        }
        if let Some(v) = done.volume {
            live.volume = v;
        }
        if again || events.contains(&Event::Net) {
            live.net = network();
        }
        if seen && let Some(input) = input_label() {
            live.input = input;
        }
        // Compared with what the UI shows, which may be a wanted value that did not take.
        if BOARD.publish(live.clone()) {
            crate::post(target, WM_STATUS, 0);
        }
        // Polled, as Windows tells only the window that has the keyboard of a new input
        // language: `GetKeyboardLayout`, twice a second, while a dock shows it.
        let wait = if seen { Duration::from_millis(500) } else if net_deaf || sound.deaf { RETRY } else { Duration::from_secs(3600) };
        events = rx.recv_timeout(wait).into_iter().collect();
        // A volume slider or a new network sends many at once: read once for all.
        events.extend(rx.try_iter());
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
    use super::*;
    use crate::mixer::{AppSound, Kind, Output};

    /// A made-up sound system: an output (or none) and one app's session (or none).
    #[derive(Default)]
    struct Fake {
        output: Option<(u32, bool)>,
        /// The output that is the default once it is followed.
        next: Option<Option<(u32, bool)>>,
        app: Option<AppSound>,
        log: Vec<String>,
        /// A slow audio service: each change waits for this.
        gate: Option<Receiver<()>>,
    }

    impl Audio for Fake {
        fn follow(&mut self) {
            self.log.push("follow".into());
            if let Some(o) = self.next.take() {
                self.output = o;
            }
        }
        fn volume(&mut self) -> Option<(u32, bool)> {
            self.output
        }
        fn apply(&mut self, cmd: &Cmd) {
            if let Some(g) = &self.gate {
                let _ = g.recv();
            }
            self.log.push(format!("{cmd:?}"));
            match cmd {
                Cmd::Volume(p) => self.output = self.output.map(|_| (*p, *p == 0)),
                Cmd::AppVolume(key, p, _) => {
                    if let Some(a) = self.app.as_mut().filter(|a| a.key == *key) {
                        a.volume = *p;
                    }
                }
                _ => {}
            }
        }
        fn mixer(&mut self) -> Mixer {
            Mixer { apps: self.app.clone().into_iter().collect(), ..Mixer::default() }
        }
    }

    fn board(volume: Option<(u32, bool)>) -> Board {
        let b = Board::new();
        b.publish(Live { net: Net::Wired, volume, input: None });
        b
    }

    fn shown(b: &Board) -> Option<(u32, bool)> {
        b.live.lock().unwrap().as_ref().unwrap().volume
    }

    fn app(volume: u32) -> AppSound {
        AppSound { key: "a".into(), name: "A".into(), exe: None, volume, muted: false }
    }

    #[test]
    fn the_last_set_for_a_target_wins() {
        let a = |p| Cmd::AppVolume("a".into(), p, true);
        let b = |p| Cmd::AppVolume("b".into(), p, true);
        assert_eq!(merge(vec![Cmd::Volume(1), a(2), Cmd::ReadMixer, Cmd::Volume(3), b(4), a(5), Cmd::ReadMixer]), [Cmd::Volume(3), b(4), a(5), Cmd::ReadMixer]);
        assert!(merge(Vec::new()).is_empty());
    }

    #[test]
    fn a_turn_down_neither_unmutes_nor_drops_an_unmute() {
        let set = |p, unmute| Cmd::AppVolume("a".into(), p, unmute);
        assert_eq!(merge(vec![set(50, true), set(48, false)]), [set(50, true), set(48, false)]);
        assert_eq!(merge(vec![set(50, false), set(48, false), set(52, true)]), [set(52, true)]);
        let (tx, _rx) = channel();
        let b = board(None);
        b.mixer.lock().unwrap().apps.push(AppSound { muted: true, ..app(80) });
        b.send(&tx, set(70, false));
        assert!(b.mixer.lock().unwrap().apps[0].muted);
        b.send(&tx, set(72, true));
        assert!(!b.mixer.lock().unwrap().apps[0].muted);
    }

    #[test]
    fn mute_step_and_output_keep_their_order() {
        let out = Cmd::Output("tv".into());
        let q = vec![Cmd::Volume(10), Cmd::Step(2), Cmd::Step(2), Cmd::Mute(true), Cmd::AppMute("a".into(), true), Cmd::AppStep("A".into(), 2)];
        assert_eq!(merge(q.clone()), q);
        assert_eq!(merge(vec![Cmd::Volume(10), Cmd::Mute(true), Cmd::Volume(20)]), [Cmd::Mute(true), Cmd::Volume(20)]);
        // Sets for the old output are not swallowed by ones for the new.
        let q = vec![Cmd::Volume(10), Cmd::Step(2), out.clone(), Cmd::Volume(20)];
        assert_eq!(merge(q.clone()), q);
        assert_eq!(merge(vec![Cmd::Volume(1), Cmd::Volume(2), out.clone()]), [Cmd::Volume(2), out]);
    }

    #[test]
    fn a_device_unplugged_with_changes_queued_is_followed_first() {
        let (tx, rx) = channel();
        let b = board(Some((40, false)));
        let mut audio = Fake { output: Some((40, false)), next: Some(Some((70, false))), ..Fake::default() };
        b.send(&tx, Cmd::Volume(10));
        tx.send(Event::Device).unwrap();
        b.send(&tx, Cmd::Volume(20));
        let done = turn(&rx.try_iter().collect::<Vec<_>>(), false, &mut audio, &b);
        assert_eq!(audio.log, ["follow", "Volume(20)"]);
        assert_eq!(done.volume, Some(Some((20, false))));
        assert_eq!(b.waiting.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_a_held_output_that_cannot_be_read_is_lost() {
        assert!(lost(true, false));
        assert!(!lost(true, true));
        assert!(!lost(false, false), "a PC with no output is left alone");
    }

    #[test]
    fn without_an_output_nothing_is_shown() {
        let (tx, rx) = channel();
        let b = board(None);
        let mut audio = Fake::default();
        assert_eq!(b.send(&tx, Cmd::Volume(50)), None);
        assert_eq!(b.send(&tx, Cmd::Step(2)), None);
        let done = turn(&rx.try_iter().collect::<Vec<_>>(), false, &mut audio, &b);
        assert_eq!(done.volume, Some(None));
        assert_eq!(shown(&b), None);
    }

    #[test]
    fn a_set_for_an_app_that_has_gone_is_dropped_by_the_next_read() {
        let (tx, rx) = channel();
        let b = board(None);
        let mut audio = Fake { app: Some(app(80)), ..Fake::default() };
        assert!(turn(&[Event::Cmd(Cmd::ReadMixer)], false, &mut audio, &b).mixer);
        audio.app = None;
        b.send(&tx, Cmd::AppVolume("a".into(), 30, true));
        assert_eq!(b.mixer.lock().unwrap().apps[0].volume, 30);
        b.send(&tx, Cmd::ReadMixer);
        assert!(turn(&rx.try_iter().collect::<Vec<_>>(), false, &mut audio, &b).mixer);
        assert!(b.mixer.lock().unwrap().apps.is_empty());
    }

    #[test]
    fn what_is_read_does_not_undo_what_is_on_its_way() {
        let (tx, _rx) = channel();
        let b = board(Some((40, false)));
        b.mixer.lock().unwrap().outputs.push(Output { id: "x".into(), name: "X".into(), kind: Kind::Speakers });
        assert_eq!(b.send(&tx, Cmd::Volume(90)), Some((90, false)));
        assert_eq!(b.send(&tx, Cmd::Step(-100)), Some((0, false)));
        assert_eq!(b.send(&tx, Cmd::Mute(true)), Some((0, true)));
        assert_eq!(b.send(&tx, Cmd::Step(2)), Some((2, false)));
        assert!(!b.publish(Live { net: Net::Wired, volume: Some((40, false)), input: None }));
        assert!(!b.publish_mixer(Mixer::default()));
        assert_eq!(shown(&b), Some((2, false)));
    }

    #[test]
    fn a_slow_audio_service_does_not_hold_up_the_ui() {
        let (tx, rx) = channel();
        let (open, gate) = channel();
        let b = std::sync::Arc::new(board(Some((40, false))));
        let theirs = b.clone();
        let worker = std::thread::spawn(move || {
            let mut audio = Fake { output: Some((40, false)), gate: Some(gate), ..Fake::default() };
            loop {
                let mut events: Vec<Event> = rx.recv().into_iter().collect();
                events.extend(rx.try_iter());
                if turn(&events, false, &mut audio, &theirs).quit {
                    return audio.log;
                }
            }
        });
        // The gate is shut, so a UI that waited for the thread would never get past these.
        for p in 0..100 {
            assert_eq!(b.send(&tx, Cmd::Volume(p)), Some((p, p == 0)));
        }
        tx.send(Event::Quit).unwrap();
        drop(open);
        let log = worker.join().unwrap();
        assert_eq!(log.last().map(String::as_str), Some("Volume(99)"));
    }

    #[test]
    fn quit_makes_what_was_asked_before_it_and_no_more() {
        let b = board(None);
        b.waiting.store(2, Ordering::SeqCst);
        let mut audio = Fake::default();
        let events = [Event::Cmd(Cmd::Mute(true)), Event::Cmd(Cmd::ReadMixer), Event::Quit, Event::Cmd(Cmd::Mute(false))];
        let done = turn(&events, false, &mut audio, &b);
        assert!(done.quit && !done.mixer);
        assert_eq!(audio.log, ["Mute(true)"]);
    }

    #[test]
    fn the_clock_wakes_just_after_it_changes() {
        assert_eq!(until_next(0, 0, false), 60_015);
        assert_eq!(until_next(59, 999, false), 16);
        assert_eq!(until_next(30, 250, true), 765);
        assert!(until_next(60, 1000, false) >= 15, "a leap second");
    }
}
