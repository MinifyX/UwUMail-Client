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
    if account == "demo" && i == 2 {
        return (newsletter(email, &id), None);
    }
    let html = format!(
        "<html><body><h2>Hallo Mini,</h2><p>das ist Mail Nummer {i} von {name}. \
         Umlaute: äöüß, Emoji: 🐱.</p><p>Hast du am Freitag, 15. Januar 2027, um 15:00 Uhr Zeit \
         für einen Kaffee im Café Lindenblatt?</p><p><a href=\"https://example.com/\">Ein Link</a></p>\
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

/// What the demo model summarizes every mail with: true of every demo mail, and marked as a demo.
pub const DEMO_SUMMARY: &str = "Eine Demo-Mail mit einem Gruß, einer Frage nach einem Kaffee, einem Link, einem Bild und \
einer kleinen Tabelle.\n\
- Gefragt wird, ob Freitag, der 15. Januar, um 15 Uhr passt\n\
- Das Skript in der Mail lief nicht\n\
- Das Bild aus dem Netz wurde nicht geladen";

/// The label the demo model proposes, and finds fitting once it exists.
pub const DEMO_LABEL: &str = "Verabredungen";

/// The demo model's answer to a request: the summary, or for the structured asks (spam check,
/// labels, dates) JSON in the asked shape that is true of every demo mail.
fn demo_answer(body: &serde_json::Value) -> String {
    use serde_json::json;
    let schema = &body["response_format"]["json_schema"];
    let properties = &schema["schema"]["properties"];
    if schema["name"] == "calendar_events" {
        return json!({ "events": [{
            "title": "Kaffee im Café Lindenblatt",
            "start": "2027-01-15T15:00:00",
            "end": "2027-01-15T16:00:00",
            "allDay": false,
            "location": "Café Lindenblatt",
            "confidence": 0.9,
            "quote": "am Freitag, 15. Januar 2027, um 15:00 Uhr",
        }] })
        .to_string();
    }
    if schema["name"] == "spam_check" {
        return json!({ "verdict": "legitimate", "confidence": 0.82,
                       "reasons": ["Eine persönliche Frage nach einem Treffen, ohne Druck und ohne Geldforderung."] })
        .to_string();
    }
    if properties.get("labels").is_some() || properties.get("newLabels").is_some() {
        let names: Vec<&str> = properties["labels"]["items"]["properties"]["name"]["enum"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| name.as_str())
            .collect();
        let labels: Vec<serde_json::Value> = names
            .iter()
            .map(|name| {
                if name.eq_ignore_ascii_case(DEMO_LABEL) {
                    json!({ "name": name, "fits": "yes", "reason": "Die Mail fragt nach einem Kaffee am 15. Januar." })
                } else {
                    json!({ "name": name, "fits": "no", "reason": "Darum geht es in dieser Mail nicht." })
                }
            })
            .collect();
        let new_labels = if names.iter().any(|name| name.eq_ignore_ascii_case(DEMO_LABEL)) {
            json!([])
        } else {
            json!([{ "name": DEMO_LABEL, "description": "Treffen und Verabredungen mit Freunden und Bekannten",
                     "color": "#7c3aed", "reason": "Die Mail fragt nach einem Treffen, und dafür gibt es noch kein Label." }])
        };
        return json!({ "labels": labels, "newLabels": new_labels }).to_string();
    }
    DEMO_SUMMARY.to_string()
}

/// A made-up model on this computer for the demo: an OpenAI-shaped `/v1/chat/completions` (streamed
/// or not) and `/v1/models`, answering with [`demo_answer`] word by word. On 127.0.0.1, so no mail
/// leaves the device and the core asks for no consent. Answers the port it listens on.
pub async fn model_server() -> std::io::Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = answer(socket).await;
            });
        }
    });
    Ok(port)
}

async fn answer(mut socket: tokio::net::TcpStream) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut request = Vec::new();
    let mut buf = [0u8; 8192];
    // The head, then as much body as Content-Length says.
    let head_end = loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        request.extend_from_slice(&buf[..n]);
        if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
        if request.len() > 1 << 20 {
            return Ok(());
        }
    };
    let head = String::from_utf8_lossy(&request[..head_end]).to_string();
    let length = head
        .lines()
        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(8 << 20);
    while request.len() < head_end + length {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&buf[..n]);
    }
    let body: serde_json::Value = serde_json::from_slice(&request[head_end..]).unwrap_or_default();
    let path = head.split_whitespace().nth(1).unwrap_or("");
    if path.ends_with("/models") {
        let json = serde_json::json!({ "object": "list", "data": [{ "id": "demo", "object": "model" }] });
        return reply(&mut socket, "application/json", &json.to_string()).await;
    }
    if !path.ends_with("/chat/completions") {
        return socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
    let usage = serde_json::json!({ "prompt_tokens": 420, "completion_tokens": 48 });
    let text = demo_answer(&body);
    if body["stream"] != true {
        let json = serde_json::json!({
            "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
            "usage": usage,
        });
        return reply(&mut socket, "application/json", &json.to_string()).await;
    }
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n")
        .await?;
    // Word by word, the space or line break that follows a word with it.
    for piece in text.split_inclusive([' ', '\n']) {
        let chunk = serde_json::json!({ "choices": [{ "index": 0, "delta": { "content": piece } }] });
        socket.write_all(format!("data: {chunk}\n\n").as_bytes()).await?;
        tokio::time::sleep(std::time::Duration::from_millis(45)).await;
    }
    let done = serde_json::json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }] });
    let usage = serde_json::json!({ "choices": [], "usage": usage });
    socket.write_all(format!("data: {done}\n\ndata: {usage}\n\ndata: [DONE]\n\n").as_bytes()).await?;
    socket.shutdown().await
}

async fn reply(socket: &mut tokio::net::TcpStream, kind: &str, body: &str) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await?;
    socket.shutdown().await
}
