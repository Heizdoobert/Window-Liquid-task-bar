//! Every message Glassbar posts to itself, in one list so no two can share a number.
//! Free of Win32; the test runs anywhere.

const APP: u32 = 0x8000; // WM_APP

macro_rules! messages {
    ($($(#[$doc:meta])* $name:ident = $n:literal;)*) => {
        $($(#[$doc])* pub const $name: u32 = APP + $n;)*
        #[cfg(test)]
        const ALL: &[(&str, u32)] = &[$((stringify!($name), $name)),*];
    };
}

messages! {
    /// A decoded image is ready.
    WM_IMAGE = 1;
    /// What is behind a dock changed.
    WM_BEHIND = 2;

    WM_REFRESH = 20;
    WM_DRAW = 21;
    WM_ICONS = 22;
    WM_TRAY = 23;
    WM_SCREENS = 24;
    WM_SCANNED = 25;
    WM_TASKBAR_SHOWN = 26;
    WM_APPBAR = 27;
    WM_SECOND = 28;
    /// Start pressed while a menu was open: the menu, pop-up and dock go away.
    WM_PUT_AWAY = 29;
    /// What is playing changed.
    WM_MEDIA = 30;
    /// The radios, the network name or the brightness changed.
    WM_CONTROLS = 31;
    /// A controller button was pressed (or a held direction repeats): wparam is one of `pad`'s
    /// bits. (qa.ps1 posts it by number.)
    WM_PAD = 32;
    /// A dock's screen may have a new scale.
    WM_DPI = 33;
    /// `config.toml` changed on disk.
    WM_CONFIG = 34;
    /// the network, the volume or the input language changed.
    WM_STATUS = 35;
    /// A jump list was read.
    WM_JUMPLIST = 36;
    /// A badge or progress changed.
    WM_TASKBAND = 37;
    /// The session was locked, unlocked, connected or disconnected (WM_WTSSESSION_CHANGE's wparam).
    WM_SESSION = 38;

    /// Open or close Glassbar's launcher.
    WM_WINKEY = 40;
    /// Win + a number; wparam for `keys::NumberKey::decode` (without modifiers just the number, 1
    /// to 10).
    WM_WINNUM = 41;
    /// Windows' Start menu is on screen.
    WM_START_SHOWN = 42;
    /// Keyboard focus to the dock; wparam one of `winkey::FOCUS_*`.
    WM_DOCKFOCUS = 43;
    /// UI Automation asks for an element.
    WM_UIA = 44;
    /// To the keyboard hook's thread: set the hook again.
    WM_REARM = 45;
    /// Win+A (wparam 0, the control center) or Win+N (1, the calendar).
    WM_PANELS = 46;
    /// The answer to the one-time question about Glassbar's panels.
    WM_PANELS_ANSWER = 47;

    // QA only (`WM_QA_WIN..=WM_QA_POINT` is ignored outside a QA run). qa.ps1 has these numbers.
    WM_QA_WIN = 60;
    WM_QA_CLICK = 61;
    WM_QA_HOVER = 62;
    WM_QA_CMD = 63;
    WM_QA_DRAG = 64;
    WM_QA_POPUP = 65;
    WM_QA_STATE = 66;
    WM_QA_WHEEL = 67;
    WM_QA_ROW = 68;
    WM_QA_WINNUM = 69;
    WM_QA_DESKTOP = 70;
    /// A button held down on the first dock (w = 1) or let go (w = 0): the liquid drop squashes.
    WM_QA_POINT = 71;

    /// Stand-in programs: their tray icon's callback, and "flash now".
    WM_STANDIN_TRAY = 80;
    WM_STANDIN_FLASH = 81;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_messages_share_a_number() {
        for (i, (name, n)) in ALL.iter().enumerate() {
            assert!((APP..0xC000).contains(n), "{name} is outside WM_APP's range");
            assert_eq!((WM_QA_WIN..=WM_QA_POINT).contains(n), name.starts_with("WM_QA_"), "{name}");
            for (other, m) in &ALL[i + 1..] {
                assert_ne!(n, m, "{name} and {other}");
            }
        }
    }
}
