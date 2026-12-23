//! The files an app opened lately (its jump list's Recent). Reading them touches the files'
//! shell items, which can wait on a drive or a network share, so a thread of its own does it
//! and posts a message when the answer is there.
//!
//! Only what `IApplicationDocumentLists` gives. An app's own tasks and categories
//! (`customDestinations`) are not read.

// Allowed until `ui` asks here instead of reading them itself.
#![allow(dead_code)]

use crate::taskgroup::ButtonId;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::*;
use windows::core::HSTRING;

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    pub path: String,
}

struct Ask {
    button: ButtonId,
    app_ids: Vec<String>,
    exe: Option<String>,
}

type Answer = (ButtonId, Vec<Recent>);

pub struct JumpLists {
    asks: Sender<Ask>,
    answer: Arc<Mutex<Option<Answer>>>,
}

impl JumpLists {
    /// The `jumplist` thread; it posts `msg` to `notify` after each answer. It is not waited
    /// for when quitting: it may be stuck on a share that is gone.
    pub fn start(notify: isize, msg: u32) -> JumpLists {
        let (asks, rx) = channel::<Ask>();
        let answer = Arc::new(Mutex::new(None));
        let out = answer.clone();
        let _ = std::thread::Builder::new().name("jumplist".into()).spawn(move || {
            // SAFETY: COM for this thread's shell calls.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            while let Ok(mut ask) = rx.recv() {
                // Only the last menu opened still wants its files.
                while let Ok(newer) = rx.try_recv() {
                    ask = newer;
                }
                let files = app_ids(ask.app_ids, ask.exe.as_deref()).iter().map(|id| recent_documents(id)).find(|f| !f.is_empty()).unwrap_or_default();
                if let Ok(mut a) = out.lock() {
                    *a = Some((ask.button, files));
                }
                crate::post(notify, msg, 0);
            }
        });
        JumpLists { asks, answer }
    }

    /// Asks for an app's files. `ids`: the app IDs it may be known by, best first (its
    /// windows', its pin's, its Start menu entry's).
    pub fn ask(&self, button: ButtonId, ids: Vec<String>, exe: Option<String>) {
        let _ = self.asks.send(Ask { button, app_ids: ids, exe });
    }

    /// The last answer, once. Use it only when its button is still the one the menu is for.
    pub fn take(&self) -> Option<Answer> {
        self.answer.lock().ok()?.take()
    }
}

/// Opens a recent file as Explorer would, without waiting for its drive.
pub fn open(path: String) {
    std::thread::spawn(move || {
        // SAFETY: COM for this thread's shell calls.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        crate::apps::launch(&crate::apps::Launch::Open(path), false);
    });
}

/// The app IDs to look under, in order, each once: those given, then the ones Windows itself
/// makes for a program that sets none (its path, with a known folder's ID in front).
fn app_ids(given: Vec<String>, exe: Option<&str>) -> Vec<String> {
    // Program Files, Program Files (x86), System32, SysWOW64, Windows (after the two inside it).
    const FOLDERS: [&str; 5] = [
        "{6D809377-6AF0-444B-8957-A3773F02200E}",
        "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}",
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}",
        "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}",
        "{F38BF404-1D43-42F2-9305-67DE0B28FC23}",
    ];
    let mut ids = given;
    if let Some(exe) = exe.map(str::to_lowercase).filter(|e| !e.is_empty()) {
        ids.extend(FOLDERS.iter().find_map(|f| {
            let probe = crate::apps::path_of_app_id(&format!("{f}\\x.exe"))?;
            Some(format!("{f}\\{}", exe.strip_prefix(probe.strip_suffix("x.exe")?)?))
        }));
        ids.push(exe);
    }
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if !id.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&id)) {
            out.push(id);
        }
    }
    out
}

/// The files recorded under one app ID.
fn recent_documents(app_id: &str) -> Vec<Recent> {
    let mut out = Vec::new();
    if crate::qa() {
        return out;
    }
    // SAFETY: COM objects created and released here; strings copied before they are freed.
    unsafe {
        let Ok(lists) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else { return out };
        if lists.SetAppID(&HSTRING::from(app_id)).is_err() {
            return out;
        }
        let Ok(arr) = lists.GetList::<IObjectArray>(ADLT_RECENT, 8) else { return out };
        for i in 0..arr.GetCount().unwrap_or(0) {
            let Ok(item) = arr.GetAt::<IShellItem>(i) else { continue };
            let text = |k: SIGDN| -> Option<String> {
                let p = item.GetDisplayName(k).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            if let (Some(name), Some(path)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_DESKTOPABSOLUTEPARSING)) {
                out.push(Recent { name, path });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids_are_tried_once_each_the_given_ones_first() {
        let exe = r"D:\Tools\Thing.exe";
        assert_eq!(app_ids(vec!["Thing.App".into(), String::new(), "thing.app".into()], Some(exe)), ["Thing.App", r"d:\tools\thing.exe"]);
        assert!(app_ids(vec![], None).is_empty());
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let ids = app_ids(vec![], Some(&format!(r"{windir}\notepad.exe")));
        assert_eq!(ids[0], r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\notepad.exe");
    }
}
