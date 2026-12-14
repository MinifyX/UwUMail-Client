//! Port of apps/desktop/src/lib/settingsSync.test.ts.

use super::*;

fn base() -> SyncedSettings {
    SyncedSettings {
        theme: "system".into(),
        tone: "playful".into(),
        language: "system".into(),
        conversations: true,
        remote_images: "ask".into(),
        mail_appearance: "auto".into(),
        dark_images: true,
        sender_pictures: true,
        undo_send_seconds: 10,
        link_confirm: true,
        assist_currency: "EUR".into(),
        assist_refine_events: false,
        detect_events: true,
        nyu_animations: "on".into(),
        trusted_senders: vec![],
        sender_appearance: BTreeMap::new(),
        link_domains: vec![],
        unified_hidden: vec![],
        unified_folders: vec![],
        accounts_order: vec![],
        favorite_folders: vec![],
        hidden_folders: vec![],
        attachment_reminder: true,
        templates: BTreeMap::new(),
        notify_muted: vec![],
        quiet_hours: QuietHours {
            enabled: false,
            from: "22:00".into(),
            to: "07:00".into(),
            days: vec![0, 1, 2, 3, 4, 5, 6],
        },
        snoozes: BTreeMap::new(),
    }
}

/// The synced fields of state/settings.ts `DEFAULT_SETTINGS`.
fn default_settings() -> SyncedSettings {
    SyncedSettings::default()
}

#[test]
fn defaults_are_those_of_the_app_and_all_follow_the_account() {
    assert_eq!(default_settings(), base());
    let values = settings_to_values(&default_settings());
    assert!(values.iter().all(|(key, value)| is_syncable(key, value)), "{values:?}");
}

#[test]
fn changes_lay_over_the_settings() {
    let changes = apply_to_settings(&base(), &map(json!({ "theme": "dark", "undoSendSeconds": 30 })));
    let after = base().with_changes(&changes);
    assert_eq!(after, SyncedSettings { theme: "dark".into(), undo_send_seconds: 30, ..base() });
    assert_eq!(base().with_changes(&SyncedSettingsChanges::default()), base());
}

fn signature() -> Value {
    json!({ "email": "mini@uwumail.test", "name": "Kurz", "html": "<p>Mini</p>", "forNew": true, "forReplies": false })
}

/// A JSON object literal as a map.
fn map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

/// `value` with `changes` spread over it, like `{ ...value, ...changes }`.
fn with(value: &Value, changes: Value) -> Value {
    let mut out = value.as_object().cloned().unwrap();
    out.extend(map(changes));
    Value::Object(out)
}

/// Every key of `expected` is in `actual` with the same value (`toMatchObject`).
fn assert_contains(actual: &SettingsValues, expected: Value) {
    for (key, value) in map(expected) {
        assert_eq!(actual.get(&key), Some(&value), "key {key}");
    }
}

fn folder(account: &str, folder: &str) -> FolderRef {
    FolderRef { account: account.into(), folder: folder.into() }
}

// describe("keys the server takes")

#[test]
fn knows_every_choice_and_its_values() {
    assert!(is_syncable("theme", &json!("dark")));
    assert!(!is_syncable("theme", &json!("sepia")));
    assert!(!is_syncable("conversations", &json!("on")));
    assert!(is_syncable("undoSendSeconds", &json!(20)));
    assert!(!is_syncable("undoSendSeconds", &json!(15)));
    assert!(is_syncable("linkConfirm", &json!(false)));
    assert!(!is_syncable("darkImages", &json!("yes")));
    assert!(!is_syncable("listDensity", &json!("compact")));
    assert!(is_syncable("assist.refineEvents", &json!(true)));
    assert!(!is_syncable("assist.refineEvents", &json!("on")));
    assert!(is_syncable("nyu.animations", &json!("reduced")));
    assert!(!is_syncable("nyu.animations", &json!("wild")));
    assert!(!is_syncable("assistRefineEvents", &json!(true)));
}

