//! One-time migration of Thunderbird Local Folders (mbox) into the encrypted vault.
//!
//! Thunderbird mbox files are a sequence of messages separated by `From - <date>`
//! lines. Each message carries `X-Mozilla-Status` / `X-Mozilla-Keys` headers that
//! hold read/flagged/replied state and keywords; we translate those into our index
//! columns and strip them from the stored raw.

use std::path::Path;

use crate::error::{Error, ErrorKind, Result};
use crate::store::VaultStore;

/// Thunderbird X-Mozilla-Status bits we care about.
const MOZ_READ: u32 = 0x0001;
const MOZ_REPLIED: u32 = 0x0002;
const MOZ_FLAGGED: u32 = 0x0004;
const MOZ_EXPUNGED: u32 = 0x0008;

/// One migrated message's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migrated {
    pub local_id: String,
    pub raw_block: u64,
    pub subject: String,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
}

fn is_from_separator(line: &[u8]) -> bool {
    line.starts_with(b"From - ")
}

/// Split an mbox file into raw messages (each a full RFC822 byte string, without
/// the `From - ` separator line). Escaped `>From ` lines are unescaped.
fn split_mbox(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    let mut in_message = false;
    let mut pos = 0;
    while pos < bytes.len() {
        let end = bytes[pos..].iter().position(|&b| b == b'\n').map(|i| pos + i + 1).unwrap_or(bytes.len());
        let line = &bytes[pos..end];
        if is_from_separator(line) {
            if in_message {
                messages.push(std::mem::take(&mut current));
            }
            in_message = true;
        } else if in_message {
            // Unescape Thunderbird's mbox `>From ` quoting.
            if line.starts_with(b">From ") {
                current.extend_from_slice(&line[1..]);
            } else {
                current.extend_from_slice(line);
            }
        }
        pos = end;
    }
    if in_message && !current.is_empty() {
        messages.push(current);
    }
    messages
}

/// Parse status/flags from the header block of a raw message.
fn mozilla_status(raw: &[u8]) -> (u32, String) {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|i| i + 2))
        .unwrap_or(raw.len());
    let head = &raw[..head_end];
    let text = String::from_utf8_lossy(head);
    let mut status = 0u32;
    let mut keys = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("X-Mozilla-Status:") {
            status = u32::from_str_radix(v.trim(), 16).unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("X-Mozilla-Keys:") {
            keys = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Status:") {
            // Some messages carry RFC 822 Status: "RO" = read+replied.
            let v = v.trim();
            if v.contains('R') {
                status |= MOZ_READ;
            }
            if v.contains('A') {
                status |= MOZ_REPLIED;
            }
        }
    }
    (status, keys)
}

/// Strip Thunderbird's internal headers from a raw message before storing it.
fn strip_mozilla_headers(raw: &[u8]) -> Vec<u8> {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|i| i + 2))
        .unwrap_or(raw.len());
    let head = &raw[..head_end];
    let body = &raw[head_end..];
    let text = String::from_utf8_lossy(head);
    let mut out = String::with_capacity(head.len());
    for line in text.split_inclusive('\n') {
        let l = line.trim_end_matches(['\r', '\n']);
        if l.starts_with("X-Mozilla-Status:")
            || l.starts_with("X-Mozilla-Status2:")
            || l.starts_with("X-Mozilla-Keys:")
            || l.starts_with("X-Account-Key:")
            || l.starts_with("X-UIDL:")
        {
            continue;
        }
        out.push_str(line);
    }
    let mut result = out.into_bytes();
    result.extend_from_slice(body);
    result
}

fn header_value(raw: &[u8], name: &str) -> String {
    let text = String::from_utf8_lossy(raw);
    let prefix = format!("{name}:");
    for line in text.lines() {
        if let Some(v) = line.strip_prefix(&prefix) {
            return v.trim().to_string();
        }
    }
    String::new()
}

fn date_to_unix(raw: &[u8]) -> i64 {
    // Minimal RFC 2822 date parse: use the mail-parser if available later; for the
    // index we accept a coarse parse (fallback 0). P1b will use mail_parser.
    let value = header_value(raw, "Date");
    if value.is_empty() {
        return 0;
    }
    // Try a few common formats via a tiny hand parser: RFC3339 and "dd Mon yyyy".
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&value) {
        return dt.timestamp();
    }
    for fmt in ["%a, %d %b %Y %H:%M:%S %z", "%d %b %Y %H:%M:%S %z"] {
        if let Ok(dt) = chrono::DateTime::parse_from_str(&value, fmt) {
            return dt.timestamp();
        }
    }
    0
}

