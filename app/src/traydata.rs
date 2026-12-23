//! The bytes `Shell_NotifyIcon` sends to the tray window. Any program can send anything there,
//! so every read is checked against what came. No Win32 here, so it is tested on any system:
//! `rustc --test --edition 2024 src/traydata.rs`.

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETFOCUS: u32 = 3;
pub const NIM_SETVERSION: u32 = 4;
pub const NIF_MESSAGE: u32 = 0x01;
pub const NIF_ICON: u32 = 0x02;
pub const NIF_TIP: u32 = 0x04;
pub const NIF_STATE: u32 = 0x08;
pub const NIF_GUID: u32 = 0x20;
pub const NIF_SHOWTIP: u32 = 0x80;
pub const NIS_HIDDEN: u32 = 0x01;
/// `SHELLTRAYDATA`'s signature.
pub const SIGNATURE: u32 = 0x3475_3423;

/// One `Shell_NotifyIcon` call, read from its WM_COPYDATA bytes.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Notify {
    pub message: u32,
    pub owner: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    /// The version (with NIM_SETVERSION).
    pub version: u32,
    /// Its bytes as sent: only compared, never read.
    pub guid: Option<u128>,
}

/// Which icon, however the list around it changes. Drawing, clicks, the keyboard and assistive
/// programs keep this, never a place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrayId {
    /// Its bytes as sent. Icons that have one may share a window and number.
    Guid(u128),
    /// The window that added it, and its number there.
    Window(isize, u32),
}

impl TrayId {
    pub fn new(owner: isize, uid: u32, guid: Option<u128>) -> TrayId {
        guid.map_or(TrayId::Window(owner, uid), TrayId::Guid)
    }
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn text_at(b: &[u8], at: usize, chars: usize) -> String {
    let Some(s) = b.get(at..at + chars * 2) else { return String::new() };
    let wide: Vec<u16> = s.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&wide)
}

/// Reads a `SHELLTRAYDATA`: signature, message, then the 32-bit-handle `NOTIFYICONDATAW` (the
/// same layout from 32- and 64-bit programs). Programs written for Windows 2000 send the short
/// form, with a 64-character tip and nothing after it.
pub fn parse(b: &[u8]) -> Option<Notify> {
    if u32_at(b, 0)? != SIGNATURE {
        return None;
    }
    let message = u32_at(b, 4)?;
    let d = 8;
    let size = u32_at(b, d)? as usize;
    let mut n = Notify { message, owner: u32_at(b, d + 4)?, uid: u32_at(b, d + 8)?, flags: u32_at(b, d + 12)?, callback: u32_at(b, d + 16)?, icon: u32_at(b, d + 20)?, ..Default::default() };
    if size <= 152 {
        n.tip = text_at(b, d + 24, 64);
        return Some(n);
    }
    n.tip = text_at(b, d + 24, 128);
    n.state = u32_at(b, d + 280).unwrap_or(0);
    n.state_mask = u32_at(b, d + 284).unwrap_or(0);
    n.version = u32_at(b, d + 800).unwrap_or(0);
    if n.flags & NIF_GUID != 0 {
        n.guid = b.get(d + 936..d + 952).and_then(|g| g.try_into().ok()).map(u128::from_le_bytes);
    }
    Some(n)
}