#[test]
fn takes_names_every_object_inherits_for_nothing() {
    // What the server sends is parsed JSON: "__proto__" arrives as a key of its own.
    let values: SettingsValues = serde_json::from_str(
        r#"{"__proto__":{"theme":"dark"},"constructor":"x","toString":true,"hasOwnProperty":1,"theme":"light"}"#,
    )
    .unwrap();
    assert_eq!(syncable_values(&values), map(json!({ "theme": "light" })));
    assert!(!is_syncable("constructor", &json!("x")));
    assert_eq!(
        apply_to_settings(&base(), &values),
        SyncedSettingsChanges { theme: Some("light".into()), ..Default::default() }
    );
}

#[test]
fn checks_list_entries_like_the_server() {
    assert!(is_syncable("trustedSenders:@shop.example", &json!(true)));
    assert!(is_syncable("trustedSenders:news@shop.example", &json!(true)));
    // Domains of mail addresses need a dot; upper case and false are refused.
    assert!(!is_syncable("trustedSenders:@localhost", &json!(true)));
    assert!(!is_syncable("trustedSenders:News@shop.example", &json!(true)));
    assert!(!is_syncable("trustedSenders:@shop.example", &json!(false)));
    assert!(is_syncable("trustedSenders:@bücher.example", &json!(true)));
    assert!(is_syncable("senderAppearance:news@shop.example", &json!("dark")));
    assert!(!is_syncable("senderAppearance:@shop.example", &json!("dark")));
    assert!(!is_syncable("senderAppearance:news@shop.example", &json!("auto")));
    // Link hosts may be dotless, but only ASCII.
    assert!(is_syncable("linkDomains:intranet", &json!(true)));
    assert!(is_syncable("linkDomains:xn--bcher-kva.example", &json!(true)));
    assert!(!is_syncable("linkDomains:bücher.example", &json!(true)));
    assert!(!is_syncable("colour", &json!("pink")));
}

#[test]
fn wants_signatures_whole_and_in_their_shape() {
    let signature = signature();
    assert!(is_syncable("signature:abc-1_x", &signature));
    assert!(is_syncable("signature:abc", &with(&signature, json!({ "email": "" }))));
    assert!(!is_syncable("signature:a/b", &signature));
    assert!(!is_syncable("signature:abc", &with(&signature, json!({ "extra": 1 }))));
    assert!(!is_syncable("signature:abc", &with(&signature, json!({ "email": "nobody" }))));
    assert!(!is_syncable("signature:abc", &with(&signature, json!({ "name": "x".repeat(101) }))));
    let mut missing = signature.clone();
    missing.as_object_mut().unwrap().remove("forReplies");
    assert!(!is_syncable("signature:abc", &missing));
    assert!(!is_syncable("signature:abc", &with(&signature, json!({ "html": "x".repeat(MAX_VALUE_BYTES) }))));
}

#[test]
fn drops_what_it_doesnt_know_from_the_servers_copy() {
    assert_eq!(
        syncable_values(&map(json!({ "theme": "dark", "future": 1, "trustedSenders:@x": true }))),
        map(json!({ "theme": "dark" }))
    );
}

// describe("settings as keys")

#[test]
fn writes_choices_as_keys_and_lists_as_one_key_per_entry() {
    let values = settings_to_values(&SyncedSettings {
        theme: "dark".into(),
        trusted_senders: vec!["@shop.example".into(), "@localhost".into()],
        sender_appearance: BTreeMap::from([("news@shop.example".into(), "light".into())]),
        link_domains: vec!["uwumail.test".into()],
        ..base()
    });
    assert_contains(
        &values,
        json!({
            "theme": "dark",
            "undoSendSeconds": 10,
            "trustedSenders:@shop.example": true,
            "senderAppearance:news@shop.example": "light",
            "linkDomains:uwumail.test": true,
        }),
    );
    // Nothing the server would refuse, so one odd entry never fails a whole write.
    assert!(!values.contains_key("trustedSenders:@localhost"));
}

