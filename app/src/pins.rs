//! Pinned apps as data: how a pin is written, which pins are duplicates, and the order Windows'
//! own taskbar keeps its pins in. Free of Windows calls, so it is tested on any system.

use serde_json::{Value, json};

/// A pinned app. Started through its shortcut when it has one, else its app ID, else its
/// program.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pin {
    pub name: String,
    pub app_id: Option<String>,
    /// Lower case.
    pub exe: Option<String>,
    pub link: Option<String>,
}

impl Pin {
    /// None for a pin without a name, or with nothing to start.
    pub fn new(name: Option<String>, app_id: Option<String>, exe: Option<String>, link: Option<String>) -> Option<Pin> {
        let full = |s: Option<String>| s.filter(|s| !s.is_empty());
        let pin = Pin { name: full(name)?, app_id: full(app_id), exe: full(exe).map(|e| e.to_lowercase()), link: full(link) };
        (pin.app_id.is_some() || pin.exe.is_some() || pin.link.is_some()).then_some(pin)
    }
    pub fn from_json(v: &Value) -> Option<Pin> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Pin::new(s("name"), s("appId"), s("exe"), s("link"))
    }
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "name": self.name });
        for (key, value) in [("appId", &self.app_id), ("exe", &self.exe), ("link", &self.link)] {
            if let Some(s) = value {
                v[key] = Value::from(s.as_str());
            }
        }
        v
    }
    /// The file that must be there for the pin to start; None when it starts by app ID.
    pub fn target(&self) -> Option<&str> {
        self.exe.as_deref().or(if self.app_id.is_none() { self.link.as_deref() } else { None })
    }
}

/// Drops pins that would show twice (the same app ID, or the same program when neither names
/// an app ID: Windows keeps "File Explorer" and "File Explorer (2)"). A pin whose program is
/// missing stays: its drive may only be unplugged. `exists` checks a program path, and decides
/// which of two duplicates is kept.
pub fn tidy_pins(pins: Vec<Pin>, exists: impl Fn(&str) -> bool) -> Vec<Pin> {
    let mut out: Vec<Pin> = Vec::new();
    for p in pins {
        let same = out.iter().position(|q| match (&p.app_id, &q.app_id) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => p.exe.is_some() && p.exe.as_deref().map(str::to_lowercase) == q.exe.as_deref().map(str::to_lowercase),
            _ => false,
        });
        match same {
            None => out.push(p),
            Some(i) => {
                let there = |p: &Pin| p.exe.as_deref().is_none_or(&exists);
                if !there(&out[i]) && there(&p) {
                    out[i] = p;
                }
            }
        }
    }
    out
}

/// The item ID lists in the taskbar's `Favorites` registry value, in the taskbar's order. The
/// layout is not documented by Microsoft: per pin a 0 byte, a 32-bit length and an item ID list,
/// then a 0xFF byte. None if the value does not match that exactly.
pub fn favorites(blob: &[u8]) -> Option<Vec<&[u8]>> {
    let mut out = Vec::new();
    let mut rest = blob;
    loop {
        match rest.split_first()? {
            (0xFF, _) => return Some(out),
            (0, tail) => {
                let (len, tail) = tail.split_first_chunk::<4>()?;
                let list = tail.get(..u32::from_le_bytes(*len) as usize)?;
                if !id_list(list) {
                    return None;
                }
                out.push(list);
                rest = &tail[list.len()..];
            }
            _ => return None,
        }
    }
}

/// Whether the bytes are one whole item ID list: items that each start with their own 16-bit
/// size, then a zero size. Windows trusts these sizes, so they are checked before it reads them.
fn id_list(mut b: &[u8]) -> bool {
    loop {
        let Some((size, _)) = b.split_first_chunk::<2>() else { return false };
        match u16::from_le_bytes(*size) as usize {
            0 => return b.len() == 2,
            1 | 2 => return false,
            n if n > b.len() => return false,
            n => b = &b[n..],
        }
    }
}

/// The app ID in an item's full parsing name when the item is in the Applications folder
/// (`shell:AppsFolder`), where Windows keeps what has no shortcut.
pub fn apps_folder_id(name: &str) -> Option<&str> {
    const APPS: &str = r"::{4234D49B-0245-4DF3-B780-3893943456E1}\";
    let (head, id) = name.split_at_checked(APPS.len())?;
    (head.eq_ignore_ascii_case(APPS) && !id.is_empty()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(name: &str, id: Option<&str>, exe: Option<&str>) -> Pin {
        Pin { name: name.into(), app_id: id.map(Into::into), exe: exe.map(Into::into), link: None }
    }

    #[test]
    fn duplicates_go_and_missing_programs_stay() {
        let pins = vec![
            pin("File Explorer", Some("Microsoft.Windows.Explorer"), None),
            pin("File Explorer (2)", Some("microsoft.windows.explorer"), None),
            pin("Portable", Some("Portable"), Some(r"e:\gone\portable.exe")),
            pin("Steam", None, Some(r"c:\steam\steam.exe")),
            pin("Steam", None, Some(r"C:\Steam\Steam.exe")),
            pin("Edge old", Some("MSEdge"), Some(r"c:\gone\msedge.exe")),
            pin("Edge", Some("MSEdge"), Some(r"c:\edge\msedge.exe")),
        ];
        let kept = tidy_pins(pins, |p| !p.contains("gone"));
        let names: Vec<&str> = kept.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["File Explorer", "Portable", "Steam", "Edge"]);
    }

    #[test]
    fn json_round_trip() {
        let p = Pin { link: Some(r"C:\l\Thing.lnk".into()), ..pin("Thing", None, Some(r"c:\tools\thing.exe")) };
        assert_eq!(Pin::from_json(&p.to_json()), Some(p));
        assert_eq!(Pin::from_json(&json!({ "name": "Nothing" })), None, "a pin must start something");
    }

    #[test]
    fn favorites_split_in_order_or_not_at_all() {
        let a: &[u8] = &[4, 0, 0xAA, 0xBB, 0, 0];
        let b: &[u8] = &[3, 0, 0xCC, 5, 0, 1, 2, 3, 0, 0];
        let mut blob = Vec::new();
        for l in [a, b] {
            blob.push(0);
            blob.extend((l.len() as u32).to_le_bytes());
            blob.extend(l);
        }
        let open = blob.clone();
        blob.push(0xFF);
        assert_eq!(favorites(&blob), Some(vec![a, b]));
        assert_eq!(favorites(&[0xFF]), Some(vec![]));
        for bad in [&open[..], &blob[..8], &[], &[7], &[0, 0xFF, 0xFF, 0xFF, 0xFF, 0], &[0, 2, 0, 0, 0, 9, 0, 0xFF], &[0, 3, 0, 0, 0, 0, 0, 1, 0xFF]] {
            assert_eq!(favorites(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn store_apps_are_known_by_their_folder() {
        assert_eq!(apps_folder_id(r"::{4234d49b-0245-4df3-b780-3893943456e1}\Calc_8wek!App"), Some("Calc_8wek!App"));
        assert_eq!(apps_folder_id(r"C:\Users\kính\TaskBar\Thing with a long enough name.lnk"), None);
        assert_eq!(apps_folder_id(""), None);
    }
}
