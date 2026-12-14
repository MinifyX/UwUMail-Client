//! A demo store: two mailboxes with made-up mail on reserved domains, parsed by the core like
//! synced mail. Each HTML mail carries a script and a remote image, which must never run or load.
//!
//! The composer saves, sends and schedules into this store too: a draft lands in Drafts, a sent
//! mail in Sent, a scheduled one in the outbox. Nothing leaves the machine. Real mailboxes will go
//! through `uwumail_core::Engine` (save_draft, send, send_later) once the app runs one.

use uwumail_core::model::{
    AccountColor, Address, AuthKind, FolderRole, MessageFlags, OutgoingMessage, Protocol, SavedDraft, Security,
    ServerSettings, Signature,
};
use uwumail_core::store::{AccountRecord, FolderInfo, Store};
use uwumail_core::{Error, mime, send_later, smtp};

const SENDERS: [(&str, &str); 8] = [
    ("Leni Lange", "leni@example.com"),
    ("Paketdienst", "versand@shop.example"),
    ("Jonas Berg", "jonas@example.org"),
    ("UwUMail Team", "team@uwumail.test"),
    ("Mira Sommer", "mira@example.net"),
    ("Newsletter", "news@letters.example"),
    ("Kalender", "kalender@example.com"),
    ("Tom Weber", "tom@example.org"),
];
const SUBJECTS: [&str; 6] = [
    "Treffen am Freitag?",
    "Dein Paket ist unterwegs",
    "Fotos vom Wochenende",
    "Rechnung Dezember",
    "Neue Funktionen in UwUMail",
    "Kurze Frage zum Projekt",
];

fn folder<'a>(path: &'a str, name: &'a str, role: FolderRole) -> FolderInfo<'a> {
    FolderInfo { path, name, role: Some(role), delimiter: Some("/"), selectable: true, parent_ref: None }
}

pub fn seed(store: &Store, count: u32) -> uwumail_core::Result<()> {
    let server = |host: &str| ServerSettings { host: host.into(), port: 993, security: Security::Tls };
    for (id, name, email, color, mails) in [
        ("demo", "Mini", "mini@example.com", AccountColor::Pink, count),
        ("work", "Arbeit", "mini@work.example", AccountColor::Sky, 40),
    ] {
        store.insert_account(&AccountRecord {
            id: id.into(),
            name: name.into(),
            email: email.into(),
            display_name: name.into(),
            color,
            auth: AuthKind::Password,
            username: email.into(),
            imap: server("imap.example.com"),
            smtp: server("smtp.example.com"),
            protocol: Protocol::Imap,
            jmap_url: None,
        })?;
        let inbox = store.upsert_folder(id, &folder("INBOX", "Posteingang", FolderRole::Inbox))?;
        store.upsert_folder(id, &folder("Drafts", "Entwürfe", FolderRole::Drafts))?;
        store.upsert_folder(id, &folder("Sent", "Gesendet", FolderRole::Sent))?;
        store.upsert_folder(id, &folder("Archive", "Archiv", FolderRole::Archive))?;
        for i in 0..mails {
            let (name, from) = SENDERS[i as usize % SENDERS.len()];
            let subject = SUBJECTS[i as usize % SUBJECTS.len()];
            let raw = format!(
                "From: \"{name}\" <{from}>\r\nTo: {email}\r\nSubject: {subject} (#{i})\r\nMessage-ID: <{id}-{i}@example.com>\r\n\
                 MIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
                 <html><body><h2>Hallo Mini,</h2><p>das ist Mail Nummer {i} von {name}. \
                 Umlaute: äöüß, Emoji: 🐱.</p><p><a href=\"https://example.com/\">Ein Link</a></p>\
                 <img src=\"https://example.com/pixel-{i}.png\" alt=\"Zählpixel\">\
                 <script>document.body.innerHTML = 'script ran';</script>\
                 <table border=1><tr><td>Tabelle</td><td>mit Zellen</td></tr></table></body></html>\r\n"
            );
            let parsed = uwumail_core::mime::parse(raw.as_bytes());
            let flags = MessageFlags { seen: i % 3 != 0, flagged: i % 11 == 0, ..Default::default() };
            // Newest first, a few minutes apart, from 12 Dec 2026 backwards.
            let date = 1_797_076_800 - i64::from(i) * 420;
            store.insert_message(id, &inbox, i + 1, flags, raw.len() as u64, Some(date), &parsed)?;
        }
    }
    for (id, name, html, for_new, for_replies) in [
        ("demo-full", "Ausführlich", "<p>Liebe Grüße<br><b>Mini</b><br>UwUMail · mini@example.com</p>", true, false),
        ("demo-short", "Kurz", "<p>LG Mini</p>", false, true),
    ] {
        let (id, name, html, email) = (id.into(), name.into(), html.into(), "mini@example.com".into());
        store.save_signature(&Signature { id, email, name, html, for_new, for_replies })?;
    }
    Ok(())
}