#[test]
fn covers_every_synced_field_of_the_defaults() {
    let mut keys: Vec<String> = settings_to_values(&default_settings()).keys().cloned().collect();
    keys.sort();
    let mut expected = vec![
        "assist.currency",
        "assist.refineEvents",
        "compose.attachmentReminder",
        "conversations",
        "darkImages",
        "language",
        "linkConfirm",
        "mail.detectEvents",
        "mailAppearance",
        "nyu.animations",
        "remoteImages",
        "senderPictures",
        "theme",
        "tone",
        "undoSendSeconds",
    ];
    expected.sort();
    assert_eq!(keys, expected);
}

#[test]
fn applies_a_patch_and_returns_only_what_changed() {
    let current = SyncedSettings {
        trusted_senders: vec!["@a.example".into(), "@localhost".into()],
        sender_appearance: BTreeMap::from([("x@a.example".into(), "dark".into())]),
        ..base()
    };
    let changed = apply_to_settings(
        &current,
        &map(json!({
            "theme": "dark",
            "tone": "playful",
            "trustedSenders:@b.example": true,
            "trustedSenders:@a.example": null,
            "senderAppearance:x@a.example": null,
            "linkDomains:uwumail.test": true,
            "signature:abc": signature(),
            "language": null,
            "colour": "pink",
        })),
    );
    assert_eq!(
        changed,
        SyncedSettingsChanges {
            theme: Some("dark".into()),
            // The entry the server never saw stays.
            trusted_senders: Some(vec!["@localhost".into(), "@b.example".into()]),
            sender_appearance: Some(BTreeMap::new()),
            link_domains: Some(vec!["uwumail.test".into()]),
            ..Default::default()
        }
    );
}

#[test]
fn maps_a_choice_with_a_key_of_its_own_onto_its_setting() {
    assert_contains(
        &settings_to_values(&SyncedSettings { assist_refine_events: true, ..base() }),
        json!({ "assist.refineEvents": true }),
    );
    assert_eq!(
        apply_to_settings(&base(), &map(json!({ "assist.refineEvents": true }))),
        SyncedSettingsChanges { assist_refine_events: Some(true), ..Default::default() }
    );
    assert_eq!(apply_to_settings(&base(), &map(json!({ "assist.refineEvents": false }))), Default::default());
    assert_eq!(
        apply_to_settings(&base(), &map(json!({ "nyu.animations": "off" }))),
        SyncedSettingsChanges { nyu_animations: Some("off".into()), ..Default::default() }
    );
    assert_contains(
        &settings_to_values(&SyncedSettings { nyu_animations: "reduced".into(), ..base() }),
        json!({ "nyu.animations": "reduced" }),
    );
}

#[test]
fn keeps_finding_dates_in_mail_under_its_namespaced_key() {
    assert!(is_syncable("mail.detectEvents", &json!(false)));
    assert!(!is_syncable("mail.detectEvents", &json!("off")));
    assert!(!is_syncable("detectEvents", &json!(false)));
    assert_eq!(
        settings_to_values(&SyncedSettings { detect_events: false, ..base() }).get("mail.detectEvents"),
        Some(&json!(false))
    );
    assert!(!settings_to_values(&base()).contains_key("detectEvents"));
    assert_eq!(
        apply_to_settings(&base(), &map(json!({ "mail.detectEvents": false }))),
        SyncedSettingsChanges { detect_events: Some(false), ..Default::default() }
    );
    assert_eq!(apply_to_settings(&base(), &map(json!({ "detectEvents": false }))), Default::default());
}

#[test]
fn syncs_the_attachment_reminder_under_the_composers_namespace() {
    assert_eq!(settings_to_values(&base()).get("compose.attachmentReminder"), Some(&json!(true)));
    assert!(!is_syncable("compose.attachmentReminder", &json!("yes")));
    assert_eq!(
        apply_to_settings(&base(), &map(json!({ "compose.attachmentReminder": false }))),
        SyncedSettingsChanges { attachment_reminder: Some(false), ..Default::default() }
    );
}

