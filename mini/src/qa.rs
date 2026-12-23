//! The local page of a `--qa` run: it plays a silent clip and puts the clip's time in the
//! title. No network, no sound, no account.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// Longer than any QA run, so the time only goes up.
pub const CLIP_SECONDS: u32 = 600;

pub const PAGE: &str = r#"<!doctype html>
<meta charset="utf-8">
<title>starting</title>
<body style="background:#111;color:#eee;font:14px sans-serif">
<p>liquid-mini QA: a silent clip is playing.</p>
<audio src="clip.wav" autoplay controls></audio>
<script>
const clip = document.querySelector("audio");
setInterval(() => {
  document.title = `t=${clip.currentTime.toFixed(2)} paused=${clip.paused}`;
}, 1000);
</script>
"#;

/// Silence as an 8 kHz, 8-bit, mono WAV file.
pub fn silence(seconds: u32) -> Vec<u8> {
    const RATE: u32 = 8000;
    let data = RATE * seconds;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 1, 0]); // PCM, one channel
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes()); // bytes per second
    wav.extend_from_slice(&[1, 0, 8, 0]); // block size, bits
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.resize(44 + data as usize, 128);
    wav
}

/// Serves the page and the clip on this machine only, for a web view that cannot play
/// audio from a protocol of its own (WebKitGTK). Returns the origin.
pub fn serve(clip: Vec<u8>) -> std::io::Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let origin = format!("http://{}/", listener.local_addr()?);
    let clip = Arc::new(clip);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let clip = clip.clone();
            // The player keeps a connection open while it asks for another.
            std::thread::spawn(move || answer(stream, &clip));
        }
    });
    Ok(origin)
}

/// One request per connection.
fn answer(mut stream: TcpStream, clip: &[u8]) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
        }
    }
    let _ = stream.write_all(&reply(&String::from_utf8_lossy(&head), clip));
}

/// The whole response to a request's head: the clip (or the part a `Range` asks for), or
/// the page.
fn reply(head: &str, clip: &[u8]) -> Vec<u8> {
    let path = head.split_whitespace().nth(1).unwrap_or("/");
    let (kind, body) =
        if path == "/clip.wav" { ("audio/wav", clip) } else { ("text/html; charset=utf-8", PAGE.as_bytes()) };
    let range = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if !name.eq_ignore_ascii_case("range") {
            return None;
        }
        let (from, to) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
        let from: usize = from.parse().ok()?;
        let last = body.len().checked_sub(1)?;
        let to = if to.is_empty() { last } else { to.parse::<usize>().ok()?.min(last) };
        (from <= to).then_some((from, to))
    });
    let (status, extra, part) = match range {
        Some((from, to)) => {
            ("206 Partial Content", format!("Content-Range: bytes {from}-{to}/{}\r\n", body.len()), &body[from..=to])
        }
        None => ("200 OK", String::new(), body),
    };
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{extra}Connection: close\r\n\r\n",
        part.len()
    )
    .into_bytes();
    response.extend_from_slice(part);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_gets_its_part_of_the_clip() {
        let clip = b"0123456789";
        let text = |head: &str| String::from_utf8(reply(head, clip)).unwrap();
        let whole = text("GET /clip.wav HTTP/1.1\r\n\r\n");
        assert!(whole.starts_with("HTTP/1.1 200 OK") && whole.ends_with("\r\n\r\n0123456789"), "{whole}");
        let part = text("GET /clip.wav HTTP/1.1\r\nrange: bytes=4-\r\n\r\n");
        assert!(part.starts_with("HTTP/1.1 206") && part.contains("Content-Range: bytes 4-9/10\r\n"), "{part}");
        assert!(part.ends_with("\r\n\r\n456789"));
        assert!(text("GET /clip.wav HTTP/1.1\r\nRange: bytes=2-3\r\n\r\n").ends_with("\r\n\r\n23"));
        assert!(text("GET /clip.wav HTTP/1.1\r\nRange: bytes=99-\r\n\r\n").starts_with("HTTP/1.1 200"));
        assert!(text("GET / HTTP/1.1\r\n\r\n").contains("<audio src=\"clip.wav\""));
    }

    #[test]
    fn the_clip_is_a_whole_silent_wav() {
        let wav = silence(2);
        assert_eq!(wav.len(), 44 + 16000);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize, wav.len() - 8);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 16000);
        assert!(wav[44..].iter().all(|&s| s == 128));
    }
}
