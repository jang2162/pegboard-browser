use super::*;
use proptest::prelude::*;

fn classes() -> impl Strategy<Value = Vec<ActionClass>> {
    proptest::sample::subsequence(ActionClass::ALL.to_vec(), 0..=ActionClass::ALL.len())
}

fn asking() -> impl Strategy<Value = Vec<ActionClass>> {
    proptest::sample::subsequence(vec![ActionClass::Upload, ActionClass::State], 0..=2)
}

fn extras() -> impl Strategy<Value = Vec<RecordExtra>> {
    proptest::sample::subsequence(vec![RecordExtra::Network, RecordExtra::Console], 0..=2)
}

prop_compose! {
    fn rules()(deny in classes(), nsc in asking(), a in any::<bool>(), b in any::<bool>(),
               c in any::<bool>(), d in any::<bool>(), x in extras(), u in any::<bool>())
        -> Rules {
        Rules {
            deny: sorted(&deny),
            never_skip_confirm: sorted(&nsc),
            force_no_localhost: a,
            forbid_private_network: b,
            forbid_clipboard: c,
            require_allow_domain: d,
            forbid_record_extras: sorted(&x),
            unreadable: u,
        }
    }
}

prop_compose! {
    fn session_policy()(allow in asking(), clip in any::<bool>(), deny in classes(),
                        domains in proptest::sample::subsequence(vec!["a.example".to_string()], 0..=1),
                        pn in any::<bool>(), nl in any::<bool>(), rec in extras())
        -> SessionPolicy {
        let mut allow = allow;
        if clip { allow.push(ActionClass::Clipboard); }
        SessionPolicy {
            allow,
            deny,
            allow_domains: domains,
            allow_private_network: pn,
            no_localhost: nl,
            record: rec,
            ..SessionPolicy::default()
        }
    }
}

/// What a policy may do, as a set of permissions (true = may).
fn may(p: &SessionPolicy) -> Vec<bool> {
    let mut out: Vec<bool> = ActionClass::ALL
        .iter()
        .map(|c| {
            !p.deny.contains(c) && (p.allow.contains(c) || class_default(*c) == ClassDefault::Allow)
        })
        .collect();
    out.extend(ActionClass::ALL.iter().map(|c| p.allow.contains(c)));
    out.push(p.allow_private_network);
    out.push(!p.no_localhost);
    out.push(p.allow_domains.is_empty());
    out
}

fn no_wider(a: &SessionPolicy, b: &SessionPolicy) -> bool {
    may(a).iter().zip(may(b)).all(|(x, y)| !*x || y)
}

proptest! {
    #[test]
    fn tighten_is_never_wider_than_local(l in rules(), s in rules()) {
        prop_assert!(tighten(&l, &s).at_least_as_strict_as(&l));
    }

    #[test]
    fn tighten_is_never_wider_than_synced(l in rules(), s in rules()) {
        prop_assert!(tighten(&l, &s).at_least_as_strict_as(&s));
    }

    /// A session the rules let through is never wider than what it asked for, and an open
    /// session tightened is never wider than before.
    #[test]
    fn checked_and_open_sessions_only_narrow(r in rules(), p in session_policy()) {
        if let Ok(out) = check_session(&r, &p) {
            prop_assert!(no_wider(&out, &p));
            prop_assert!(!out.allow.iter().any(|c| r.deny.contains(c) || r.never_skip_confirm.contains(c)));
        }
        let open = tighten_open(&p, &r);
        prop_assert!(no_wider(&open, &p));
        for c in &r.deny {
            if class_default(*c) != ClassDefault::Deny {
                prop_assert!(open.deny.contains(c));
            }
        }
    }
}

