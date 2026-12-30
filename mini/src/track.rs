//! Which of the page's titles is a new song.

/// The title between songs and during an advert.
const PLAIN: &str = "YouTube Music";

#[derive(Default)]
pub struct Songs {
    last: String,
}

impl Songs {
    pub fn is_new(&mut self, title: &str) -> bool {
        // A seek shows the plain title and then the same song again.
        if title.is_empty() || title == PLAIN || title == self.last {
            return false;
        }
        title.clone_into(&mut self.last);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_song_is_new() {
        let mut songs = Songs::default();
        assert!(!songs.is_new(""));
        assert!(!songs.is_new(PLAIN));
        assert!(songs.is_new("first"));
        assert!(!songs.is_new("first"));
        assert!(!songs.is_new(PLAIN));
        assert!(!songs.is_new(""));
        assert!(!songs.is_new("first"));
        assert!(songs.is_new("second"));
    }
}