/// Builds a `SHELLTRAYDATA` (the stand-in programs of a QA run, and the tests).
pub fn build(message: u32, owner: u32, uid: u32, callback: u32, icon: u32, tip: &str) -> Vec<u8> {
    let mut b = vec![0u8; 8 + 956];
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut b, 0, SIGNATURE);
    put(&mut b, 4, message);
    put(&mut b, 8, 956);
    put(&mut b, 12, owner);
    put(&mut b, 16, uid);
    put(&mut b, 20, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
    put(&mut b, 24, callback);
    put(&mut b, 28, icon);
    for (i, c) in tip.encode_utf16().take(127).enumerate() {
        b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
    }
    put(&mut b, 808, 4);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_icon_data_is_read_as_explorer_reads_it() {
        let b = build(NIM_ADD, 0x1234, 7, 0x405, 0x99, "Discord");
        let n = parse(&b).unwrap();
        assert_eq!((n.message, n.owner, n.uid, n.callback, n.icon), (NIM_ADD, 0x1234, 7, 0x405, 0x99));
        assert_eq!(n.tip, "Discord");
        assert_eq!(n.flags & NIF_SHOWTIP, NIF_SHOWTIP);
        assert_eq!(n.version, 4);
        assert_eq!(n.guid, None);
        // Not a tray call.
        let mut bad = b.clone();
        bad[0] = 0;
        assert_eq!(parse(&bad), None);
        assert_eq!(parse(&b[..10]), None, "cut short");
    }

    #[test]
    fn the_short_form_has_a_64_character_tip() {
        let mut b = build(NIM_MODIFY, 1, 2, 3, 4, "");
        b[8..12].copy_from_slice(&152u32.to_le_bytes());
        let long: String = "x".repeat(100);
        for (i, c) in long.encode_utf16().enumerate().take(100) {
            b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        let n = parse(&b[..8 + 152]).unwrap();
        assert_eq!(n.tip.len(), 64);
        assert_eq!(n.version, 0);
    }

    #[test]
    fn icons_with_a_guid_are_known_by_it() {
        let mut b = build(NIM_ADD, 1, 2, 3, 4, "x");
        let flags = u32_at(&b, 20).unwrap() | NIF_GUID;
        b[20..24].copy_from_slice(&flags.to_le_bytes());
        let g = 0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128;
        b[8 + 936..8 + 952].copy_from_slice(&g.to_le_bytes());
        assert_eq!(parse(&b).unwrap().guid, Some(g));
        assert_eq!(parse(&b[..8 + 951]).unwrap().guid, None, "cut inside the GUID");
    }

    #[test]
    fn an_id_still_names_its_icon_after_the_list_changes() {
        let id = |(owner, uid, guid)| TrayId::new(owner, uid, guid);
        let mut icons = vec![(1, 0, None), (2, 0, Some(7)), (2, 0, Some(8)), (2, 0, None), (2, 1, None)];
        let ids: Vec<TrayId> = icons.iter().copied().map(id).collect();
        for (n, i) in ids.iter().enumerate() {
            assert_eq!(ids.iter().position(|x| x == i), Some(n), "every icon has an id of its own");
        }
        let (gone, kept) = (ids[0], ids[2]);
        icons.remove(0);
        let find = |i| icons.iter().copied().find(|x| id(*x) == i);
        assert_eq!(find(kept), Some((2, 0, Some(8))));
        assert_eq!(find(gone), None, "not the icon that took its place");
        assert_eq!(id((9, 9, Some(8))), kept, "a GUID counts before the window");
    }

    #[test]
    fn a_message_cut_anywhere_is_refused_or_read_without_what_is_missing() {
        let whole = build(NIM_ADD, 0x1234, 7, 0x405, 0x99, "Discord");
        for len in 0..=whole.len() {
            match parse(&whole[..len]) {
                None => assert!(len < 32, "{len} bytes hold every field needed"),
                Some(n) => {
                    assert!(len >= 32);
                    assert_eq!((n.owner, n.uid, n.icon), (0x1234, 7, 0x99));
                    assert_eq!(n.tip, if len >= 32 + 256 { "Discord" } else { "" });
                    assert_eq!(n.version, if len >= 812 { 4 } else { 0 });
                }
            }
        }
    }

    #[test]
    fn random_bytes_never_break_it() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut read = 0;
        for round in 0..50_000 {
            let len = next() as usize % 1100;
            let mut b: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            // Most rounds get past the signature, and half of those claim the short form.
            if round % 4 != 0 && len >= 12 {
                b[..4].copy_from_slice(&SIGNATURE.to_le_bytes());
                if round % 2 == 0 {
                    b[8..12].copy_from_slice(&152u32.to_le_bytes());
                }
            }
            if let Some(n) = parse(&b) {
                read += 1;
                assert!(n.tip.encode_utf16().count() <= 128);
            }
        }
        assert!(read > 30_000, "{read}");
    }
}