#[test]
fn per_field_directions_match_the_design_table() {
    let l = Rules {
        deny: vec![ActionClass::Eval],
        never_skip_confirm: vec![ActionClass::Upload],
        force_no_localhost: true,
        ..Rules::default()
    };
    let s = Rules {
        deny: vec![ActionClass::Download],
        never_skip_confirm: vec![ActionClass::State],
        forbid_private_network: true,
        forbid_clipboard: true,
        require_allow_domain: true,
        forbid_record_extras: vec![RecordExtra::Console],
        ..Rules::default()
    };
    let t = tighten(&l, &s);
    assert_eq!(t.deny, vec![ActionClass::Eval, ActionClass::Download]);
    assert_eq!(
        t.never_skip_confirm,
        vec![ActionClass::Upload, ActionClass::State]
    );
    assert!(t.force_no_localhost && t.forbid_private_network && t.forbid_clipboard);
    assert!(t.require_allow_domain);
    assert_eq!(t.forbid_record_extras, vec![RecordExtra::Console]);
    // Recording: the shorter age, both screen-off lists, the machine's own sizes.
    let local = RecordingConfig {
        max_age_days: 14,
        max_total_gb: 3.0,
        max_per_recording_gb: 0.5,
        screen_off_domains: vec!["a.example".into()],
    };
    let mut ss = SyncedSettings::new(1);
    ss.recording.max_age_days = Some(7);
    ss.recording.screen_off_domains = vec!["B.example".into()];
    let synced = Synced::Known(ss.checked().unwrap());
    let r = tighten_recording(&local, &synced);
    assert_eq!(r.max_age_days, 7);
    assert_eq!(r.screen_off_domains, vec!["a.example", "b.example"]);
    assert_eq!((r.max_total_gb, r.max_per_recording_gb), (3.0, 0.5));
    // A longer synced age does not lengthen the local one.
    let mut ss = SyncedSettings::new(1);
    ss.recording.max_age_days = Some(30);
    assert_eq!(
        tighten_recording(&local, &Synced::Known(ss)).max_age_days,
        14
    );
    assert_eq!(tighten_recording(&local, &Synced::None), local);
}