fn sender(store: &Store, account_id: &str) -> uwumail_core::Result<Address> {
    let account = store.account(account_id)?;
    Ok(Address { name: Some(account.display_name).filter(|n| !n.is_empty()), email: account.email })
}

/// The message as it would go out, and the folder it is filed in.
fn file(store: &Store, message: &OutgoingMessage, role: FolderRole, key: Option<&str>) -> uwumail_core::Result<String> {
    let from = sender(store, &message.account_id)?;
    let raw = smtp::build(&smtp::Mail {
        from: &from,
        to: &message.to,
        cc: &message.cc,
        bcc: &message.bcc,
        subject: &message.subject,
        text: &message.text,
        html: &message.html,
        threading: None,
        attachments: &message.attachments,
        message_id: key,
        draft: role == FolderRole::Drafts,
    })?
    .formatted();
    let folder = store
        .folder_by_role(&message.account_id, role)?
        .ok_or_else(|| Error::not_found("This mailbox has no such folder."))?;
    let flags = MessageFlags { seen: true, draft: role == FolderRole::Drafts, ..Default::default() };
    // A uid of its own per save: the time in milliseconds, which only a sync would ever reuse.
    let uid = (now_millis() % i64::from(u32::MAX)) as u32;
    store.insert_message(
        &message.account_id,
        &folder.id,
        uid,
        flags,
        raw.len() as u64,
        Some(mime::now()),
        &mime::parse(&raw),
    )?;
    Ok(folder.id)
}

/// Saves the composer's text into Drafts in place of the draft's earlier version.
pub fn save_draft(store: &Store, message: &OutgoingMessage) -> uwumail_core::Result<SavedDraft> {
    let key = match message.draft_key.as_deref() {
        Some(key) if smtp::is_draft_key(key) => key.to_string(),
        Some(_) => return Err(Error::invalid("This draft can't be saved.")),
        None => smtp::new_message_id(&sender(store, &message.account_id)?.email),
    };
    delete_draft(store, &message.account_id, &key)?;
    let folder = file(store, message, FolderRole::Drafts, Some(&key))?;
    let message_id = store.ids_by_header_id(&folder, &key)?.pop();
    Ok(SavedDraft { draft_key: key, saved_at: mime::iso8601(mime::now()), message_id })
}

/// Removes every saved version of a draft.
pub fn delete_draft(store: &Store, account_id: &str, key: &str) -> uwumail_core::Result<()> {
    if let Some(folder) = store.folder_by_role(account_id, FolderRole::Drafts)? {
        store.delete_messages(&store.ids_by_header_id(&folder.id, key)?)?;
    }
    Ok(())
}

/// "Sends": files the mail in Sent and removes its draft.
pub fn send(store: &Store, message: &OutgoingMessage) -> uwumail_core::Result<()> {
    file(store, message, FolderRole::Sent, None)?;
    if let Some(key) = &message.draft_key {
        delete_draft(store, &message.account_id, key)?;
    }
    Ok(())
}

/// Puts the mail in the outbox for `send_at` (Unix milliseconds) and removes its draft.
pub fn send_later(store: &Store, message: &OutgoingMessage, send_at: i64) -> uwumail_core::Result<()> {
    send_later::check_time(send_at, now_millis(), send_later::LOCAL_MAX_DELAY_SECS)?;
    let json = serde_json::to_string(message).map_err(|e| Error::internal(e.to_string()))?;
    store.insert_later_outbox(&uuid::Uuid::new_v4().to_string(), &message.account_id, &json, send_at, 0)?;
    if let Some(key) = &message.draft_key {
        delete_draft(store, &message.account_id, key)?;
    }
    Ok(())
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
