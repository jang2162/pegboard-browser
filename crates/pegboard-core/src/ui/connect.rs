//! What the built-in page needs to write the MCP setting that connects an agent: where this
//! program is, and what a new session of this machine is held to whatever the setting says.

use std::path::Path;

use serde_json::{json, Value};

use crate::sync::Rules;

/// Where macOS runs an app from that is not installed yet: its quarantine's copy, and a
/// mounted disk image. The path is gone when the app quits (or the image is ejected).
fn is_passing(exe: &Path) -> bool {
    let has = |name: &str| exe.iter().any(|c| c == name);
    (has("AppTranslocation") && exe.starts_with("/private/var/folders"))
        || exe.starts_with("/Volumes")
}

/// `overview`'s `connect`. `exe` is this program with its links resolved; without one, and for
/// a passing place, no `command` is given and the page names the place the app belongs in.
pub fn connect(exe: Option<&Path>, rules: &Rules) -> Value {
    let passing = exe.is_some_and(is_passing);
    let command = exe.filter(|_| !passing).and_then(Path::to_str);
    json!({
        "command": command,
        "moveFirst": passing,
        "requireAllowDomain": rules.require_allow_domain,
        "forceNoLocalhost": rules.force_no_localhost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(exe: &str) -> Value {
        connect(Some(Path::new(exe)), &Rules::default())
    }

    #[test]
    fn the_command_is_this_program_where_it_stays() {
        for exe in [
            "/Applications/Pegboard.app/Contents/Helpers/pegboard",
            "/opt/apps/Pegboard 2.app/Contents/Helpers/pegboard",
        ] {
            assert_eq!(at(exe)["command"], exe);
            assert_eq!(at(exe)["moveFirst"], false);
        }
    }

    #[test]
    fn a_place_that_passes_is_no_command() {
        for exe in [
            "/private/var/folders/ab/xyz/T/AppTranslocation/0A1B/d/Pegboard.app/Contents/Helpers/pegboard",
            "/Volumes/Pegboard/Pegboard.app/Contents/Helpers/pegboard",
        ] {
            assert_eq!(at(exe)["command"], Value::Null, "{exe}");
            assert_eq!(at(exe)["moveFirst"], true, "{exe}");
        }
        let unknown = connect(None, &Rules::default());
        assert_eq!(
            (&unknown["command"], &unknown["moveFirst"]),
            (&Value::Null, &json!(false))
        );
    }

    #[test]
    fn the_rules_in_force_are_told() {
        let rules = Rules {
            require_allow_domain: true,
            force_no_localhost: true,
            ..Rules::default()
        };
        let v = connect(None, &rules);
        assert_eq!(
            (&v["requireAllowDomain"], &v["forceNoLocalhost"]),
            (&json!(true), &json!(true))
        );
        let v = connect(None, &Rules::default());
        assert_eq!(
            (&v["requireAllowDomain"], &v["forceNoLocalhost"]),
            (&json!(false), &json!(false))
        );
    }
}
