//! A demo store: two mailboxes with made-up mail on reserved domains, parsed by the core like
//! synced mail. Each HTML mail carries a script and a remote image, which must never run or load.
//! Some mail comes as a conversation with a reply, some with attachments, a few carry labels, and
//! one imitates a bank's sender with a misleading link (for the phishing warning).
//!
//! The store keeps no raw messages, so the demo makes them again when the reader asks for one
//! (attachments): [`raw`] knows every demo mail by its Message-ID.

use uwumail_core::assist::Label;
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
    if account == "demo" && i == 2 {
        return (newsletter(email, &id), None);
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

/// A newsletter: a way to unsubscribe, an appointment and a deadline (the reader's extras).
fn newsletter(email: &str, id: &str) -> String {
    format!(
        "From: \"Gartenverein\" <news@verein.example>\r\nTo: {email}\r\n\
         Subject: Einladung zum Winterfest\r\nMessage-ID: <{id}>\r\nMIME-Version: 1.0\r\n\
         List-Unsubscribe: <https://verein.example/abmelden>, <mailto:abmelden@verein.example>\r\n\
         List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n\
         Hallo Mini,\r\n\r\nunser Winterfest ist am Samstag, 18.12.2027 um 19:30 Uhr im Vereinsheim.\r\n\r\n\
         Bitte meldet euch bis zum 16.12.2027 an.\r\n"
    )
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
    Ok(())
}
