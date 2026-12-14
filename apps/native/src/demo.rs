//! A demo store: two mailboxes with made-up mail on reserved domains, parsed by the core like
//! synced mail. Each HTML mail carries a script and a remote image, which must never run or load.

use uwumail_core::model::{AccountColor, AuthKind, FolderRole, MessageFlags, Protocol, Security, ServerSettings};
use uwumail_core::store::{AccountRecord, FolderInfo, Store};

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
    Ok(())
}
