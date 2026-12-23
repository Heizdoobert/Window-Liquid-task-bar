//! The local page of a `--qa` run: it plays a silent clip and puts the clip's time in the
//! title. No network, no sound, no account.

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

#[cfg(test)]
mod tests {
    use super::*;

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