/// Import one Thunderbird mbox file into `folder_name` in the vault.
pub fn import_mbox(store: &mut VaultStore, mbox_path: &Path, folder_name: &str) -> Result<Vec<Migrated>> {
    let bytes = std::fs::read(mbox_path)?;
    let messages = split_mbox(&bytes);
    let mut out = Vec::with_capacity(messages.len());

    // Ensure the folder row exists in the vault index (id = folder name for simplicity).
    let folder_id = folder_name.to_string();
    if let Err(e) = store.index_mut().execute(
        "INSERT OR IGNORE INTO folders(id,name,parent_id,path) VALUES(?1,?2,NULL,?3)",
        rusqlite::params![folder_id, folder_name, format!("/{}", folder_name)],
    ) {
        return Err(Error::new(ErrorKind::Crypto("index"), e.to_string()));
    }

    for raw in messages {
        let (status, _keys) = mozilla_status(&raw);
        if status & MOZ_EXPUNGED != 0 {
            continue; // deleted in Thunderbird; don't migrate
        }
        let clean = strip_mozilla_headers(&raw);
        let subject = header_value(&clean, "Subject");
        let sender = header_value(&clean, "From");
        let message_id = header_value(&clean, "Message-ID").trim_matches(['<', '>']).to_string();

        // Dedup by RFC Message-ID inside the vault index.
        if !message_id.is_empty() {
            let exists: bool = store
                .index()
                .query_row("SELECT 1 FROM messages WHERE message_id=?1 LIMIT 1", [&message_id], |_| Ok(true))
                .unwrap_or(false);
            if exists {
                continue;
            }
        }

        let raw_block = store.put_raw(&clean)?;
        let id = uuid::Uuid::new_v4().to_string();
        let seen = status & MOZ_READ != 0;
        let flagged = status & MOZ_FLAGGED != 0;
        let answered = status & MOZ_REPLIED != 0;
        let date = date_to_unix(&clean);
        let snippet = String::new(); // P1b extracts a real snippet via mail_parser
        let size = clean.len() as i64;

        store
            .index_mut()
            .execute(
                "INSERT INTO messages(id,folder_id,raw_block,subject,sender,recipients,snippet,date,seen,flagged,answered,message_id,size)
                 VALUES(?1,?2,?3,?4,?5,'',?6,?7,?8,?9,?10,?11,?12)",
                rusqlite::params![
                    id, folder_id, raw_block as i64, subject, sender, snippet, date,
                    seen as i32, flagged as i32, answered as i32, message_id, size
                ],
            )
            .map_err(|e| Error::new(ErrorKind::Crypto("index"), e.to_string()))?;

        out.push(Migrated { local_id: id, raw_block, subject, seen, flagged, answered });
    }
    store.save()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use tempfile::tempdir;
    use uumail_license::{self, Payload};

    fn vault(dir: &std::path::Path) -> VaultStore {
        let seed = [41u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        let public = signing.verifying_key().to_bytes();
        let payload = Payload {
            v: 1,
            id: "T".into(),
            customer: "C".into(),
            edition: "pro".into(),
            features: vec![uumail_license::FEATURE_LOCAL_VAULT.into()],
            issued_at: 1000,
            expires_at: 2000,
            machine: String::new(),
        };
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        VaultStore::create(&dir.join("vault"), b"pw", &license, &public, None, 1500).unwrap()
    }

    #[test]
    fn splits_and_imports_mbox_with_flags() {
        let dir = tempdir().unwrap();
        let mbox = dir.path().join("Inbox");
        std::fs::write(
            &mbox,
            b"From - Sat Jun 27 07:37:28 2026\nX-Mozilla-Status: 0001\nMessage-ID: <a@x>\nSubject: One\nFrom: A <a@x>\nDate: Sat, 27 Jun 2026 07:37:28 +0800\n\nbody1\n\nFrom - Sat Jun 27 08:00:00 2026\nX-Mozilla-Status: 0005\nMessage-ID: <b@x>\nSubject: Two\nFrom: B <b@x>\nDate: Sat, 27 Jun 2026 08:00:00 +0800\n\nbody2\n",
        )
        .unwrap();
        let mut store = vault(dir.path());
        let migrated = import_mbox(&mut store, &mbox, "Inbox").unwrap();
        assert_eq!(migrated.len(), 2);
        assert!(migrated[0].seen && !migrated[0].flagged);
        assert!(migrated[1].seen && migrated[1].flagged); // 0x0005 = read + flagged
        let raw = store.get_raw(migrated[0].raw_block).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("X-Mozilla-Status"));
        assert!(text.contains("body1"));
    }

    #[test]
    fn dedups_by_message_id() {
        let dir = tempdir().unwrap();
        let mbox = dir.path().join("Inbox");
        let msg = b"From - Sat Jun 27 07:37:28 2026\nX-Mozilla-Status: 0001\nMessage-ID: <dup@x>\nSubject: Dup\nFrom: A <a@x>\n\nbody\n";
        let mut data = Vec::new();
        data.extend_from_slice(msg);
        data.extend_from_slice(b"\n");
        data.extend_from_slice(msg);
        std::fs::write(&mbox, &data).unwrap();
        let mut store = vault(dir.path());
        assert_eq!(import_mbox(&mut store, &mbox, "Inbox").unwrap().len(), 1);
    }

    #[test]
    fn expunged_messages_skipped() {
        let dir = tempdir().unwrap();
        let mbox = dir.path().join("Trash");
        std::fs::write(
            &mbox,
            b"From - Sat Jun 27 07:37:28 2026\nX-Mozilla-Status: 0009\nMessage-ID: <gone@x>\nSubject: Gone\nFrom: A <a@x>\n\nbody\n",
        )
        .unwrap();
        let mut store = vault(dir.path());
        assert!(import_mbox(&mut store, &mbox, "Trash").unwrap().is_empty());
    }
}
