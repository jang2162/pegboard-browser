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

/// Every method, in the order of the design's tables (3-3 design 5.2, then phase 5 S38;
/// docs/plans/phase5-notes/ui-protocol-5a.md).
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
    // Phase 5a (ui::remote; policy.local.* in ui::policy).
    ("remote.browsers", Read),
    ("remote.sessions", Read),
    ("remote.recordings.list", Read),
    ("remote.recordings.get", Read),
    ("remote.confirm.respond", Writes),
    ("account.members", Read),
    ("account.grant", Writes),
    ("account.ungrant", Writes),
    ("account.rename", Writes),
    ("account.remove", Writes),
    ("account.audit", Read),
    ("settings.sync.get", Read),
    ("settings.sync.set", Writes),
    ("policy.local.get", Read),
    ("policy.local.set", Writes),
    // Phase 5 task 10b: the live remote screen (ui::live). `frame` is what the browser's
    // `live/` path asks; `release` and `close` only let go (the browser never refuses them);
    // `input` is a change of its own kind in the browser (control on from a person's input
    // first, a press only with a person's input).
    ("remote.screen.open", Read),
    ("remote.screen.frame", Read),
    ("remote.screen.control", Writes),
    ("remote.screen.release", Read),
    ("remote.screen.input", Writes),
    ("remote.screen.close", Read),
    // Design 3a-100: what a live screen shows now (control, may control), read when the
    // pages are told a screen changed.
    ("remote.screen.state", Read),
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
                "settings.set",
                "remote.confirm.respond",
                "account.grant",
                "account.ungrant",
                "account.rename",
                "account.remove",
                "settings.sync.set",
                "policy.local.set",
                "remote.screen.control",
                "remote.screen.input",
            ]
        );
    }
}