#[test]
fn syncs_templates_one_key_each_and_checks_their_shape() {
    let template = MailTemplate { name: "Thanks".into(), subject: String::new(), html: "<p>Hi {firstName}</p>".into() };
    let value = json!({ "name": "Thanks", "subject": "", "html": "<p>Hi {firstName}</p>" });
    assert_contains(
        &settings_to_values(&SyncedSettings {
            templates: BTreeMap::from([("aB3_-xYz0123456Q".into(), template.clone())]),
            ..base()
        }),
        json!({ "template:aB3_-xYz0123456Q": value }),
    );
    assert!(is_syncable("template:abc", &value));
    assert!(!is_syncable("template:a/b", &value));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "name": "" }))));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "name": "x".repeat(101) }))));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "subject": "a\nb" }))));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "subject": "s".repeat(999) }))));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "extra": 1 }))));
    assert!(!is_syncable("template:abc", &with(&value, json!({ "html": "x".repeat(MAX_VALUE_BYTES) }))));
    let current = SyncedSettings {
        templates: BTreeMap::from([("old".into(), template.clone()), ("keep".into(), template.clone())]),
        ..base()
    };
    assert_eq!(
        apply_to_settings(&current, &map(json!({ "template:old": null, "template:new": value }))),
        SyncedSettingsChanges {
            templates: Some(BTreeMap::from([("keep".into(), template.clone()), ("new".into(), template)])),
            ..Default::default()
        }
    );
}

#[test]
fn diffs_into_a_patch_with_null_for_removals() {
    assert_eq!(
        diff_values(
            &map(json!({ "theme": "dark", "linkDomains:a": true })),
            &map(json!({ "theme": "light", "linkDomains:b": true }))
        ),
        map(json!({ "theme": "light", "linkDomains:b": true, "linkDomains:a": null }))
    );
    assert_eq!(
        diff_values(&map(json!({ "signature:a": signature() })), &map(json!({ "signature:a": signature() }))),
        Map::new()
    );
}

// describe("merging with the server")

#[test]
fn unites_lists_on_the_first_merge_and_lets_the_servers_choices_win() {
    let result = merge_with_server(MergeInput {
        server: &map(json!({ "theme": "dark", "trustedSenders:@server.example": true })),
        local: &map(json!({ "theme": "light", "tone": "neutral", "trustedSenders:@local.example": true })),
        pending: &Map::new(),
        first_sync: true,
        keep: None,
    });
    assert_eq!(result.apply, map(json!({ "theme": "dark", "trustedSenders:@server.example": true })));
    // The server had no tone yet, so it gets this device's.
    assert_eq!(result.pending, map(json!({ "tone": "neutral", "trustedSenders:@local.example": true })));
}

#[test]
fn later_takes_removals_from_other_devices() {
    let result = merge_with_server(MergeInput {
        server: &map(json!({ "theme": "dark" })),
        local: &map(json!({ "theme": "dark", "linkDomains:gone.example": true })),
        pending: &Map::new(),
        first_sync: false,
        keep: None,
    });
    assert_eq!(result.apply, map(json!({ "linkDomains:gone.example": null })));
    assert_eq!(result.pending, Map::new());
}

#[test]
fn keeps_changes_made_here_that_havent_gone_out() {
    let result = merge_with_server(MergeInput {
        server: &map(json!({ "theme": "dark", "trustedSenders:@a.example": true })),
        local: &map(json!({ "theme": "light", "linkDomains:new.example": true })),
        pending: &map(json!({ "theme": "light", "trustedSenders:@a.example": null, "linkDomains:new.example": true })),
        first_sync: false,
        keep: None,
    });
    assert_eq!(result.apply, Map::new());
    assert_eq!(
        result.pending,
        map(json!({ "theme": "light", "trustedSenders:@a.example": null, "linkDomains:new.example": true }))
    );
}

