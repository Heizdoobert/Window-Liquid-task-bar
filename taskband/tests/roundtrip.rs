//! A whole round trip against a stand-in Explorer (this program again, in a second process).
//! It checks our side only: real Explorer and the real `ITaskbarList3` are not involved.
//!
//! The library picks Explorer by window class, so on a real desktop this test could take over the
//! live shell. It therefore always skips unless `LIQUID_TASKBAND_LIVE_TEST` is exactly `1` (Wine or
//! a disposable machine only).

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    // Before anything else, and whether or not a tray exists. The stand-in Explorer inherits it.
    if std::env::var_os("LIQUID_TASKBAND_LIVE_TEST").is_none_or(|v| v != "1") {
        println!("skip roundtrip: this test could take over a live taskbar.");
        println!("     On Wine or a disposable machine only, set LIQUID_TASKBAND_LIVE_TEST=1 to run it.");
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("explorer") { win::explorer() } else { win::host() }
}

#[cfg(windows)]
mod win {
    use liquid_taskband::{Badge, BgraImage, Event, Progress, Taskband, restore_explorer};
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    const VALUE: u32 = WM_USER + 64;
    const STATE: u32 = WM_USER + 65;
    const ICON: u32 = WM_USER + 79;
    const HANG: u32 = WM_USER + 500;
    static NUDGES: AtomicU32 = AtomicU32::new(0);

    extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: plain calls with this window's own values.
        unsafe {
            if msg == RegisterWindowMessageW(w!("TaskbarButtonCreated")) {
                NUDGES.fetch_add(1, Ordering::Relaxed);
            }
            match msg {
                HANG => std::thread::sleep(Duration::from_secs(4)),
                // An answer that shows all three values arrived.
                WM_USER..WM_APP => return LRESULT(msg as isize * 1000 + wp.0 as isize % 100 + lp.0 % 100),
                _ => {}
            }
            DefWindowProcW(h, msg, wp, lp)
        }
    }

    fn window(class: PCWSTR, parent: Option<HWND>) -> HWND {
        let c = WNDCLASSW { lpfnWndProc: Some(wndproc), lpszClassName: class, ..Default::default() };
        let style = if parent.is_some() { WS_CHILD } else { WS_POPUP | WS_VISIBLE };
        // SAFETY: static strings; the class outlives both calls.
        unsafe {
            RegisterClassW(&c);
            CreateWindowExW(Default::default(), class, None, style, 0, 0, 1, 1, parent, None, None, None).unwrap()
        }
    }

    fn property(h: HWND) -> isize {
        // SAFETY: a plain read.
        unsafe { GetPropW(h, w!("TaskbandHWND")) }.0 as isize
    }

    fn pump(once: bool) {
        let mut m = MSG::default();
        // SAFETY: `m` outlives the calls.
        unsafe {
            while if once { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() } else { GetMessageW(&mut m, None, 0, 0).0 > 0 } {
                DispatchMessageW(&m);
            }
        }
    }

    pub fn explorer() {
        let tray = window(w!("Shell_TrayWnd"), None);
        let rebar = window(w!("ReBarWindow32"), Some(tray));
        let band = window(w!("MSTaskSwWClass"), Some(rebar));
        // SAFETY: our own window.
        unsafe { SetPropW(tray, w!("TaskbandHWND"), Some(HANDLE(band.0))) }.unwrap();
        println!("{} {}", tray.0 as isize, band.0 as isize);
        pump(false);
    }

    struct Fake(Child, HWND, HWND);
    impl Fake {
        fn start() -> Self {
            let mut c = Command::new(std::env::current_exe().unwrap()).arg("explorer").stdout(Stdio::piped()).spawn().unwrap();
            let out = c.stdout.take().unwrap();
            // Guarded from here on, so a failure below leaves no child behind.
            let mut fake = Self(c, HWND::default(), HWND::default());
            let mut line = String::new();
            BufReader::new(out).read_line(&mut line).unwrap();
            let mut h = line.split_whitespace().map(|n| HWND(n.parse::<isize>().unwrap() as _));
            (fake.1, fake.2) = (h.next().unwrap(), h.next().unwrap());
            fake
        }
        /// Ends the stand-in now; dropping it does the same.
        fn kill(self) {}
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            // No unwrap: a panic while unwinding would abort.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn next(rx: &Receiver<Event>) -> Event {
        rx.recv_timeout(Duration::from_secs(5)).expect("an event")
    }

    /// What `ITaskbarList3` does, as we understand it: read the property, send to that window.
    fn call(tray: HWND, app: HWND, msg: u32, l: isize) -> isize {
        // SAFETY: plain values.
        unsafe { SendMessageW(HWND(property(tray) as _), msg, Some(WPARAM(app.0 as usize)), Some(LPARAM(l))) }.0
    }

    pub fn host() {
        let explorer = Fake::start();
        let tray = window(w!("Shell_TrayWnd"), None);
        let app = window(w!("App"), None);
        let id = app.0 as isize;
        let (tx, rx) = channel();
        let band = Taskband::install(Some(tray.0 as isize), tx).unwrap();
        let ours = property(tray);
        assert!(ours != 0 && ours != explorer.2.0 as isize);
        assert_eq!(property(explorer.1), ours);
        println!("ok   role taken on both trays");

        let answer = |msg: u32, l: isize| msg as isize * 1000 + id % 100 + l % 100;
        assert_eq!(call(tray, app, VALUE, 32767), answer(VALUE, 32767));
        assert_eq!(next(&rx), Event::Progress { window: id, progress: Progress::Normal(0.5) });
        assert_eq!(call(explorer.1, app, STATE, 8), answer(STATE, 8));
        assert_eq!(next(&rx), Event::Progress { window: id, progress: Progress::Paused(0.5) });
        assert_eq!(call(tray, app, WM_USER + 76, 5), answer(WM_USER + 76, 5));
        assert!(rx.try_recv().is_err());
        println!("ok   progress decoded, every message forwarded, Explorer's answer returned");

        let pixels: Vec<u8> = (0..16 * 16).flat_map(|i| [i as u8, 20, 30, if i == 0 { 128 } else { 255 }]).collect();
        // SAFETY: the buffers hold a 16x16 1-bit mask and 32-bit image.
        let icon = unsafe { CreateIcon(None, 16, 16, 1, 32, [0u8; 32].as_ptr(), pixels.as_ptr()) }.unwrap();
        call(tray, app, ICON, icon.0 as isize);
        assert_eq!(next(&rx), Event::Badge { window: id, badge: Badge::Image(BgraImage { width: 16, height: 16, pixels }) });
        call(tray, app, ICON, 0x7ffe);
        assert_eq!(next(&rx), Event::Badge { window: id, badge: Badge::Unreadable });
        call(tray, app, ICON, 0);
        assert_eq!(next(&rx), Event::Badge { window: id, badge: Badge::Cleared });
        println!("ok   badge copied, unreadable, cleared");

        // SAFETY: plain values.
        unsafe { SendNotifyMessageW(explorer.2, HANG, WPARAM(0), LPARAM(0)) }.unwrap();
        let t = Instant::now();
        assert_eq!(call(tray, app, VALUE, 65534), 0);
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        next(&rx);
        println!("ok   hung Explorer: caller released after {:?}", t.elapsed());

        explorer.kill();
        let explorer = Fake::start();
        pump(true);
        let before = NUDGES.load(Ordering::Relaxed);
        band.explorer_restarted();
        let t = Instant::now();
        while property(explorer.1) != ours || NUDGES.load(Ordering::Relaxed) == before {
            assert!(t.elapsed() < Duration::from_secs(5), "role not taken again");
            pump(true);
        }
        assert_eq!(call(tray, app, VALUE, 1), answer(VALUE, 1));
        next(&rx);
        println!("ok   Explorer restarted: role taken again, applications told");

        // SAFETY: our own window.
        unsafe { DestroyWindow(app) }.unwrap();
        assert_eq!(next(&rx), Event::Closed { window: id });
        call(tray, app, VALUE, 5);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        println!("ok   destroyed window dropped");

        drop(band);
        assert_eq!(property(explorer.1), explorer.2.0 as isize);
        assert_eq!(property(tray), explorer.2.0 as isize);
        println!("ok   original restored on drop");

        // What a crashed host leaves behind.
        // SAFETY: plain values.
        unsafe { SetPropW(explorer.1, w!("TaskbandHWND"), Some(HANDLE(ours as _))) }.unwrap();
        restore_explorer();
        assert_eq!(property(explorer.1), explorer.2.0 as isize);
        println!("ok   repaired after a crash");
        explorer.kill();
    }
}
