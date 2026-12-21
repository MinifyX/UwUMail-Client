//! iPhone and iPad: a tap on a mail notification opens that mail.
//!
//! The notification plugin shows the notifications and keeps the mail's ids in their `userInfo`
//! (`extra`, which its Swift side stores under `__EXTRA__`). Its own tap handler only tells the
//! web page, without those ids, and crashes when the tap launched UwUMail afresh (it looks the
//! notification up in a map that is empty then). So UwUMail is the notification center's delegate
//! itself, set in `after_start` after the plugin set its own: iOS hands the tap over once
//! `didFinishLaunching` is done, also on a cold start. The tap becomes the same launch action as
//! on Android (`take_launch_action`), which the UI takes when it starts or on `launch:action`.

use std::sync::{Mutex, OnceLock, PoisonError};

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_foundation::NSString;
use objc2_user_notifications::{
    UNNotificationDefaultActionIdentifier, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tauri::{AppHandle, Emitter};

/// `extra` keys of a mail notification.
pub const THREAD_ID: &str = "threadId";
pub const MESSAGE_ID: &str = "messageId";
/// `extra` keys of a news notification (`jmap_news::NewsNotice::action`).
const NEWS_ACCOUNT_ID: &str = "newsAccountId";
const NEWS_KEYS: [(&str, &str); 3] =
    [("newsItemId", "itemId"), ("newsSourceId", "sourceId"), ("newsCollectionId", "collectionId")];

/// The `extra` of a news notification: what its tap opens.
pub fn news_extras(notice: &uwumail_core::jmap_news::NewsNotice) -> Vec<(&'static str, String)> {
    let action = notice.action();
    let mut extras = vec![(NEWS_ACCOUNT_ID, notice.account_id.clone())];
    for (key, field) in NEWS_KEYS {
        if let Some(value) = action.get(field).and_then(serde_json::Value::as_str) {
            extras.push((key, value.to_string()));
        }
    }
    extras
}

/// `extra` keys of a Space reminder; the notification service extension sets the same ones.
const SPACE_ACCOUNT_ID: &str = "spaceAccountId";
const SPACE_TASK_ID: &str = "spaceTaskId";
/// The `extra` key of the evening review; the notification service extension sets the same one.
pub const SPACE_REVIEW_ACCOUNT_ID: &str = "spaceReviewAccountId";
/// The `extra` keys of December's year review offer; the notification service extension sets the same ones.
pub const SPACE_YEAR_REVIEW_ACCOUNT_ID: &str = "spaceYearReviewAccountId";
pub const SPACE_YEAR_REVIEW_YEAR: &str = "spaceYearReviewYear";

/// The `extra` of a Space reminder: the task its tap opens.
pub fn space_extras(reminder: &uwumail_core::jmap_space::SpaceReminder) -> Vec<(&'static str, String)> {
    vec![(SPACE_ACCOUNT_ID, reminder.account_id.clone()), (SPACE_TASK_ID, reminder.task_id.clone())]
}

static PENDING: Mutex<Option<serde_json::Value>> = Mutex::new(None);
static APP: OnceLock<AppHandle> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "UwUMailNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // No `willPresent`: UwUMail shows nothing while it is in front (ios.rs `on_engine_event`).
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: an extern static of UserNotifications, set for as long as the app runs.
            let tapped = &*response.actionIdentifier() == unsafe { UNNotificationDefaultActionIdentifier };
            let info = response.notification().request().content().userInfo();
            if let Some(meeting) = extra(&info, crate::ios_prm::MEETING) {
                meeting_answer(response, &meeting, tapped);
            } else if tapped {
                if let (Some(thread_id), Some(message_id)) = (extra(&info, THREAD_ID), extra(&info, MESSAGE_ID)) {
                    deliver(serde_json::json!({ "kind": "open", "threadId": thread_id, "messageId": message_id }));
                } else if let Some(account_id) = extra(&info, NEWS_ACCOUNT_ID) {
                    let mut action = serde_json::json!({ "kind": "news", "accountId": account_id });
                    for (key, field) in NEWS_KEYS {
                        if let Some(value) = extra(&info, key) {
                            action[field] = serde_json::Value::String(value);
                        }
                    }
                    deliver(action);
                } else if let (Some(account_id), Some(task_id)) =
                    (extra(&info, SPACE_ACCOUNT_ID), extra(&info, SPACE_TASK_ID))
                {
                    deliver(serde_json::json!({ "kind": "space", "accountId": account_id, "taskId": task_id }));
                } else if let Some(account_id) = extra(&info, SPACE_REVIEW_ACCOUNT_ID) {
                    deliver(serde_json::json!({ "kind": "spaceReview", "accountId": account_id }));
                } else if let (Some(account_id), Some(year)) = (
                    extra(&info, SPACE_YEAR_REVIEW_ACCOUNT_ID),
                    extra(&info, SPACE_YEAR_REVIEW_YEAR).and_then(|year| year.parse::<i32>().ok()),
                ) {
                    deliver(serde_json::json!({ "kind": "spaceYearReview", "accountId": account_id, "year": year }));
                }
            }
            completion.call(());
        }
    }
);

/// "Wie war …?": the answer is written down for the page (ios_prm.rs); "Sprachnotiz" and a tap
/// open the capture sheet for the contact.
fn meeting_answer(response: &UNNotificationResponse, meeting: &str, tapped: bool) {
    let action = response.actionIdentifier().to_string();
    if !tapped {
        let note = (action == crate::ios_prm::NOTE).then(|| {
            // SAFETY: a note action's response is a UNTextInputNotificationResponse, whose
            // `userText` is an NSString; checked before the call.
            let text: Option<Retained<NSString>> = unsafe {
                let responds: bool = msg_send![response, respondsToSelector: objc2::sel!(userText)];
                if responds { msg_send![response, userText] } else { None }
            };
            text.map(|text| text.to_string())
        });
        crate::ios_prm::answered(meeting, &action, note.flatten());
    }
    if tapped || action == crate::ios_prm::VOICE {
        let contact = serde_json::from_str::<serde_json::Value>(meeting)
            .ok()
            .and_then(|m| m["contactId"].as_str().map(str::to_string));
        if let Some(contact_id) = contact {
            deliver(serde_json::json!({ "kind": "prmCapture", "contactId": contact_id }));
        }
    }
}

/// Becomes the notification center's delegate. Call it in `didFinishLaunching`, after the plugins.
pub fn register(app: &AppHandle) {
    let _ = APP.set(app.clone());
    // SAFETY: a plain NSObject subclass without fields.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center holds its delegate weakly; this one stays for the life of the app.
    std::mem::forget(delegate);
}

/// The tapped mail waiting for the UI, handed out once.
pub fn take() -> Option<serde_json::Value> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner).take()
}

pub(crate) fn deliver(action: serde_json::Value) {
    *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some(action);
    if let Some(app) = APP.get() {
        let _ = app.emit("launch:action", ());
    }
}

/// A string the plugin stored in the notification's `extra`.
fn extra(info: &AnyObject, key: &str) -> Option<String> {
    let path = NSString::from_str(&format!("__EXTRA__.{key}"));
    // SAFETY: `userInfo` is a dictionary; `__EXTRA__` is the plugin's dictionary of strings when
    // there, and a missing key gives nil.
    let value: Option<Retained<AnyObject>> = unsafe { msg_send![info, valueForKeyPath: &*path] };
    value?.downcast::<NSString>().ok().map(|value| value.to_string())
}
