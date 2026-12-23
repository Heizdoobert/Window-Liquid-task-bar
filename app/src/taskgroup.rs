//! Which buttons a dock shows for its pins and windows: grouping, order, combining and the
//! per-screen choice. No Win32 here, so it is tested on any system:
//! `rustc --test --edition 2024 src/taskgroup.rs`.

use std::ops::Range;

/// What a button is, however the list around it changes. Menus, previews and clicks keep this
/// (never a place in the list) and look it up again with `find`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ButtonId {
    /// An app: a pin, or all its windows behind one button.
    App(String),
    /// One window with a button of its own.
    Window(isize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub hwnd: isize,
    /// The screen it is on (its `HMONITOR`).
    pub monitor: isize,
    /// `group_key` of its app ID and program.
    pub group: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Combine {
    #[default]
    Always,
    /// One button per window while at most `room` buttons are needed; then the apps with the
    /// most windows combine first, only as many as it takes.
    WhenFull { room: usize },
    Never,
}

/// Which windows a dock shows. Pins show on every dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show<'a> {
    All,
    /// Only those on this dock's screen. `bars`: the screens that have a dock, the main one
    /// first; it also takes the windows of screens without a dock, which would show nowhere.
    Own { bar: isize, bars: &'a [isize] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: ButtonId,
    /// The app it belongs to: the same for every window of an app that is not combined.
    pub group: String,
    /// The pin it belongs to, by place in the list given to `arrange`.
    pub pin: Option<usize>,
    pub windows: Vec<isize>,
}

/// The key windows are grouped under: their app ID, or their program.
pub fn group_key(aumid: Option<&str>, exe: &str) -> String {
    match aumid {
        Some(id) if !id.is_empty() => format!("id:{}", id.to_lowercase()),
        _ => format!("exe:{}", exe.to_lowercase()),
    }
}

/// A pin's key: the one its windows have, so pinning or unpinning an open app keeps its
/// button's identity.
pub fn pin_key(app_id: Option<&str>, exe: Option<&str>, link: Option<&str>) -> String {
    match (app_id, exe) {
        (None, None) => format!("link:{}", link.unwrap_or_default().to_lowercase()),
        _ => group_key(app_id, exe.unwrap_or_default()),
    }
}

fn shows(show: Show, monitor: isize) -> bool {
    match show {
        Show::All => true,
        Show::Own { bar, bars } => monitor == bar || (bars.first() == Some(&bar) && !bars.contains(&monitor)),
    }
}

/// The buttons, in order: the pins (each followed by its windows when they are not combined),
/// then the other apps as their first window came. `pins`: their keys (`pin_key`). `windows`:
/// in the order they appeared. `rank(pin, window)`: how well a pin fits a window (places in the
/// two lists), lowest first, None when it does not.
pub fn arrange(pins: &[String], windows: &[Window], rank: impl Fn(usize, usize) -> Option<u8>, show: Show, combine: Combine) -> Vec<Button> {
    let mut apps: Vec<Button> = Vec::new();
    for (i, key) in pins.iter().enumerate() {
        // Two pins of one program (two shortcuts with their own arguments) stay apart.
        let mut group = key.clone();
        while apps.iter().any(|a| a.group == group) {
            group.push_str("#2");
        }
        apps.push(Button { id: ButtonId::App(group.clone()), group, pin: Some(i), windows: Vec::new() });
    }
    for (n, w) in windows.iter().enumerate().filter(|(_, w)| shows(show, w.monitor)) {
        let pin = (0..pins.len()).filter_map(|p| rank(p, n).map(|r| (r, p))).min().map(|(_, p)| p);
        match pin.or_else(|| apps.iter().position(|a| a.group == w.group)) {
            Some(a) => apps[a].windows.push(w.hwnd),
            None => apps.push(Button { id: ButtonId::App(w.group.clone()), group: w.group.clone(), pin: None, windows: vec![w.hwnd] }),
        }
    }
    let mut split = vec![combine != Combine::Always; apps.len()];
    if let Combine::WhenFull { room } = combine {
        let mut total: usize = apps.iter().map(|a| a.windows.len().max(1)).sum();
        while total > room {
            let most = (0..apps.len()).rev().filter(|&a| split[a] && apps[a].windows.len() > 1).max_by_key(|&a| apps[a].windows.len());
            let Some(a) = most else { break };
            split[a] = false;
            total -= apps[a].windows.len() - 1;
        }
    }
    let mut out = Vec::new();
    for (app, split) in apps.into_iter().zip(split) {
        if split && !app.windows.is_empty() {
            out.extend(app.windows.iter().map(|&w| Button { id: ButtonId::Window(w), group: app.group.clone(), pin: app.pin, windows: vec![w] }));
        } else {
            out.push(app);
        }
    }
    out
}

/// Where a button is now, or None when it is gone. Still finds it when windows combined or
/// came apart meanwhile: a window behind its app's button, an app by its first window.
pub fn find(buttons: &[Button], id: &ButtonId) -> Option<usize> {
    buttons.iter().position(|b| match id {
        ButtonId::App(group) => b.group == *group,
        ButtonId::Window(w) => b.windows.contains(w),
    })
}

/// `find` on one dock: `buttons` holds every dock's one after another, `dock` is that dock's part.
/// Several docks can have the same button; the place is the one in `buttons`.
pub fn find_on(buttons: &[Button], dock: &Range<usize>, id: &ButtonId) -> Option<usize> {
    find(buttons.get(dock.clone())?, id).map(|i| dock.start + i)
}

/// Where the button at `i` of `old` is now on its dock, whose part of `new` is `dock`.
pub fn follow(old: &[Button], i: usize, new: &[Button], dock: &Range<usize>) -> Option<usize> {
    find_on(new, dock, &old.get(i)?.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, monitor: isize, group: &str) -> Window {
        Window { hwnd, monitor, group: group.into() }
    }

    /// Pins take the windows with their own key.
    fn lay(pins: &[&str], windows: &[Window], show: Show, combine: Combine) -> Vec<Button> {
        let pins: Vec<String> = pins.iter().map(|p| p.to_string()).collect();
        arrange(&pins, windows, |p, w| (pins[p] == windows[w].group).then_some(0), show, combine)
    }

    fn app(k: &str) -> ButtonId {
        ButtonId::App(k.into())
    }

    fn ids(b: &[Button]) -> Vec<ButtonId> {
        b.iter().map(|b| b.id.clone()).collect()
    }

    use ButtonId::Window as W;

    #[test]
    fn keys_use_the_app_id_then_the_program() {
        assert_eq!(group_key(Some("Chrome"), "x"), group_key(Some("chrome"), "y"));
        assert_eq!(group_key(None, r"C:\Tools\Thing.exe"), r"exe:c:\tools\thing.exe");
        assert_eq!(group_key(Some(""), r"C:\x.exe"), r"exe:c:\x.exe");
        assert_eq!(pin_key(Some("Chrome"), Some("x"), None), "id:chrome");
        assert_eq!(pin_key(None, Some("X.exe"), Some("l")), "exe:x.exe");
        assert_eq!(pin_key(None, None, Some("L.lnk")), "link:l.lnk");
    }

    #[test]
    fn always_has_one_button_per_app_pins_first() {
        let w = [win(1, 1, "a"), win(2, 1, "p"), win(3, 1, "b"), win(4, 1, "a")];
        let b = lay(&["q", "p"], &w, Show::All, Combine::Always);
        assert_eq!(ids(&b), [app("q"), app("p"), app("a"), app("b")]);
        assert_eq!((b[1].pin, &b[1].windows[..]), (Some(1), &[2][..]));
        assert_eq!((b[2].pin, &b[2].windows[..]), (None, &[1, 4][..]));
    }

    #[test]
    fn never_has_one_button_per_window_in_its_apps_place() {
        let w = [win(1, 1, "a"), win(2, 1, "p"), win(3, 1, "b"), win(4, 1, "a"), win(5, 1, "p")];
        let b = lay(&["p", "q"], &w, Show::All, Combine::Never);
        assert_eq!(ids(&b), [W(2), W(5), app("q"), W(1), W(4), W(3)]);
        assert_eq!(b[1].pin, Some(0));
    }

    #[test]
    fn when_full_combines_the_largest_apps_only_as_needed() {
        let w = [win(1, 1, "a"), win(2, 1, "a"), win(3, 1, "b"), win(4, 1, "b"), win(5, 1, "b"), win(6, 1, "c")];
        let at = |room| ids(&lay(&[], &w, Show::All, Combine::WhenFull { room }));
        assert_eq!(at(6), [W(1), W(2), W(3), W(4), W(5), W(6)]);
        assert_eq!(at(5), [W(1), W(2), app("b"), W(6)]);
        assert_eq!(at(3), [app("a"), app("b"), W(6)]);
        assert_eq!(at(0), [app("a"), app("b"), W(6)], "nothing more to combine");
        // As many windows each: the first app combines.
        let w = [win(1, 1, "a"), win(2, 1, "a"), win(3, 1, "b"), win(4, 1, "b")];
        assert_eq!(ids(&lay(&[], &w, Show::All, Combine::WhenFull { room: 3 })), [app("a"), W(3), W(4)]);
    }

    #[test]
    fn each_screen_can_show_only_its_own_windows() {
        let w = [win(1, 10, "a"), win(2, 20, "a"), win(3, 30, "b")];
        let own = |bar| {
            let b = lay(&["p"], &w, Show::Own { bar, bars: &[10, 20] }, Combine::Always);
            b.into_iter().map(|b| (b.group, b.windows)).collect::<Vec<_>>()
        };
        // Screen 30 has no dock: the main dock shows its window.
        assert_eq!(own(10), [("p".into(), vec![]), ("a".into(), vec![1]), ("b".into(), vec![3])]);
        assert_eq!(own(20), [("p".into(), vec![]), ("a".into(), vec![2])]);
        assert_eq!(lay(&[], &w, Show::All, Combine::Always).len(), 2);
    }

    #[test]
    fn the_best_pin_takes_the_window() {
        let w = [win(1, 1, "x")];
        let pins = ["loose".to_string(), "exact".to_string()];
        let b = arrange(&pins, &w, |p, _| Some(if p == 1 { 0 } else { 2 }), Show::All, Combine::Always);
        assert_eq!((b.len(), b[1].windows.len()), (2, 1));
    }

    #[test]
    fn ids_are_unique_even_for_two_pins_of_one_program() {
        let b = lay(&["p", "p", "p"], &[win(1, 1, "p")], Show::All, Combine::Always);
        assert_eq!(ids(&b), [app("p"), app("p#2"), app("p#2#2")]);
        assert_eq!(b[0].windows, [1]);
    }

    #[test]
    fn a_button_on_two_docks_is_found_on_the_one_asked() {
        let w = [win(1, 10, "a"), win(2, 10, "b"), win(3, 20, "b")];
        // Each dock's buttons one after another, and each dock's part.
        let docks = |w: &[Window]| {
            let (mut all, mut parts) = (Vec::new(), Vec::new());
            for bar in [10, 20] {
                let from = all.len();
                all.extend(lay(&["p"], w, Show::Own { bar, bars: &[10, 20] }, Combine::Always));
                parts.push(from..all.len());
            }
            (all, parts)
        };
        let (old, was) = docks(&w);
        assert_eq!(was, [0..3, 3..5]);
        assert_eq!([find_on(&old, &was[0], &app("b")), find_on(&old, &was[1], &app("b"))], [Some(2), Some(4)]);
        assert_eq!([find_on(&old, &was[0], &app("p")), find_on(&old, &was[1], &app("p"))], [Some(0), Some(3)]);
        assert_eq!([find_on(&old, &was[1], &app("a")), find_on(&old, &was[1], &W(2))], [None, None], "on the other dock only");
        assert_eq!(find_on(&old, &(4..9), &app("b")), None, "no such dock");
        // `a` closed: every place after it moves, and each `b` stays on its own dock.
        let (new, now) = docks(&w[1..]);
        assert_eq!([follow(&old, 2, &new, &now[0]), follow(&old, 4, &new, &now[1])], [Some(1), Some(3)]);
        assert_eq!([follow(&old, 1, &new, &now[0]), follow(&old, 9, &new, &now[0])], [None, None]);
        // `b`'s window went to the first screen: gone from the second, though the first has it.
        let (new, now) = docks(&[win(2, 10, "b"), win(3, 10, "b")]);
        assert_eq!(follow(&old, 4, &new, &now[1]), None);
    }

    #[test]
    fn a_window_that_changed_screens_may_leave_the_list_the_same() {
        let on = |screen| [10, 20].map(|bar| lay(&[], &[win(1, screen, "a")], Show::Own { bar, bars: &[10, 20] }, Combine::Always));
        let (before, after) = (on(10), on(20));
        assert_eq!(before.concat(), after.concat());
        assert_ne!(before.map(|b| b.len()), after.map(|b| b.len()), "so each dock's part is compared too");
    }

    #[test]
    fn an_id_still_names_its_button_after_the_list_changes() {
        let w = [win(1, 1, "a"), win(2, 1, "b"), win(3, 1, "b")];
        let before = lay(&[], &w, Show::All, Combine::Always);
        let b = before[1].id.clone();
        // The first app closed, and `b` was pinned after another pin.
        let after = lay(&["q", "b"], &w[1..], Show::All, Combine::Always);
        assert_eq!(find(&after, &b), Some(1));
        assert_eq!(find(&after, &before[0].id), None, "gone, not the app now in its place");
        // Combined and apart.
        assert_eq!(find(&after, &W(3)), Some(1));
        let apart = lay(&[], &w, Show::All, Combine::Never);
        assert_eq!(find(&apart, &b), Some(1));
        assert_eq!(find(&apart, &W(3)), Some(2));
    }
}
