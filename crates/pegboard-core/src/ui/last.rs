//! What a session's card on the built-in page says its agent did last. Made of the entry the
//! action log wrote (`LastCommand`), so nothing shows here that the recording does not keep;
//! addresses inside a word lose more than they do there (`without_query`): the card is in
//! sight without anyone asking for it.

use serde::Serialize;

use crate::actionlog::WrittenCommand;
use crate::confirm::details::display_text;
use crate::recording::events::scrub_urls;

/// The most of a command line a card gets.
pub const COMMAND_CHARS: usize = 200;
/// The most of an address: a whole host fits, so it is never cut in its host.
pub const PAGE_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownCommand {
    pub seq: u64,
    pub ts: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// `word` up to the query or fragment of an address in it, which may be relative
/// (`a[href="/reset?token=…"]`): what follows is left out, to the end of the word. A `#` or `?`
/// of a selector or a sentence (`#buy`) stays.
fn without_query(word: &str) -> String {
    let mut start = 0;
    for (i, c) in word.char_indices() {
        let in_address = word[start..i].contains('/');
        if (matches!(c, '?' | '#') && in_address) || (c == '?' && word[i..].contains('=')) {
            return format!("{}…", &word[..i]);
        }
        if c.is_whitespace() || "\"'<>()[]{}`".contains(c) {
            start = i + c.len_utf8();
        }
    }
    word.to_string()
}

/// `data:` carries its content in the address itself.
fn without_data(word: &str) -> String {
    match word.to_ascii_lowercase().find("data:") {
        Some(at) => format!("{}…", &word[..at + "data:".len()]),
        None => word.to_string(),
    }
}

pub fn shown(last: &WrittenCommand) -> ShownCommand {
    let words: Vec<String> = last
        .entry
        .args
        .iter()
        .map(|w| scrub_urls(&without_data(&without_query(w))))
        .collect();
    ShownCommand {
        seq: last.entry.seq,
        ts: last.entry.ts.clone(),
        command: display_text(&words.join(" "), COMMAND_CHARS),
        url: last.page.as_deref().map(|u| display_text(u, PAGE_CHARS)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actionlog::{logged_args, url_for_log, ActionEntry, REDACTED};

    fn words(line: &[&str]) -> Vec<String> {
        line.iter().map(|w| w.to_string()).collect()
    }

    /// The card's text of a command line, logged as `daemon::run_command` logs it.
    fn card(line: &[&str], hides_typed: bool, url: &str) -> ShownCommand {
        let argv = words(line);
        let entry = ActionEntry {
            seq: 7,
            ts: "2026-12-22T02:00:00Z".into(),
            command: argv[0].clone(),
            args: logged_args(&argv, hides_typed),
            url: Some(url_for_log(url)),
            ..ActionEntry::default()
        };
        let page = entry.url.clone();
        shown(&WrittenCommand { entry, page })
    }

    const SECRET: &str = "hunter2";

    #[test]
    fn a_command_is_said_as_the_recording_keeps_it() {
        let c = card(&["click", "#buy"], false, "https://shop.test/list?q=1#top");
        assert_eq!(c.command, "click #buy");
        assert_eq!(c.url.as_deref(), Some("https://shop.test/list"));
        // Typed into a harmless field: kept in the recording, so said here.
        let c = card(&["fill", "#q", "무선 키보드"], false, "https://shop.test/");
        assert_eq!(c.command, "fill #q 무선 키보드");
    }

    #[test]
    fn no_secret_reaches_the_card() {
        let typed: &[&[&str]] = &[
            &["fill", "#pw", SECRET],
            &["type", "@e3", "--clear", "--", SECRET],
            &["keyboard", "type", SECRET],
            &["fill", "#otp", SECRET],
            &["fill", "#card", SECRET],
        ];
        for line in typed {
            let c = card(line, true, "https://a.test/");
            assert!(!c.command.contains(SECRET), "{c:?}");
            assert!(c.command.contains(REDACTED), "{c:?}");
        }
        // Never kept, wherever the text went.
        let always: &[&[&str]] = &[
            &["cookies", "set", "sid", SECRET],
            &["storage", "local", "set", "k", SECRET],
            &["storage", "session", "set", "k", SECRET],
            &["eval", "login('hunter2')"],
        ];
        for line in always {
            let c = card(line, false, "https://a.test/");
            assert!(!c.command.contains(SECRET), "{c:?}");
        }
    }

    #[test]
    fn what_follows_the_address_is_left_out_of_every_word() {
        for line in [
            &["open", "https://a.test/reset?token=hunter2"][..],
            &["open", "https://a.test/cb#access_token=hunter2"],
            &["open", "https://me:hunter2@a.test/x"],
            &["open", "data:text/html,hunter2 more hunter2"],
            &["click", "a[href=\"https://a.test/x?hunter2\"]"],
            &["click", "a[href='https://a.test/x?t=1 hunter2']"],
            &["click", "a[href=\"/reset?token=hunter2\"]"],
            &["click", "a[href=\"?token=hunter2\"]"],
            &["click", "a[href='/cb#hunter2']"],
            &["click", "a[href='//a.test/cb#hunter2']"],
            &["find", "text", "see www.a.test/r?hunter2", "click"],
            &["fill", "#q", "https://me:hunter2@a.test/"],
            &["fill", "#q", "DATA:text/plain,hunter2 and hunter2"],
        ] {
            let c = card(line, false, "https://me:hunter2@a.test/p?t=hunter2#hunter2");
            let json = serde_json::to_string(&c).unwrap();
            assert!(!json.contains(SECRET), "{json}");
        }
        // A selector and a sentence are not addresses.
        for (line, want) in [
            (&["click", "#form #buy"][..], "click #form #buy"),
            (&["click", "div#a[name=q]"], "click div#a[name=q]"),
            (
                &["find", "text", "정말 삭제할까요?"],
                "find text 정말 삭제할까요?",
            ),
        ] {
            assert_eq!(card(line, false, "https://a.test/").command, want);
        }
    }

    #[test]
    fn a_word_cannot_break_the_line_or_turn_it() {
        let c = card(
            &["fill", "#q", "a\nb\u{202e}c\u{200b}d"],
            false,
            "https://a.test/",
        );
        assert_eq!(c.command, "fill #q a\\u{a}b\\u{202e}c\\u{200b}d");
        let long = card(&["fill", "#q", &"가".repeat(900)], false, "https://a.test/");
        assert_eq!(long.command.chars().count(), COMMAND_CHARS + 1);
        assert!(long.command.ends_with('…'));
    }

    #[test]
    fn a_host_is_never_cut() {
        let host = format!("{0}.{0}.{0}.{1}.test", "a".repeat(63), "b".repeat(56));
        let c = card(
            &["get", "title"],
            false,
            &format!("https://{host}/{}", "p".repeat(900)),
        );
        assert!(c.url.unwrap().starts_with(&format!("https://{host}/p")));
    }
}
