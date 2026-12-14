//! A demo store: two mailboxes with made-up mail on reserved domains, parsed by the core like
//! synced mail. Each HTML mail carries a script and a remote image, which must never run or load.
//! Some mail comes as a conversation with a reply, some with attachments, a few carry labels, and
//! one imitates a bank's sender with a misleading link (for the phishing warning).
//!
//! The store keeps no raw messages, so the demo makes them again when the reader asks for one
//! (attachments): [`raw`] knows every demo mail by its Message-ID.
//!
//! Without the engine (see engine.rs) the composer saves, sends and schedules into this store too:
//! a draft lands in Drafts, a sent mail in Sent, a scheduled one in the outbox. Nothing leaves the
//! machine.

use uwumail_core::assist::Label;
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

/// The two demo mailboxes: id, name, address and colour.
const ACCOUNTS: [(&str, &str, &str, AccountColor); 2] = [
    ("demo", "Mini", "mini@example.com", AccountColor::Pink),
    ("work", "Arbeit", "mini@work.example", AccountColor::Sky),
];
/// How much mail the second inbox holds.
pub const WORK_MAILS: u32 = 40;

/// Labels of the demo with their keyword and colour: every fourth mail is an invoice, every
/// ninth from the family.
pub const LABELS: [(&str, &str, &str); 2] = [("rechnung", "Rechnung", "#f59e0b"), ("familie", "Familie", "#10b981")];

/// Seconds between two demo mails, newest first.
const SPACING: i64 = 7 * 60;

fn folder<'a>(path: &'a str, name: &'a str, role: Option<FolderRole>) -> FolderInfo<'a> {
    FolderInfo { path, name, role, delimiter: Some("/"), selectable: true, parent_ref: None }
}

/// Mail `i` of an account's inbox as it comes from its sender, and the reply to it (from the
/// account) when it is a conversation.
fn inbox_mail(account: &str, email: &str, i: u32) -> (String, Option<String>) {
    // The second inbox starts elsewhere in the lists, so the unified inbox does not show pairs.
    let k = i as usize + if account == "demo" { 0 } else { 3 };
    let (name, from) = SENDERS[k % SENDERS.len()];
    let subject = SUBJECTS[k % SUBJECTS.len()];
    let id = format!("{account}-{i}@example.com");
    if account == "demo" && i == 3 {
        return (phishing(email, &id), None);
    }
    let html = format!(
        "<html><body><h2>Hallo Mini,</h2><p>das ist Mail Nummer {i} von {name}. \
         Umlaute: äöüß, Emoji: 🐱.</p><p><a href=\"https://example.com/\">Ein Link</a></p>\
         <img src=\"https://example.com/pixel-{i}.png\" alt=\"Zählpixel\">\
         <script>document.body.innerHTML = 'script ran';</script>\
         <table border=1><tr><td>Tabelle</td><td>mit Zellen</td></tr></table></body></html>"
    );
    let head = format!(
        "From: \"{name}\" <{from}>\r\nTo: {email}\r\nSubject: {subject} (#{i})\r\nMessage-ID: <{id}>\r\nMIME-Version: 1.0\r\n"
    );
    let mail = if i.is_multiple_of(7) {
        format!(
            "{head}Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
             --b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n\
             --b\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"Notizen-{i}.txt\"\r\n\r\n\
             Notizen zu Mail {i}: Brot, Milch, Katzenfutter.\r\n\
             --b\r\nContent-Type: text/calendar; charset=utf-8\r\nContent-Disposition: attachment; filename=\"Termin.ics\"\r\n\r\n\
             BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n\
             --b--\r\n"
        )
    } else {
        format!("{head}Content-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n")
    };
    // Every tenth mail is a conversation: Mini answered.
    let reply = (i % 10 == 5).then(|| {
        format!(
            "From: \"Mini\" <{email}>\r\nTo: \"{name}\" <{from}>\r\nSubject: Re: {subject} (#{i})\r\n\
             Message-ID: <{account}-{i}-re@example.com>\r\nIn-Reply-To: <{id}>\r\nReferences: <{id}>\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
             Danke dir, passt so!\r\n\r\nLiebe Grüße\r\nMini\r\n"
        )
    });
    (mail, reply)
}

