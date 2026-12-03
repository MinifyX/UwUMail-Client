//! Import Thunderbird's Local Folders into UUMail's free local folders.
//!
//! Run it while the app is closed:
//!   cargo run -p uumail-core --offline --example import-thunderbird -- \
//!     --mbox-dir "$HOME/.thunderbird/<profile>/Mail/Local Folders" \
//!     --data-dir "$HOME/.local/share/app.uumail.desktop" [--dry-run]
//!
//! Each mbox becomes a folder under the device's own account; every message is
//! stored as one .eml (what the free local folders use) and indexed through the
//! normal store path, so search, threads, flags and the reader all work.

use std::collections::HashSet;
use std::path::PathBuf;

use uumail_core::local::LOCAL_ACCOUNT_ID;
use uumail_core::mime;
use uumail_core::model::{FolderRole, MessageFlags};
use uumail_core::store::{FolderInfo, Store};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("import-thunderbird: {msg}");
    std::process::exit(1);
}

const STRIPPED: &[&str] = &["x-mozilla-status:", "x-mozilla-status2:", "x-mozilla-keys:", "x-account-key:", "x-uidl:"];

fn header_end(raw: &[u8]) -> usize {
    raw.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|i| i + 2))
        .unwrap_or(raw.len())
}

fn trim_eol(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// Thunderbird's own headers out, every other byte untouched.
fn strip_internal_headers(raw: &[u8]) -> Vec<u8> {
    let end = header_end(raw);
    let mut out = Vec::with_capacity(raw.len());
    for line in raw[..end].split_inclusive(|&b| b == b'\n') {
        let trimmed = trim_eol(line);
        let lower: Vec<u8> = trimmed.iter().take(24).map(|b| b.to_ascii_lowercase()).collect();
        if STRIPPED.iter().any(|name| lower.starts_with(name.as_bytes())) {
            continue;
        }
        out.extend_from_slice(line);
    }
    out.extend_from_slice(&raw[end..]);
    out
}

/// Read/write bits from X-Mozilla-Status (0x0001 read, 0x0002 replied, 0x0004 flagged).
fn mozilla_status(raw: &[u8]) -> u32 {
    for line in raw[..header_end(raw)].split_inclusive(|&b| b == b'\n') {
        let trimmed = trim_eol(line);
        if trimmed.len() > 17 && trimmed[..17].eq_ignore_ascii_case(b"X-Mozilla-Status:") {
            let digits: Vec<u8> = trimmed[17..].iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
            return u32::from_str_radix(std::str::from_utf8(&digits).unwrap_or("0"), 16).unwrap_or(0);
        }
    }
    0
}

/// Split an mbox file into messages, dropping the `From - ` line and unescaping `>From `.
fn split_mbox(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    let mut inside = false;
    let mut pos = 0;
    while pos < bytes.len() {
        let end = bytes[pos..].iter().position(|&b| b == b'\n').map(|i| pos + i + 1).unwrap_or(bytes.len());
        let line = &bytes[pos..end];
        if line.starts_with(b"From - ") {
            if inside {
                messages.push(std::mem::take(&mut current));
            }
            inside = true;
        } else if inside {
            if line.starts_with(b">From ") {
                current.extend_from_slice(&line[1..]);
            } else {
                current.extend_from_slice(line);
            }
        }
        pos = end;
    }
    if inside && !current.is_empty() {
        messages.push(current);
    }
    messages
}

/// The UUMail folder a Thunderbird mbox file belongs to: its name and role.
fn folder_for(file_name: &str) -> (String, Option<FolderRole>) {
    match file_name {
        "Inbox" | "INBOX" => ("INBOX".into(), Some(FolderRole::Inbox)),
        "Sent" | "已发送" => ("Sent".into(), Some(FolderRole::Sent)),
        "Drafts" => ("Drafts".into(), Some(FolderRole::Drafts)),
        "Trash" => ("Trash".into(), Some(FolderRole::Trash)),
        other => (other.to_string(), None),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mbox_dir = PathBuf::from(arg(&args, "--mbox-dir").unwrap_or_else(|| fail("--mbox-dir is required")));
    let data_dir = PathBuf::from(arg(&args, "--data-dir").unwrap_or_else(|| fail("--data-dir is required")));
    let dry_run = args.iter().any(|a| a == "--dry-run");

    let mail_dir = data_dir.join("local-mail");
    let store = Store::open(&data_dir.join("uumail.db")).unwrap_or_else(|e| fail(e));
    if !dry_run {
        store.ensure_local_account().unwrap_or_else(|e| fail(e));
        std::fs::create_dir_all(&mail_dir).unwrap_or_else(|e| fail(e));
    }

    let entries = std::fs::read_dir(&mbox_dir).unwrap_or_else(|e| fail(format!("{}: {e}", mbox_dir.display())));
    let mut total = 0usize;
    let mut skipped = 0usize;
    let mut seen: HashSet<String> = HashSet::new();

    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".msf") || name.ends_with(".dat") || name.contains("filterlog") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|e| fail(e));
        let messages = split_mbox(&bytes);
        if messages.is_empty() {
            continue;
        }
        let (folder_name, role) = folder_for(&name);
        println!("{}: {} messages -> {}", name, messages.len(), folder_name);

        let folder_id = if dry_run {
            String::new()
        } else {
            store
                .upsert_folder(
                    LOCAL_ACCOUNT_ID,
                    &FolderInfo {
                        path: &folder_name,
                        name: &folder_name,
                        role,
                        delimiter: None,
                        selectable: true,
                        parent_ref: None,
                    },
                )
                .unwrap_or_else(|e| fail(e))
        };
        let mut uid = if dry_run { 0 } else { store.max_uid(&folder_id).unwrap_or_else(|e| fail(e)) };

        for raw in messages {
            let status = mozilla_status(&raw);
            if status & 0x0008 != 0 {
                skipped += 1; // deleted in Thunderbird
                continue;
            }
            let clean = strip_internal_headers(&raw);
            let parsed = mime::parse(&clean);
            if let Some(mid) = parsed.message_id.as_deref() {
                let known = seen.contains(mid)
                    || (!dry_run && store.message_by_header_id(LOCAL_ACCOUNT_ID, mid).unwrap_or(None).is_some());
                if known {
                    skipped += 1;
                    continue;
                }
                seen.insert(mid.to_string());
            }
            if dry_run {
                total += 1;
                continue;
            }
            uid += 1;
            let folder_dir = mail_dir.join(&folder_id);
            std::fs::create_dir_all(&folder_dir).unwrap_or_else(|e| fail(e));
            let file = folder_dir.join(format!("{uid}.eml"));
            std::fs::write(&file, &clean).unwrap_or_else(|e| fail(e));
            let flags = MessageFlags {
                seen: status & 0x0001 != 0,
                flagged: status & 0x0004 != 0,
                answered: status & 0x0002 != 0,
                draft: false,
            };
            store
                .insert_message(LOCAL_ACCOUNT_ID, &folder_id, uid, flags, clean.len() as u64, parsed.date, &parsed)
                .unwrap_or_else(|e| fail(e));
            total += 1;
        }
    }
    println!(
        "{}: imported {total} messages, skipped {skipped} (already there or deleted), .eml files in {}",
        if dry_run { "dry run" } else { "done" },
        mail_dir.display()
    );
}
