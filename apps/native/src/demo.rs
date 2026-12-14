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
                 Umlaute: äöüß, Emoji: 🐱.</p><p>Hast du am Freitag, 15. Januar 2027, um 15:00 Uhr Zeit \
                 für einen Kaffee im Café Lindenblatt?</p><p><a href=\"https://example.com/\">Ein Link</a></p>\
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