#[test]
fn drops_pending_changes_the_server_already_has() {
    let result = merge_with_server(MergeInput {
        server: &map(json!({ "theme": "light" })),
        local: &map(json!({ "theme": "light" })),
        pending: &map(json!({ "theme": "light", "linkDomains:x.example": null })),
        first_sync: false,
        keep: None,
    });
    assert_eq!(result.pending, Map::new());
}

#[test]
fn leaves_kept_keys_alone_on_both_sides() {
    let keep = HashSet::from(["signature:big".to_string(), "trustedSenders:@refused.example".to_string()]);
    let result = merge_with_server(MergeInput {
        server: &map(json!({ "signature:big": signature() })),
        local: &map(json!({ "trustedSenders:@refused.example": true })),
        pending: &Map::new(),
        first_sync: false,
        keep: Some(&keep),
    });
    assert_eq!(result, MergeResult::default());
}

// describe("arrangement of mailboxes and folders")

fn inbox() -> FolderRef {
    folder("mini@uwumail.test", "INBOX")
}

fn projects() -> FolderRef {
    folder("mini@uwumail.test", "Projekte/Ünïcode")
}

#[test]
fn names_folders_by_the_start_of_a_sha256_of_address_and_path() {
    assert_eq!(folder_ref_id(&inbox()), "312f4066a41e0e45");
    assert_eq!(folder_ref_id(&projects()), "256ba3c7a0ede822");
    // Longer than one block of the hash.
    assert_eq!(folder_ref_id(&folder("mini@uwumail.test", &"Archiv/".repeat(20))), "6c14943694dd13fa");
}

#[test]
fn takes_the_keys_in_the_servers_shape() {
    let inbox = to_json(&inbox());
    assert!(is_syncable("unified.hidden:mini@uwumail.test", &json!(true)));
    assert!(!is_syncable("unified.hidden:mini@uwumail.test", &json!(false)));
    assert!(is_syncable("unified.folders:312f4066a41e0e45", &inbox));
    assert!(!is_syncable("folders.favorite:312f4066a41e0e45", &json!({ "account": "x", "folder": "" })));
    assert!(!is_syncable("folders.hidden:312f4066a41e0e45", &json!({ "account": "x", "folder": "a\u{0007}b" })));
    assert!(!is_syncable("folders.hidden:bad id!", &inbox));
    assert!(is_syncable("accounts.order", &json!(["a@uwumail.test", "b@uwumail.test"])));
    assert!(!is_syncable("accounts.order", &json!(["a@uwumail.test", "a@uwumail.test"])));
    assert!(!is_syncable("accounts.order", &json!(["A@uwumail.test"])));
    let many: Vec<String> = (0..201).map(|i| format!("{i}@uwumail.test")).collect();
    assert!(!is_syncable("accounts.order", &json!(many)));
}

#[test]
fn writes_and_reads_them_back() {
    let settings = SyncedSettings {
        unified_hidden: vec!["work@uwumail.test".into()],
        unified_folders: vec![projects()],
        accounts_order: vec!["work@uwumail.test".into(), "mini@uwumail.test".into()],
        favorite_folders: vec![inbox()],
        hidden_folders: vec![projects()],
        ..base()
    };
    let values = settings_to_values(&settings);
    assert_contains(
        &values,
        json!({
            "unified.hidden:work@uwumail.test": true,
            "unified.folders:256ba3c7a0ede822": to_json(&projects()),
            "accounts.order": ["work@uwumail.test", "mini@uwumail.test"],
            "folders.favorite:312f4066a41e0e45": to_json(&inbox()),
            "folders.hidden:256ba3c7a0ede822": to_json(&projects()),
        }),
    );
    let changed = apply_to_settings(&base(), &values);
    assert_eq!(changed.unified_hidden, Some(settings.unified_hidden));
    assert_eq!(changed.unified_folders, Some(settings.unified_folders));
    assert_eq!(changed.accounts_order, Some(settings.accounts_order));
    assert_eq!(changed.favorite_folders, Some(settings.favorite_folders));
    assert_eq!(changed.hidden_folders, Some(settings.hidden_folders));
}

