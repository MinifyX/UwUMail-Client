//! PRM 2 on the iPhone (plan prm-channels §7, §9.3): the files the app shares with its widget,
//! shortcuts and share extension (apple/Prm, apple/Extensions), and "Wie war …?" after a meeting.
//!
//! Everything lives in `prm/` of the app group:
//! - `snapshot.json`: the page's snapshot (contacts, top four, channels), read by the Swift side;
//! - `queue.jsonl`: check-ins and meeting answers, one JSON object per line, appended by the
//!   widget and the shortcuts (Swift) and by the notification answers (here), taken by the page;
//! - `inbox/`: chat exports the share extension copied, taken by the page as imports.
//!
//! Nothing here talks to a server: the page sends what it takes with its next `Prm/checkIn`.

use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine as _;
use serde_json::{Value, json};
use tauri::AppHandle;
use tauri_plugin_notification::{Action, ActionType, NotificationExt, Schedule};
use uwumail_core::Error;

/// The notification category (and the plugin's action type) of "Wie war …?".
const CATEGORY: &str = "prm-meeting";
pub const GOOD: &str = "prm-good";
pub const NOTE: &str = "prm-note";
pub const VOICE: &str = "prm-voice";
pub const MISSED: &str = "prm-missed";
/// `extra` key of a meeting notification: the meeting as JSON.
pub const MEETING: &str = "prmMeeting";
/// Chat exports bigger than this are dropped (plan §13).
const MAX_EXPORT_BYTES: u64 = 50 * 1024 * 1024;
const MAX_QUEUE_LINES: usize = 500;

/// The notification ids scheduled by the last sync, cancelled by the next.
static SCHEDULED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn dir() -> Option<PathBuf> {
    let dir = crate::apple_push::shared_dir()?.join("prm");
    std::fs::create_dir_all(dir.join("inbox")).ok()?;
    Some(dir)
}

pub fn sync(app: &AppHandle, snapshot: Option<Value>) -> Result<(), Error> {
    let dir = dir().ok_or_else(|| Error::internal("No app group"))?;
    let file = dir.join("snapshot.json");
    match &snapshot {
        Some(snapshot) => {
            let temp = dir.join("snapshot.json.tmp");
            std::fs::write(&temp, serde_json::to_vec(snapshot)?)?;
            std::fs::rename(temp, file)?;
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
    schedule(app, snapshot.as_ref());
    Ok(())
}

/// A stable notification id per meeting, far from the mail notifications' small ones.
fn notification_id(key: &str) -> i32 {
    let hash = key.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    (0x4000_0000 | (hash & 0x3fff_ffff)) as i32
}

fn schedule(app: &AppHandle, snapshot: Option<&Value>) {
    let notification = app.notification();
    let mut scheduled = SCHEDULED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = notification.cancel(std::mem::take(&mut *scheduled));
    let Some(snapshot) = snapshot else { return };
    let labels = &snapshot["labels"];
    let label = |key: &str| labels[key].as_str().unwrap_or(key).to_string();
    let actions = vec![
        Action::builder(GOOD, label("good")).build(),
        Action::builder(NOTE, label("note"))
            .input(true)
            .input_button_title(label("note"))
            .input_placeholder(label("notePlaceholder"))
            .build(),
        Action::builder(VOICE, label("voice")).foreground(true).build(),
        Action::builder(MISSED, label("missed")).destructive(true).build(),
    ];
    let _ = notification.register_action_types(vec![ActionType::builder(CATEGORY).actions(actions).build()]);
    let account_id = snapshot["accountId"].as_str().unwrap_or_default();
    for meeting in snapshot["meetings"].as_array().into_iter().flatten() {
        let (Some(key), Some(at)) = (meeting["key"].as_str(), meeting["at"].as_str()) else { continue };
        let Ok(schedule) = serde_json::from_value::<Schedule>(json!({ "at": { "date": at } })) else { continue };
        let mut meeting = meeting.clone();
        meeting["accountId"] = json!(account_id);
        let id = notification_id(key);
        let shown = notification
            .builder()
            .id(id)
            .title(meeting["heading"].as_str().unwrap_or_default())
            .body(meeting["body"].as_str().unwrap_or_default())
            .action_type_id(CATEGORY)
            .extra(MEETING, meeting.to_string())
            .schedule(schedule)
            .show();
        if shown.is_ok() {
            scheduled.push(id);
        }
    }
}

/// A meeting answer from the notification; "Sprachnotiz" counts as "War schön" too.
pub fn answered(meeting: &str, action: &str, note: Option<String>) {
    let Ok(meeting) = serde_json::from_str::<Value>(meeting) else { return };
    let item = json!({
        "kind": "meeting",
        "accountId": meeting["accountId"],
        "contactId": meeting["contactId"],
        "date": meeting["date"],
        "title": meeting["title"],
        "fromEntry": meeting["fromEntry"],
        "result": if action == MISSED { "missed" } else { "good" },
        "note": note.map(|note| note.chars().take(5000).collect::<String>()),
    });
    if let Some(dir) = dir() {
        let file = dir.join("queue.jsonl");
        let mut lines: Vec<String> = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        lines.push(item.to_string());
        let start = lines.len().saturating_sub(MAX_QUEUE_LINES);
        let _ = std::fs::write(file, lines[start..].join("\n") + "\n");
    }
}

/// Everything collected since the last call: the queue, then the shared chat exports.
pub fn take() -> Result<Vec<Value>, Error> {
    let Some(dir) = dir() else { return Ok(Vec::new()) };
    let mut items = Vec::new();
    // Moved aside first, so a line the widget appends meanwhile lands in a fresh file.
    let taking = dir.join("queue.taking");
    if std::fs::rename(dir.join("queue.jsonl"), &taking).is_ok() {
        let text = std::fs::read_to_string(&taking).unwrap_or_default();
        items.extend(text.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()));
        let _ = std::fs::remove_file(taking);
    }
    // One per call: the page asks for its channel; the next comes when the page opens again.
    for entry in std::fs::read_dir(dir.join("inbox"))?.flatten().take(1) {
        let path = entry.path();
        let size = entry.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
        let read = if size <= MAX_EXPORT_BYTES { std::fs::read(&path).ok() } else { None };
        let _ = std::fs::remove_file(&path);
        let Some(bytes) = read else { continue };
        // The extension names the copy "<uuid>-<original name>".
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("chat.txt");
        let filename = name.split_once('-').map_or(name, |(_, rest)| rest);
        items.push(json!({
            "kind": "import",
            "filename": filename,
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
        }));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    #[test]
    fn meeting_ids_are_stable_and_apart_from_mail() {
        let id = super::notification_id("a1:o1");
        assert_eq!(id, super::notification_id("a1:o1"));
        assert_ne!(id, super::notification_id("a1:o2"));
        assert!(id >= 0x4000_0000);
    }
}
