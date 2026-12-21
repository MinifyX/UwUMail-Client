//! Things UwUMail was opened for: a `mailto:` link, files shared from another
//! app, or a tapped notification. Kotlin reports them, the UI picks them up.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use uwumail_core::mailto::{self, MailtoDraft};
use uwumail_core::{Error, Result};

/// Shared files bigger than this don't fit a mail anyway and stay out of the draft.
const MAX_SHARED_BYTES: u64 = 25 * 1024 * 1024;

/// A chat export for PRM's import may be this big (plan prm-channels §13).
const MAX_CHAT_EXPORT_BYTES: u64 = 50 * 1024 * 1024;

/// A file another app shared, copied into UwUMail's cache by Kotlin.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedFile {
    path: String,
    filename: String,
    mime_type: String,
    size: u64,
}

/// An attachment for the composer, in the same shape the UI sends back.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedAttachment {
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    pub source: AttachmentSource,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AttachmentSource {
    Base64 { data: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LaunchAction {
    /// Open a draft, prefilled from a link or a share. `too_big` names shared
    /// files that were left out.
    #[serde(rename_all = "camelCase")]
    Compose { draft: MailtoDraft, attachments: Vec<SharedAttachment>, too_big: Vec<String> },
    /// Show a message, e.g. after tapping its notification.
    #[serde(rename_all = "camelCase")]
    Open { thread_id: String, message_id: String },
    /// Show what an AI assistant waits for: "Look" or a tap on its notification.
    #[serde(rename_all = "camelCase")]
    Approval { account_id: String, approval_id: String },
    /// Show new news items: the one item, or the list of its source or collection.
    #[serde(rename_all = "camelCase")]
    News {
        account_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        item_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        source_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        collection_id: Option<String>,
    },
    /// Show a Space task, after tapping its reminder.
    #[serde(rename_all = "camelCase")]
    Space { account_id: String, task_id: String },
    /// Show Space's evening review, after tapping its notification.
    #[serde(rename_all = "camelCase")]
    SpaceReview { account_id: String },
    /// Show Space's year review with `year` chosen, after tapping December's offer.
    #[serde(rename_all = "camelCase")]
    SpaceYearReview { account_id: String, year: i32 },
    /// The quick capture into Space: its Quick Settings tile or widget, or text shared to "In
    /// Space", which the field shows to be saved.
    SpaceCapture {
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// "Sprachnotiz" on a "Wie war …?" notification: the capture sheet for the contact.
    #[serde(rename_all = "camelCase")]
    PrmCapture { contact_id: String },
    /// A chat export shared to "Chat importieren": the page asks for its channel.
    #[serde(rename_all = "camelCase")]
    PrmImport { filename: String, data: String },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Reported {
    Mailto {
        url: String,
    },
    Share {
        #[serde(default)]
        subject: Option<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        files: Vec<SharedFile>,
    },
    #[serde(rename_all = "camelCase")]
    Open {
        thread_id: String,
        message_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Approval {
        account_id: String,
        approval_id: String,
    },
    #[serde(rename_all = "camelCase")]
    News {
        account_id: String,
        #[serde(default)]
        item_id: Option<String>,
        #[serde(default)]
        source_id: Option<String>,
        #[serde(default)]
        collection_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Space {
        account_id: String,
        task_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SpaceReview {
        account_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SpaceYearReview {
        account_id: String,
        year: i32,
    },
    SpaceCapture {
        #[serde(default)]
        text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PrmCapture {
        contact_id: String,
    },
    PrmImport {
        file: SharedFile,
    },
}

type Listener = Box<dyn Fn() + Send + Sync>;

static PENDING: Mutex<Option<LaunchAction>> = Mutex::new(None);
static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Called when an action arrives, so an open window can react right away.
pub fn on_action(listener: impl Fn() + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// The action waiting for the UI, handed out once.
pub fn take() -> Option<LaunchAction> {
    PENDING.lock().unwrap().take()
}

/// Reads a shared copy into the draft and removes it from the cache.
fn attach(file: SharedFile, attachments: &mut Vec<SharedAttachment>, too_big: &mut Vec<String>) {
    let path = Path::new(&file.path);
    if file.size > MAX_SHARED_BYTES {
        too_big.push(file.filename);
    } else {
        match std::fs::read(path) {
            Ok(bytes) => attachments.push(SharedAttachment {
                filename: file.filename,
                mime_type: file.mime_type,
                size: bytes.len() as u64,
                source: AttachmentSource::Base64 { data: base64::engine::general_purpose::STANDARD.encode(bytes) },
            }),
            Err(error) => tracing::warn!("Couldn't read a shared file: {error}"),
        }
    }
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// A tapped news notification. Ids only: an intent can't carry anything else into the page.
fn news(
    account_id: String,
    item_id: Option<String>,
    source_id: Option<String>,
    collection_id: Option<String>,
) -> Result<LaunchAction> {
    if account_id.is_empty() || account_id.len() > 255 || account_id.chars().any(char::is_control) {
        return Err(Error::invalid("That isn't a mailbox."));
    }
    let id = |id: Option<String>| id.filter(|id| uwumail_core::jmap_news::is_id(id));
    Ok(LaunchAction::News {
        account_id,
        item_id: id(item_id),
        source_id: id(source_id),
        collection_id: id(collection_id),
    })
}

/// A shared chat export, read in whole for the page and removed from the cache.
fn chat_export(file: SharedFile) -> Result<LaunchAction> {
    let path = Path::new(&file.path);
    let read = if file.size > MAX_CHAT_EXPORT_BYTES { None } else { std::fs::read(path).ok() };
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir_all(folder);
    }
    let bytes = read
        .filter(|bytes| bytes.len() as u64 <= MAX_CHAT_EXPORT_BYTES)
        .ok_or_else(|| Error::invalid("The chat export is too big or can't be read."))?;
    Ok(LaunchAction::PrmImport {
        filename: file.filename,
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

pub(crate) fn deliver(payload: serde_json::Value) -> Result<()> {
    let action = match serde_json::from_value::<Reported>(payload)? {
        Reported::Mailto { url } => LaunchAction::Compose {
            draft: mailto::parse(&url).ok_or_else(|| Error::invalid("That isn't a mailto: link."))?,
            attachments: Vec::new(),
            too_big: Vec::new(),
        },
        Reported::Share { subject, text, files } => {
            let (mut attachments, mut too_big) = (Vec::new(), Vec::new());
            // Together they have to fit one mail too, so many shared files can't fill the memory.
            let mut budget = MAX_SHARED_BYTES;
            for mut file in files {
                if file.size <= budget {
                    budget -= file.size;
                } else {
                    file.size = u64::MAX;
                }
                attach(file, &mut attachments, &mut too_big);
            }
            LaunchAction::Compose {
                draft: MailtoDraft {
                    subject: subject.unwrap_or_default(),
                    body: text.unwrap_or_default(),
                    ..MailtoDraft::default()
                },
                attachments,
                too_big,
            }
        }
        Reported::Open { thread_id, message_id } => LaunchAction::Open { thread_id, message_id },
        Reported::Approval { account_id, approval_id } => LaunchAction::Approval { account_id, approval_id },
        Reported::News { account_id, item_id, source_id, collection_id } => {
            news(account_id, item_id, source_id, collection_id)?
        }
        Reported::Space { account_id, task_id } => {
            // Ids only, as the server and the store make them.
            if !uwumail_core::jmap_news::is_id(&task_id)
                || account_id.is_empty()
                || account_id.len() > 255
                || account_id.chars().any(char::is_control)
            {
                return Err(Error::invalid("That isn't a task."));
            }
            LaunchAction::Space { account_id, task_id }
        }
        Reported::SpaceReview { account_id } => {
            if account_id.is_empty() || account_id.len() > 255 || account_id.chars().any(char::is_control) {
                return Err(Error::invalid("That isn't a mailbox."));
            }
            LaunchAction::SpaceReview { account_id }
        }
        Reported::SpaceYearReview { account_id, year } => {
            if account_id.is_empty()
                || account_id.len() > 255
                || account_id.chars().any(char::is_control)
                || !(1970..=9999).contains(&year)
            {
                return Err(Error::invalid("That isn't a year review."));
            }
            LaunchAction::SpaceYearReview { account_id, year }
        }
        Reported::SpaceCapture { text } => LaunchAction::SpaceCapture {
            // As long as `Space/capture` takes.
            text: text.map(|text| text.chars().take(100_000).collect()).filter(|text: &String| !text.trim().is_empty()),
        },
        Reported::PrmCapture { contact_id } => {
            if contact_id.is_empty() || contact_id.len() > 255 || contact_id.chars().any(char::is_control) {
                return Err(Error::invalid("That isn't a contact."));
            }
            LaunchAction::PrmCapture { contact_id }
        }
        Reported::PrmImport { file } => chat_export(file)?,
    };
    *PENDING.lock().unwrap() = Some(action);
    if let Some(listener) = LISTENER.get() {
        listener();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tapped_approval_opens_it() {
        let action =
            serde_json::to_value(LaunchAction::Approval { account_id: "a1".into(), approval_id: "q17".into() });
        assert_eq!(action.unwrap(), json!({ "kind": "approval", "accountId": "a1", "approvalId": "q17" }));
        let reported: Reported =
            serde_json::from_value(json!({ "kind": "approval", "accountId": "a1", "approvalId": "q17" })).unwrap();
        assert!(matches!(reported, Reported::Approval { ref approval_id, .. } if approval_id == "q17"));
    }

    #[test]
    fn a_tapped_reminder_opens_its_task() {
        let action = serde_json::to_value(LaunchAction::Space { account_id: "a1".into(), task_id: "st4".into() });
        assert_eq!(action.unwrap(), json!({ "kind": "space", "accountId": "a1", "taskId": "st4" }));
        assert!(deliver(json!({ "kind": "space", "accountId": "a1", "taskId": "st/../4" })).is_err());
        assert!(deliver(json!({ "kind": "space", "accountId": "", "taskId": "st4" })).is_err());
        let review = serde_json::to_value(LaunchAction::SpaceReview { account_id: "a1".into() });
        assert_eq!(review.unwrap(), json!({ "kind": "spaceReview", "accountId": "a1" }));
        assert!(deliver(json!({ "kind": "spaceReview", "accountId": "" })).is_err());
        let year = serde_json::to_value(LaunchAction::SpaceYearReview { account_id: "a1".into(), year: 2026 });
        assert_eq!(year.unwrap(), json!({ "kind": "spaceYearReview", "accountId": "a1", "year": 2026 }));
        assert!(deliver(json!({ "kind": "spaceYearReview", "accountId": "a1", "year": 12 })).is_err());
        let capture = serde_json::to_value(LaunchAction::SpaceCapture { text: None });
        assert_eq!(capture.unwrap(), json!({ "kind": "spaceCapture" }));
        let capture: Reported = serde_json::from_value(json!({ "kind": "spaceCapture" })).unwrap();
        assert!(matches!(capture, Reported::SpaceCapture { text: None }));
        let shared: Reported = serde_json::from_value(json!({ "kind": "spaceCapture", "text": "Milch" })).unwrap();
        assert!(matches!(shared, Reported::SpaceCapture { text: Some(text) } if text == "Milch"));
    }

    #[test]
    fn a_tapped_news_notification_opens_its_item_or_list() {
        let reported: Reported =
            serde_json::from_value(json!({ "kind": "news", "accountId": "a1", "sourceId": "ns4", "itemId": "../x" }))
                .unwrap();
        let Reported::News { account_id, item_id, source_id, collection_id } = reported else { panic!() };
        let action = news(account_id, item_id, source_id, collection_id).unwrap();
        assert_eq!(
            serde_json::to_value(action).unwrap(),
            json!({ "kind": "news", "accountId": "a1", "sourceId": "ns4" })
        );
        assert!(news(String::new(), None, Some("ns1".into()), None).is_err());
    }

    #[test]
    fn prm_actions_open_the_capture_or_the_import() {
        deliver(json!({ "kind": "prmCapture", "contactId": "c7" })).unwrap();
        let action = serde_json::to_value(take().unwrap()).unwrap();
        assert_eq!(action, json!({ "kind": "prmCapture", "contactId": "c7" }));
        assert!(deliver(json!({ "kind": "prmCapture", "contactId": "" })).is_err());

        let folder = std::env::temp_dir().join(format!("uwumail-chat-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("chat.txt");
        std::fs::write(&file, "nyu").unwrap();
        deliver(json!({ "kind": "prmImport", "file": { "path": file, "filename": "chat.txt", "mimeType": "text/plain", "size": 3 } }))
            .unwrap();
        let action = serde_json::to_value(take().unwrap()).unwrap();
        assert_eq!(action, json!({ "kind": "prmImport", "filename": "chat.txt", "data": "bnl1" }));
        assert!(!folder.exists(), "the shared copy is cleaned up");
    }

    #[test]
    fn shares_become_drafts_with_attachments() {
        let folder = std::env::temp_dir().join(format!("uwumail-share-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.txt");
        std::fs::write(&file, "nyu").unwrap();

        deliver(json!({
            "kind": "share",
            "text": "Look ✧",
            "files": [
                { "path": file, "filename": "a.txt", "mimeType": "text/plain", "size": 3 },
                { "path": folder.join("huge.mp4"), "filename": "huge.mp4", "mimeType": "video/mp4", "size": MAX_SHARED_BYTES + 1 }
            ]
        }))
        .unwrap();
        let Some(LaunchAction::Compose { draft, attachments, too_big }) = take() else { panic!("expected a draft") };
        assert_eq!(draft.body, "Look ✧");
        assert_eq!(attachments.len(), 1);
        let AttachmentSource::Base64 { data } = &attachments[0].source;
        assert_eq!(data, "bnl1");
        assert_eq!(too_big, ["huge.mp4"]);
        assert!(!folder.exists(), "the shared copy is cleaned up");
        assert!(take().is_none());

        deliver(json!({ "kind": "mailto", "url": "mailto:nyu@uwumail.test?subject=Hi" })).unwrap();
        let Some(LaunchAction::Compose { draft, .. }) = take() else { panic!("expected a draft") };
        assert_eq!(draft.to[0].email, "nyu@uwumail.test");
        assert_eq!(draft.subject, "Hi");

        // Two files that fit alone but not together: the second stays out.
        let (first, second) = (folder.join("one"), folder.join("two"));
        for part in [&first, &second] {
            std::fs::create_dir_all(part).unwrap();
            std::fs::write(part.join("clip.mp4"), "nyu").unwrap();
        }
        let twenty_megabytes = 20 * 1024 * 1024;
        deliver(json!({
            "kind": "share",
            "files": [
                { "path": first.join("clip.mp4"), "filename": "one.mp4", "mimeType": "video/mp4", "size": twenty_megabytes },
                { "path": second.join("clip.mp4"), "filename": "two.mp4", "mimeType": "video/mp4", "size": twenty_megabytes }
            ]
        }))
        .unwrap();
        let Some(LaunchAction::Compose { attachments, too_big, .. }) = take() else { panic!("expected a draft") };
        assert_eq!(attachments.len(), 1);
        assert_eq!(too_big, ["two.mp4"]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