#[test]
fn goes_back_to_the_usual_order_when_the_order_is_gone() {
    let ordered = SyncedSettings { accounts_order: vec!["work@uwumail.test".into()], ..base() };
    assert_eq!(apply_to_settings(&ordered, &map(json!({ "accounts.order": null }))).accounts_order, Some(vec![]));
}

// describe("notifications and snooze")

fn quiet() -> QuietHours {
    QuietHours { enabled: true, from: "22:00".into(), to: "07:00".into(), days: vec![0, 6] }
}

fn snooze() -> SnoozeEntry {
    SnoozeEntry {
        account: "mini@uwumail.test".into(),
        message_id: "abc@uwumail.test".into(),
        folder: "INBOX".into(),
        until: "2026-10-21T07:00:00Z".into(),
    }
}

#[test]
fn takes_muted_mailboxes_quiet_hours_and_snoozes_in_their_shape_only() {
    let quiet = to_json(&quiet());
    let snooze = to_json(&snooze());
    assert!(is_syncable("notify.muted:mini@uwumail.test", &json!(true)));
    assert!(!is_syncable("notify.muted:Mini@uwumail.test", &json!(true)));
    assert!(!is_syncable("notify.muted:mini@uwumail.test", &json!(false)));
    assert!(is_syncable("notify.quietHours", &quiet));
    assert!(is_syncable("notify.quietHours", &with(&quiet, json!({ "enabled": false }))));
    assert!(!is_syncable("notify.quietHours", &with(&quiet, json!({ "from": "24:00" }))));
    assert!(!is_syncable("notify.quietHours", &with(&quiet, json!({ "to": "7:00" }))));
    assert!(!is_syncable("notify.quietHours", &with(&quiet, json!({ "days": [0, 0] }))));
    assert!(!is_syncable("notify.quietHours", &with(&quiet, json!({ "days": [7] }))));
    assert!(!is_syncable("notify.quietHours", &with(&quiet, json!({ "extra": 1 }))));
    assert!(is_syncable("snooze:Ab_-0123456789xy", &snooze));
    assert!(!is_syncable("snooze:a b", &snooze));
    let refused = |changes: Value| !is_syncable("snooze:a", &with(&snooze, changes));
    let taken = |changes: Value| is_syncable("snooze:a", &with(&snooze, changes));
    assert!(refused(json!({ "account": "Mini@uwumail.test" })));
    assert!(refused(json!({ "messageId": "<abc@uwumail.test>" })));
    assert!(refused(json!({ "messageId": "a b" })));
    assert!(refused(json!({ "messageId": "" })));
    assert!(refused(json!({ "messageId": "a".repeat(999) })));
    assert!(refused(json!({ "folder": "" })));
    assert!(refused(json!({ "folder": "a\nb" })));
    assert!(refused(json!({ "until": "2026-10-21T09:00:00+02:00" })));
    assert!(taken(json!({ "until": "2026-10-21T07:00:00.123Z" })));
    assert!(refused(json!({ "until": "2026-13-45T07:00:00Z" })));
    // Like the server: real days and times only, a leap second is fine.
    assert!(refused(json!({ "until": "2026-02-30T07:00:00Z" })));
    assert!(taken(json!({ "until": "2028-02-29T07:00:00Z" })));
    assert!(refused(json!({ "until": "2026-10-21T24:00:00Z" })));
    assert!(taken(json!({ "until": "2026-12-31T23:59:60Z" })));
    assert!(refused(json!({ "messageId": "a\u{0085}b" })));
    assert!(refused(json!({ "messageId": "a\u{3000}b" })));
    assert!(taken(json!({ "messageId": "a\u{feff}b" })));
    assert!(refused(json!({ "folder": "a\u{0090}b" })));
}