/// A sender that claims to be a bank, with a link whose text names the bank's site but leads elsewhere.
fn phishing(email: &str, id: &str) -> String {
    format!(
        "From: \"Sparkasse Service\" <service@sparkasse-sicherheit.example>\r\nTo: {email}\r\n\
         Subject: Ihr Konto wird gesperrt\r\nMessage-ID: <{id}>\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <p>Sehr geehrte Kundin, Ihr Online-Banking wird in 24 Stunden gesperrt.</p>\
         <p>Bitte bestätigen Sie Ihre Daten: <a href=\"https://sparkasse-sicherheit.example/login\">https://www.sparkasse.de/login</a></p>\r\n"
    )
}

/// The demo mail with this Message-ID (without angle brackets) as raw bytes, for the reader's
/// attachments. `None` for anything that isn't demo mail.
pub fn raw(header_id: &str) -> Option<Vec<u8>> {
    let local = header_id.strip_suffix("@example.com")?;
    let (local, reply) = match local.strip_suffix("-re") {
        Some(local) => (local, true),
        None => (local, false),
    };
    let (account, i) = local.rsplit_once('-')?;
    let i: u32 = i.parse().ok()?;
    let (_, _, email, _) = ACCOUNTS.iter().find(|(id, ..)| *id == account)?;
    let (mail, answer) = inbox_mail(account, email, i);
    if reply { answer.map(String::into_bytes) } else { Some(mail.into_bytes()) }
}

/// Seeds `count` mails into the first inbox (40 into the second), newest first from `now` (Unix
/// seconds) backwards, a few minutes apart.
pub fn seed(store: &Store, count: u32, now: i64) -> uwumail_core::Result<()> {
    let server = |host: &str| ServerSettings { host: host.into(), port: 993, security: Security::Tls };
    for (i, (keyword, name, color)) in LABELS.iter().enumerate() {
        let mut label = Label::named(&format!("label-{keyword}"), name, keyword);
        label.color = Some((*color).into());
        store.insert_assist_label(&label, i as i64)?;
    }
    for (id, name, email, color) in ACCOUNTS {
        let mails = if id == "demo" { count } else { WORK_MAILS };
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
        let inbox = store.upsert_folder(id, &folder("INBOX", "Posteingang", Some(FolderRole::Inbox)))?;
        store.upsert_folder(id, &folder("Drafts", "Entwürfe", Some(FolderRole::Drafts)))?;
        let sent = store.upsert_folder(id, &folder("Sent", "Gesendet", Some(FolderRole::Sent)))?;
        store.upsert_folder(id, &folder("Archive", "Archiv", Some(FolderRole::Archive)))?;
        store.upsert_folder(id, &folder("Junk", "Spam", Some(FolderRole::Junk)))?;
        store.upsert_folder(id, &folder("Trash", "Papierkorb", Some(FolderRole::Trash)))?;
        store.upsert_folder(id, &folder("Projekte", "Projekte", None))?;
        store.upsert_folder(id, &folder("Projekte/UwUMail", "UwUMail", None))?;
        let mut sent_uid = 0;
        for i in 0..mails {
            let (raw, reply) = inbox_mail(id, email, i);
            let parsed = uwumail_core::mime::parse(raw.as_bytes());
            let flags = MessageFlags { seen: i % 3 != 0, flagged: i % 11 == 0, ..Default::default() };
            let date = now - 5 * 60 - i64::from(i) * SPACING - if id == "demo" { 0 } else { SPACING / 2 };
            let Some(message) =
                store.insert_message(id, &inbox, i + 1, flags, raw.len() as u64, Some(date), &parsed)?
            else {
                continue;
            };
            for (keyword, every) in [("rechnung", 4), ("familie", 9)] {
                if i % every == 1 {
                    store.change_keyword(std::slice::from_ref(&message), keyword, true)?;
                }
            }
            if let Some(reply) = reply {
                sent_uid += 1;
                let parsed = uwumail_core::mime::parse(reply.as_bytes());
                let flags = MessageFlags { seen: true, ..Default::default() };
                store.insert_message(id, &sent, sent_uid, flags, reply.len() as u64, Some(date + 120), &parsed)?;
            }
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