#[test]
fn disk_sizes_paths_and_allow_domains_are_never_synced() {
    for extra in [
        r#""recording":{"maxTotalGb":1}"#,
        r#""recording":{"maxPerRecordingGb":1}"#,
        r#""policy":{"allowDomains":["a.example"]}"#,
        r#""relays":{"r":{"uploadDirs":["/tmp"]}}"#,
        r#""server":"https://x""#,
        r#""profiles":["default"]"#,
    ] {
        let text = format!(r#"{{"v":1,"version":1,{extra}}}"#);
        assert!(SyncedSettings::parse(text.as_bytes(), 1).is_err(), "{text}");
    }
    let ok = br#"{"v":1,"version":3,"policy":{"deny":["eval"]},"recording":{"maxAgeDays":7}}"#;
    assert_eq!(
        SyncedSettings::parse(ok, 3).unwrap().policy.deny,
        vec![ActionClass::Eval]
    );
    // The plaintext's version must be the log's.
    assert!(SyncedSettings::parse(ok, 4).is_err());
    assert!(SyncedSettings::parse(br#"{"v":2,"version":3}"#, 3).is_err());
    assert!(
        SyncedSettings::parse(br#"{"v":1,"version":3,"recording":{"maxAgeDays":0}}"#, 3).is_err()
    );
    assert!(SyncedSettings::parse(
        br#"{"v":1,"version":3,"recording":{"screenOffDomains":["http://x"]}}"#,
        3
    )
    .is_err());
}

fn denied_cap(r: Result<SessionPolicy, RpcError>) -> String {
    let e = r.unwrap_err();
    assert_eq!(e.code, codes::POLICY_DENIED);
    e.data.unwrap()["syncCap"].as_str().unwrap().to_owned()
}

#[test]
fn request_wider_than_effective_is_refused_with_sync_cap() {
    let r = Rules {
        deny: vec![ActionClass::Eval],
        never_skip_confirm: vec![ActionClass::Upload],
        force_no_localhost: true,
        forbid_private_network: true,
        forbid_clipboard: true,
        require_allow_domain: true,
        forbid_record_extras: vec![RecordExtra::Network],
        unreadable: false,
    };
    let base = SessionPolicy {
        allow_domains: vec!["a.example".into()],
        ..SessionPolicy::default()
    };
    let with = |f: &dyn Fn(&mut SessionPolicy)| {
        let mut p = base.clone();
        f(&mut p);
        check_session(&r, &p)
    };
    assert_eq!(
        denied_cap(with(&|p| p.allow = vec![ActionClass::Upload])),
        "neverSkipConfirm"
    );
    assert_eq!(
        denied_cap(with(&|p| p.allow = vec![ActionClass::Clipboard])),
        "forbidClipboard"
    );
    assert_eq!(
        denied_cap(with(&|p| p.allow_private_network = true)),
        "forbidPrivateNetwork"
    );
    assert_eq!(
        denied_cap(with(&|p| p.allow_domains.clear())),
        "requireAllowDomain"
    );
    assert_eq!(
        denied_cap(with(&|p| p.record = vec![RecordExtra::Network])),
        "forbidRecordExtras"
    );
    // A class the rules deny cannot be allowed (refused, not dropped quietly).
    let r2 = Rules {
        deny: vec![ActionClass::State],
        ..Rules::default()
    };
    assert_eq!(
        denied_cap(check_session(
            &r2,
            &SessionPolicy {
                allow: vec![ActionClass::State],
                ..SessionPolicy::default()
            }
        )),
        "deny"
    );
    // The two quiet narrowings.
    let ok = with(&|_| {}).unwrap();
    assert!(ok.deny.contains(&ActionClass::Eval));
    assert!(ok.no_localhost);
    // Unreadable synced settings: no new session.
    let u = Rules {
        unreadable: true,
        ..Rules::default()
    };
    assert_eq!(
        denied_cap(check_session(&u, &SessionPolicy::default())),
        "unreadable"
    );
    assert!(check_session(&Rules::default(), &SessionPolicy::default()).is_ok());
}

#[test]
fn local_policy_table_is_parsed_and_unknown_keys_refused() {
    let p = LocalPolicy::parse(
        "[policy]\ndeny = [\"eval\"]\nnever_skip_confirm = [\"state\"]\nforce_no_localhost = true\n\
         forbid_record_extras = [\"console\"]\n[recording]\nmax_age_days = 3\n",
    )
    .unwrap();
    assert_eq!(p.deny, vec![ActionClass::Eval]);
    assert_eq!(p.rules().forbid_record_extras, vec![RecordExtra::Console]);
    assert!(p.force_no_localhost);
    assert_eq!(LocalPolicy::parse("").unwrap(), LocalPolicy::default());
    assert!(LocalPolicy::parse("[policy]\nallow_domains = [\"x\"]\n").is_err());
    assert!(LocalPolicy::parse("[policy]\nnever_skip_confirm = [\"eval\"]\n").is_err());
    // The recording parser accepts the table beside its own.
    assert!(RecordingConfig::parse("[policy]\ndeny = [\"eval\"]\n").is_ok());
}

#[test]
fn synced_file_reads_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join(SYNCED_FILE);
    assert_eq!(Synced::load_from(&p), Synced::None);
    std::fs::write(&p, "{").unwrap();
    assert_eq!(Synced::load_from(&p), Synced::Unreadable { last: None });
    std::fs::write(&p, r#"{"state":"unreadable","version":3}"#).unwrap();
    assert_eq!(Synced::load_from(&p), Synced::Unreadable { last: None });
    std::fs::write(&p, r#"{"state":"none"}"#).unwrap();
    assert_eq!(Synced::load_from(&p), Synced::None);
    let s = SyncedSettings::new(2);
    let f = SyncedFile::Known {
        settings: s.clone(),
        hash: None,
        behind: None,
    };
    std::fs::write(&p, serde_json::to_vec(&f).unwrap()).unwrap();
    assert_eq!(Synced::load_from(&p), Synced::Known(s));
}

#[test]
fn open_sessions_lose_record_extras_the_rules_forbid() {
    let r = Rules {
        forbid_record_extras: vec![RecordExtra::Network],
        ..Rules::default()
    };
    let p = SessionPolicy {
        record: vec![RecordExtra::Network, RecordExtra::Console],
        ..SessionPolicy::default()
    };
    assert_eq!(tighten_open(&p, &r).record, vec![RecordExtra::Console]);
}

#[test]
fn the_device_and_relay_files_both_only_tighten() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::paths::paths_in(dir.path());
    let write = |name: &str, s: &SyncedSettings| {
        let f = SyncedFile::Known {
            settings: s.clone(),
            hash: None,
            behind: None,
        };
        std::fs::write(dir.path().join(name), serde_json::to_vec(&f).unwrap()).unwrap();
    };
    let mut a = SyncedSettings::new(3);
    a.policy.deny = vec![ActionClass::Eval];
    a.recording.max_age_days = Some(30);
    a.relays.insert(
        "r1".into(),
        SyncCaps {
            profiles: Some(vec!["default".into(), "work".into()]),
            deny: vec![],
            max_sessions: Some(4),
        },
    );
    let mut b = SyncedSettings::new(9);
    b.policy.forbid_clipboard = true;
    b.recording.max_age_days = Some(7);
    b.relays.insert(
        "r1".into(),
        SyncCaps {
            profiles: Some(vec!["work".into()]),
            deny: vec![ActionClass::Upload],
            max_sessions: Some(8),
        },
    );
    write(SYNCED_FILE, &a);
    write(SYNCED_RELAY_FILE, &b);
    let Synced::Known(m) = Synced::load(&paths) else {
        panic!("not known")
    };
    assert_eq!(m.policy.deny, vec![ActionClass::Eval]);
    assert!(m.policy.forbid_clipboard);
    assert_eq!(m.recording.max_age_days, Some(7));
    let r = &m.relays["r1"];
    assert_eq!(r.profiles, Some(vec!["work".to_string()]));
    assert_eq!(r.deny, vec![ActionClass::Upload]);
    assert_eq!(r.max_sessions, Some(4));
    // The relay file unreadable: the device's settings still tighten, and only the relay's
    // caps stop sessions (security review I-5); the device file unreadable: no new session
    // here, and the relay's settings still tighten (C1).
    std::fs::write(dir.path().join(SYNCED_RELAY_FILE), b"{").unwrap();
    assert_eq!(Synced::load(&paths), Synced::Known(a.clone()));
    write(SYNCED_RELAY_FILE, &b);
    std::fs::write(dir.path().join(SYNCED_FILE), b"{").unwrap();
    let r = synced_rules(&Synced::load(&paths));
    assert!(r.unreadable);
    assert!(r.forbid_clipboard);
    write(SYNCED_FILE, &a);
    std::fs::remove_file(dir.path().join(SYNCED_RELAY_FILE)).unwrap();
    assert_eq!(Synced::load(&paths), Synced::Known(a));
}

/// Security review C1: settings once known keep tightening after the log names a version
/// this machine cannot read: the deny classes of open sessions and the screen-off domains
/// stay, from either file.
#[test]
fn unreadable_settings_keep_what_was_known() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::paths::paths_in(dir.path());
    let mut known = SyncedSettings::new(2);
    known.policy.deny = vec![ActionClass::Eval];
    known.recording.screen_off_domains = vec!["bank.example".into()];
    let unreadable = SyncedFile::Unreadable {
        version: 3,
        last: Some(known.clone()),
    };
    std::fs::write(
        synced_path(&paths),
        serde_json::to_vec(&unreadable).unwrap(),
    )
    .unwrap();
    // The relay file of another account is unreadable with nothing known.
    std::fs::write(
        synced_relay_path(&paths),
        br#"{"state":"unreadable","version":1}"#,
    )
    .unwrap();
    let synced = Synced::load(&paths);
    assert!(synced.is_unreadable());
    let rules = tighten(&Rules::default(), &synced_rules(&synced));
    assert!(rules.unreadable);
    assert_eq!(rules.deny, vec![ActionClass::Eval]);
    let open = tighten_open(
        &SessionPolicy {
            allow: vec![ActionClass::Eval],
            ..SessionPolicy::default()
        },
        &rules,
    );
    assert!(open.allow.is_empty());
    assert!(open.deny.contains(&ActionClass::Eval));
    let rec = tighten_recording(&RecordingConfig::default(), &synced);
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    // Marking known settings unreadable keeps them as `last`.
    assert_eq!(
        Synced::Known(known.clone()).unreadable(),
        Synced::Unreadable { last: Some(known) }
    );
}

/// Security review I1: a `config.toml` broken while the daemon runs keeps the last
/// `[policy]` that read, and newer synced settings still tighten it. I2: a file whose
/// change keeps its length is noticed (the stamp is the content).
#[test]
fn a_broken_config_keeps_the_last_policy_and_new_settings_still_tighten() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::paths::paths_in(dir.path());
    std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
    std::fs::write(&paths.config, "[policy]\ndeny = [\"eval\"]\n").unwrap();
    let mut r = RulesReader::default();
    let base = RecordingConfig::default();
    let (rules, _) = r.read(&paths, None, &base, false, false).unwrap();
    assert_eq!(rules.deny, vec![ActionClass::Eval]);
    assert!(!rules.unreadable);
    assert!(
        r.read(&paths, None, &base, false, false).is_none(),
        "nothing changed"
    );
    std::fs::write(&paths.config, "[policy\n").unwrap();
    let mut s = SyncedSettings::new(1);
    s.policy.forbid_clipboard = true;
    s.recording.screen_off_domains = vec!["bank.example".into()];
    std::fs::write(
        synced_path(&paths),
        serde_json::to_vec(&SyncedFile::Known {
            settings: s,
            hash: None,
            behind: None,
        })
        .unwrap(),
    )
    .unwrap();
    let (rules, rec) = r.read(&paths, None, &base, false, false).unwrap();
    assert_eq!(rules.deny, vec![ActionClass::Eval]);
    assert!(rules.forbid_clipboard);
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    // Same length, other content: read again.
    std::fs::write(&paths.config, "[policx\n").unwrap();
    assert!(r.read(&paths, None, &base, false, false).is_some());
    // The synced file stops reading: what was known keeps tightening.
    std::fs::write(synced_path(&paths), b"{").unwrap();
    let (rules, rec) = r.read(&paths, None, &base, false, false).unwrap();
    assert!(rules.unreadable);
    assert!(rules.forbid_clipboard);
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    // Never read at all: no new session.
    let dir2 = tempfile::tempdir().unwrap();
    let paths2 = crate::paths::paths_in(dir2.path());
    std::fs::create_dir_all(paths2.config.parent().unwrap()).unwrap();
    std::fs::write(&paths2.config, "[policy\n").unwrap();
    let (rules, _) = RulesReader::default()
        .read(&paths2, None, &base, true, false)
        .unwrap();
    assert!(rules.unreadable);
}

#[test]
fn synced_never_skip_confirm_takes_only_asking_classes() {
    let mut s = SyncedSettings::new(1);
    s.policy.never_skip_confirm = vec![ActionClass::Eval];
    assert!(s.checked().is_err());
    let mut s = SyncedSettings::new(1);
    s.policy.never_skip_confirm = vec![ActionClass::Upload];
    assert!(s.checked().is_ok());
}

prop_compose! {
    fn settings()(r in rules(), age in proptest::option::of(1u32..400),
                  domains in proptest::sample::subsequence(
                      vec!["a.example".to_string(), "b.example".to_string()], 0..=2),
                  prof in proptest::option::of(proptest::sample::subsequence(
                      vec!["default".to_string(), "work".to_string()], 0..=2)),
                  rdeny in classes(), max in proptest::option::of(0u32..10))
        -> SyncedSettings {
        let mut s = SyncedSettings::new(1);
        s.policy = SyncPolicy {
            deny: r.deny,
            never_skip_confirm: r.never_skip_confirm,
            force_no_localhost: r.force_no_localhost,
            forbid_private_network: r.forbid_private_network,
            forbid_clipboard: r.forbid_clipboard,
            require_allow_domain: r.require_allow_domain,
        };
        s.recording = SyncRecording {
            max_age_days: age,
            screen_off_domains: domains,
            forbid_record_extras: r.forbid_record_extras,
        };
        s.relays.insert("r1".into(), SyncCaps { profiles: prof, deny: rdeny, max_sessions: max });
        s
    }
}

/// `b` allows nothing `a` does not (field by field, caps of relay r1 included).
fn settings_no_wider(m: &SyncedSettings, a: &SyncedSettings) -> bool {
    let ra = synced_rules(&Synced::Known(a.clone()));
    let rm = synced_rules(&Synced::Known(m.clone()));
    let age = match (m.recording.max_age_days, a.recording.max_age_days) {
        (_, None) => true,
        (Some(x), Some(y)) => x <= y,
        (None, Some(_)) => false,
    };
    let (cm, ca) = (&m.relays["r1"], &a.relays["r1"]);
    let profiles = match (&cm.profiles, &ca.profiles) {
        (_, None) => true,
        (Some(x), Some(y)) => x.iter().all(|p| y.contains(p)),
        (None, Some(_)) => false,
    };
    let max = match (cm.max_sessions, ca.max_sessions) {
        (_, None) => true,
        (Some(x), Some(y)) => x <= y,
        (None, Some(_)) => false,
    };
    rm.at_least_as_strict_as(&ra)
        && age
        && a.recording
            .screen_off_domains
            .iter()
            .all(|d| m.recording.screen_off_domains.contains(d))
        && profiles
        && max
        && ca.deny.iter().all(|d| cm.deny.contains(d))
}

proptest! {
    /// The two synced files merged are never wider than either (security review, minor).
    #[test]
    fn merged_settings_are_never_wider_than_either(a in settings(), b in settings()) {
        let m = merge_settings(a.clone(), b.clone());
        prop_assert!(settings_no_wider(&m, &a));
        prop_assert!(settings_no_wider(&m, &b));
    }

    /// The recording settings in force are never wider than the local ones or the synced.
    #[test]
    fn tightened_recording_is_never_wider(age in 1u32..400, s in settings(),
                                          unreadable in any::<bool>()) {
        let local = RecordingConfig {
            max_age_days: age,
            screen_off_domains: vec!["c.example".into()],
            ..RecordingConfig::default()
        };
        let synced = if unreadable { Synced::Known(s.clone()).unreadable() } else { Synced::Known(s.clone()) };
        let out = tighten_recording(&local, &synced);
        prop_assert!(out.max_age_days <= age);
        if let Some(d) = s.recording.max_age_days { prop_assert!(out.max_age_days <= d); }
        prop_assert!(out.screen_off_domains.contains(&"c.example".to_string()));
        for d in &s.recording.screen_off_domains {
            prop_assert!(out.screen_off_domains.contains(d));
        }
        prop_assert_eq!(out.max_total_gb, local.max_total_gb);
    }
}

/// Security review I-1: the device file breaking while the relay file reads keeps what the
/// device file said (deny, screen-off domains), not only the relay's.
#[test]
fn one_file_breaking_keeps_what_it_said_beside_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::paths::paths_in(dir.path());
    let known = |s: &SyncedSettings| {
        serde_json::to_vec(&SyncedFile::Known {
            settings: s.clone(),
            hash: None,
            behind: None,
        })
        .unwrap()
    };
    let mut d = SyncedSettings::new(1);
    d.policy.deny = vec![ActionClass::Eval];
    d.recording.screen_off_domains = vec!["bank.example".into()];
    d.recording.max_age_days = Some(5);
    let mut r = SyncedSettings::new(1);
    r.policy.forbid_clipboard = true;
    std::fs::write(synced_path(&paths), known(&d)).unwrap();
    std::fs::write(synced_relay_path(&paths), known(&r)).unwrap();
    let mut reader = RulesReader::default();
    let base = RecordingConfig::default();
    reader.read(&paths, None, &base, true, false).unwrap();
    std::fs::write(synced_path(&paths), b"{").unwrap();
    let (rules, rec) = reader.read(&paths, None, &base, false, false).unwrap();
    assert!(rules.unreadable);
    assert_eq!(rules.deny, vec![ActionClass::Eval]);
    assert!(rules.forbid_clipboard);
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    assert_eq!(rec.max_age_days, 5);
    // The relay file breaking instead: new local sessions go on; both still tighten.
    std::fs::write(synced_path(&paths), known(&d)).unwrap();
    std::fs::write(synced_relay_path(&paths), b"{").unwrap();
    let (rules, _) = reader.read(&paths, None, &base, false, false).unwrap();
    assert!(!rules.unreadable);
    assert!(rules.forbid_clipboard);
    assert_eq!(rules.deny, vec![ActionClass::Eval]);
}

#[test]
fn open_sessions_without_a_domain_reach_no_site_once_one_is_required() {
    let r = Rules {
        require_allow_domain: true,
        ..Rules::default()
    };
    let open = tighten_open(&SessionPolicy::default(), &r);
    assert_eq!(open.allow_domains, vec![NO_SITE.to_string()]);
    let with = SessionPolicy {
        allow_domains: vec!["a.example".into()],
        ..SessionPolicy::default()
    };
    assert_eq!(tighten_open(&with, &r).allow_domains, with.allow_domains);
}

/// Review m-1: a loosening of the synced recording settings waits while sessions are open.
#[test]
fn synced_recording_loosens_only_when_no_session_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::paths::paths_in(dir.path());
    let write = |s: &SyncedSettings| {
        std::fs::write(
            synced_path(&paths),
            serde_json::to_vec(&SyncedFile::Known {
                settings: s.clone(),
                hash: None,
                behind: None,
            })
            .unwrap(),
        )
        .unwrap()
    };
    let mut strict = SyncedSettings::new(1);
    strict.recording.screen_off_domains = vec!["bank.example".into()];
    write(&strict);
    let mut r = RulesReader::default();
    let base = RecordingConfig::default();
    let (_, rec) = r.read(&paths, None, &base, true, true).unwrap();
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    write(&SyncedSettings::new(2));
    let (_, rec) = r.read(&paths, None, &base, false, true).unwrap();
    assert!(rec.screen_off_domains.contains(&"bank.example".to_string()));
    assert!(r.loosening_waits);
    let (_, rec) = r.read(&paths, None, &base, true, false).unwrap();
    assert!(rec.screen_off_domains.is_empty());
    assert!(!r.loosening_waits);
}
