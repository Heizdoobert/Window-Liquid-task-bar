//! How much memory the web view should aim for. WebView2 only.

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    #[default]
    Normal,
    Low,
}

/// The level last asked for, and whether a failure was already reported. Starts at Normal
/// (WebView2's default), with nothing reported.
#[derive(Default)]
pub struct Memory {
    level: Level,
    reported: bool,
}

impl Memory {
    /// The level to ask for now, or `None` when it has not changed.
    pub fn change(&mut self, visible: bool, minimized: bool) -> Option<Level> {
        let wanted = if !visible || minimized { Level::Low } else { Level::Normal };
        (wanted != std::mem::replace(&mut self.level, wanted)).then_some(wanted)
    }

    /// Whether this failure is the first, so the log gets one line.
    pub fn failed(&mut self) -> bool {
        !std::mem::replace(&mut self.reported, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_lowers_the_level_once_and_showing_raises_it_once() {
        let mut memory = Memory::default();
        assert_eq!(memory.change(true, false), None);
        assert_eq!(memory.change(false, false), Some(Level::Low));
        assert_eq!(memory.change(false, false), None);
        assert_eq!(memory.change(true, false), Some(Level::Normal));
        assert_eq!(memory.change(true, false), None);
    }

    #[test]
    fn minimized_counts_as_hidden() {
        let mut memory = Memory::default();
        assert_eq!(memory.change(true, true), Some(Level::Low));
        assert_eq!(memory.change(false, true), None);
        assert_eq!(memory.change(true, false), Some(Level::Normal));
    }

    #[test]
    fn a_start_hidden_is_low_at_once() {
        assert_eq!(Memory::default().change(false, false), Some(Level::Low));
    }

    #[test]
    fn only_the_first_failure_is_reported_and_later_changes_are_still_offered() {
        let mut memory = Memory::default();
        assert_eq!(memory.change(false, false), Some(Level::Low));
        assert!(memory.failed());
        assert!(!memory.failed());
        assert_eq!(memory.change(true, false), Some(Level::Normal));
    }
}
