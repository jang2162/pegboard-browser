//! The methods the built-in Pegboard page may call over the `Pegboard` domain
//! (`Pegboard.uiRequest`), and which of them change something. The browser keeps the same
//! list (`browser/pegboard/webui/pegboard_ui_methods.h`) and checks it first; the daemon
//! checks it again here. None of them is a method of the core API socket.

/// Whether a method changes something. A change is sent by the browser only when the page
/// consumed a person's input (user activation) for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Read,
    Change,
}

use Change::{Change as Writes, Read};

/// Every method, in the order of the design's table (3-3 design 5.2).
pub const METHODS: &[(&str, Change)] = &[
    ("overview", Read),
    ("recordings.list", Read),
    ("recordings.get", Read),
    ("recordings.frame", Read),
    ("recordings.keep", Writes),
    ("recordings.delete", Writes),
    ("confirmations.history", Read),
    ("confirmations.respond", Writes),
    ("sessions.tabs", Read),
    ("sessions.close", Writes),
    ("settings.get", Read),
    ("settings.set", Writes),
];

/// The method's kind; `None` for a method the page may not call.
pub fn lookup(method: &str) -> Option<Change> {
    METHODS
        .iter()
        .find(|(name, _)| *name == method)
        .map(|(_, change)| *change)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_closed_and_marks_the_changes() {
        assert_eq!(lookup("overview"), Some(Change::Read));
        assert_eq!(lookup("settings.set"), Some(Change::Change));
        for m in [
            "",
            "session.create",
            "command.exec",
            "recording.get",
            "Overview",
            "overview ",
            "settings.set\u{0}",
        ] {
            assert_eq!(lookup(m), None, "{m:?}");
        }
        let changes: Vec<&str> = METHODS
            .iter()
            .filter(|(_, c)| *c == Change::Change)
            .map(|(m, _)| *m)
            .collect();
        assert_eq!(
            changes,
            [
                "recordings.keep",
                "recordings.delete",
                "confirmations.respond",
                "sessions.close",
                "settings.set"
            ]
        );
    }
}
