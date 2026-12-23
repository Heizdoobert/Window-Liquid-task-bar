//! Which addresses the mini window may show, and what happens to the others.

use url::Url;

/// YouTube Music itself and the hosts that signing in to Google goes through. Whole names,
/// compared with the parsed host: a name that only contains one of these is someone else's.
const HOSTS: &[&str] = &[
    "music.youtube.com",
    "www.youtube.com",
    "youtube.com",
    "m.youtube.com",
    "accounts.youtube.com",
    "consent.youtube.com",
    "accounts.google.com",
    "accounts.google.com.vn",
    "consent.google.com",
    "gds.google.com",
];

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Load it in the mini window.
    Stay,
    /// A web page somewhere else: the default browser's job.
    Browser,
    /// Not a web page. Nothing opens it, so a page cannot start programs through it.
    Block,
}

pub fn decide(address: &str) -> Decision {
    if address == "about:blank" {
        return Decision::Stay;
    }
    let Ok(url) = Url::parse(address) else { return Decision::Block };
    match url.scheme() {
        "https" if url.username().is_empty() && url.password().is_none() && url.port().is_none() => {
            if url.host_str().is_some_and(|h| HOSTS.contains(&h)) { Decision::Stay } else { Decision::Browser }
        }
        "http" | "https" => Decision::Browser,
        _ => Decision::Block,
    }
}

/// Whether a web view deals with `address` itself. Anything else (`mailto:`, an app's own
/// scheme) is another program's: WebKitGTK would put an error page where the music was.
pub fn is_web(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data" | "javascript"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_and_sign_in_stay() {
        for a in [
            "https://music.youtube.com",
            "https://music.youtube.com/watch?v=abc",
            "HTTPS://Music.YouTube.com:443/",
            "https://www.youtube.com/signin?next=x",
            "https://accounts.google.com/v3/signin/identifier",
            "https://accounts.youtube.com/accounts/SetSID",
            "https://consent.youtube.com/m",
            "about:blank",
        ] {
            assert_eq!(decide(a), Decision::Stay, "{a}");
        }
    }

    #[test]
    fn look_alikes_and_other_sites_go_to_the_browser() {
        for a in [
            "https://music.youtube.com.evil.example/",
            "https://evilmusic.youtube.com.example/",
            "https://evilyoutube.com/",
            "https://youtube.com-evil.example/",
            "https://music-youtube.com/",
            "https://evil.example/music.youtube.com",
            "https://evil.example/?u=https://music.youtube.com",
            "https://evil.example#@music.youtube.com",
            "https://music.youtube.com@evil.example/",
            "https://user@music.youtube.com/",
            "https://music.youtube.com./",
            "https://music.youtube.com:8443/",
            "http://music.youtube.com/",
            "https://mail.google.com/",
            "https://google.com/",
            // A Cyrillic "о" in youtube.
            "https://music.y\u{43e}utube.com/",
            "https://evil.example\\@music.youtube.com/",
        ] {
            assert_eq!(decide(a), Decision::Browser, "{a}");
        }
    }

    #[test]
    fn another_programs_links_are_not_the_web_views() {
        for a in ["mailto:a@example.com", "vnd.youtube:abc", "intent://x#Intent;end", "file:///etc/passwd", ""] {
            assert!(!is_web(a), "{a}");
        }
        for a in ["https://example.com/", "about:blank", "blob:https://music.youtube.com/x", "data:text/html,x"] {
            assert!(is_web(a), "{a}");
        }
    }

    #[test]
    fn what_is_not_a_web_page_is_blocked() {
        for a in [
            "",
            "music.youtube.com",
            "file:///C:/Windows/System32/calc.exe",
            "data:text/html,x",
            "javascript:alert(1)",
            "ms-settings:display",
            "vnd.youtube:abc",
            "blob:https://music.youtube.com/x",
        ] {
            assert_eq!(decide(a), Decision::Block, "{a}");
        }
    }
}