#[test]
fn writes_quiet_hours_only_while_they_are_on() {
    assert!(!settings_to_values(&base()).contains_key("notify.quietHours"));
    let values = settings_to_values(&SyncedSettings {
        notify_muted: vec!["mini@uwumail.test".into()],
        quiet_hours: quiet(),
        snoozes: BTreeMap::from([("s1".into(), snooze())]),
        ..base()
    });
    assert_contains(
        &values,
        json!({
            "notify.muted:mini@uwumail.test": true,
            "notify.quietHours": to_json(&quiet()),
            "snooze:s1": to_json(&snooze()),
        }),
    );
}

#[test]
fn applies_them_and_a_removed_key_switches_quiet_hours_off_but_keeps_the_times() {
    let current = SyncedSettings {
        notify_muted: vec!["a@uwumail.test".into()],
        quiet_hours: quiet(),
        snoozes: BTreeMap::from([("s1".into(), snooze())]),
        ..base()
    };
    let later = SnoozeEntry { until: "2026-10-22T07:00:00Z".into(), ..snooze() };
    assert_eq!(
        apply_to_settings(
            &current,
            &map(json!({
                "notify.muted:a@uwumail.test": null,
                "notify.muted:b@uwumail.test": true,
                "notify.quietHours": null,
                "snooze:s1": null,
                "snooze:s2": to_json(&later),
            }))
        ),
        SyncedSettingsChanges {
            notify_muted: Some(vec!["b@uwumail.test".into()]),
            quiet_hours: Some(QuietHours { enabled: false, ..quiet() }),
            snoozes: Some(BTreeMap::from([("s2".into(), later)])),
            ..Default::default()
        }
    );
    assert_eq!(
        apply_to_settings(&base(), &map(json!({ "notify.quietHours": to_json(&quiet()) }))),
        SyncedSettingsChanges { quiet_hours: Some(quiet()), ..Default::default() }
    );
    assert_eq!(apply_to_settings(&base(), &map(json!({ "notify.quietHours": null }))), Default::default());
}

#[test]
fn drops_a_snooze_another_device_finished() {
    let result = merge_with_server(MergeInput {
        server: &Map::new(),
        local: &map(json!({ "snooze:s1": to_json(&snooze()), "notify.quietHours": to_json(&quiet()) })),
        pending: &Map::new(),
        first_sync: false,
        keep: None,
    });
    assert_eq!(result.apply, map(json!({ "snooze:s1": null, "notify.quietHours": null })));
    assert_eq!(result.pending, Map::new());
}

// describe("entry ids")

#[test]
fn never_takes_proto_as_the_id_of_an_entry() {
    let template = json!({ "name": "Thanks", "subject": "", "html": "<p>Hi</p>" });
    let snooze = to_json(&snooze());
    let folder = to_json(&inbox());
    let lists = [
        ("template", &template),
        ("snooze", &snooze),
        ("signature", &signature()),
        ("unified.folders", &folder),
        ("folders.favorite", &folder),
        ("folders.hidden", &folder),
    ]
    .map(|(list, value)| (list, value.clone()));
    for (list, value) in lists {
        assert!(is_syncable(&format!("{list}:proto"), &value), "{list}");
        assert!(!is_syncable(&format!("{list}:__proto__"), &value), "{list}");
    }
    let changed =
        apply_to_settings(&base(), &map(json!({ "template:__proto__": template, "snooze:__proto__": snooze })));
    assert_eq!(changed.templates, None);
    assert_eq!(changed.snoozes, None);
    // The TypeScript also checks the object's prototype; a Rust map has none.
    let templates = apply_to_settings(&base(), &map(json!({ "template:a": template, "template:__proto__": template })))
        .templates
        .unwrap();
    assert_eq!(templates.keys().collect::<Vec<_>>(), ["a"]);
}
