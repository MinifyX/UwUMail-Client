//! Notifications for what arrives while UwUMail isn't the app in front, also when iOS woke it up
//! in the background to look (refresh.rs), and the tap that opens the mail (ported from the Tauri
//! app's ios.rs `on_engine_event` and ios_notifications.rs).
//!
//! - Nothing rings while UwUMail is in front, so a banner never lands on top of the mail itself.
//! - An account whose server pushes through Apple rings through the push alone (push.rs `covers`).
//! - The texts follow uwumail_core::notify with German strings ([`prefs`]): other people's words
//!   cut short, the sign-in code only where the settings allow it.
//! - UwUMail is the notification center's delegate from before launch on, so a tap that launches
//!   the app is not lost. A tap on a single mail opens its conversation.

use std::cell::RefCell;
use std::sync::{Mutex, PoisonError};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_foundation::{NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationDefaultActionIdentifier, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use uwumail_core::Engine;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify::{self, NotifyPrefs};

use crate::body::log;

/// `userInfo` keys of a mail notification.
const THREAD_ID: &str = "threadId";
const MESSAGE_ID: &str = "messageId";

/// A tapped conversation, until the event loop takes it.
static TAPPED: Mutex<Option<String>> = Mutex::new(None);

/// Opens a conversation in the window.
type Opener = Box<dyn Fn(String)>;

thread_local! {
    /// Where taps go (main thread only).
    static OPEN: RefCell<Option<Opener>> = RefCell::new(None);
}

/// How notifications read. The native app has no notification settings yet: sender and subject
/// show, codes stay off the lock screen, nothing is muted (the defaults of the Tauri app).
pub fn prefs() -> NotifyPrefs {
    NotifyPrefs {
        new_mail: "Neue Mail".into(),
        hidden: "Öffne UwUMail, um sie zu lesen.".into(),
        many: "{n} neue Mails".into(),
        code_title: "Anmeldecode von {sender}".into(),
        link_title: "Anmeldelink von {sender}".into(),
        copy_code: "Code kopieren".into(),
        out_for_delivery: "Dein Paket kommt heute".into(),
        delivered: "Paket zugestellt".into(),
        ready_for_pickup: "Paket liegt zur Abholung bereit".into(),
        news_title: "{n} neue Artikel in {title}".into(),
        news_count: "{n} neue Artikel".into(),
        approval_title: "Ein KI-Assistent bittet um deine Freigabe".into(),
        approval_hidden: "Öffne UwUMail, um zu sehen, was er vorhat.".into(),
        approval_look: "Ansehen".into(),
        approval_reject: "Ablehnen".into(),
        ..NotifyPrefs::default()
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "UwUMailNativeNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // No `willPresent`: nothing rings while UwUMail is in front.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: an extern static of UserNotifications, set for as long as the app runs.
            let tapped = &*response.actionIdentifier() == unsafe { UNNotificationDefaultActionIdentifier };
            if tapped {
                let info = response.notification().request().content().userInfo();
                if let Some(thread) = info_string(&info, THREAD_ID) {
                    *TAPPED.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
                    // Called on the main thread; the event loop runs by the time a tap comes.
                    let _ = slint::invoke_from_event_loop(deliver);
                }
            }
            completion.call(());
        }
    }
);

/// Before launch: the delegate, and a follower of the engine that rings for what comes.
pub fn register() {
    // SAFETY: a plain NSObject subclass without fields.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center holds its delegate weakly; this one stays for the life of the app.
    std::mem::forget(delegate);

    let Some(online) = super::online() else { return };
    let engine = online.engine.clone();
    let mut events = engine.subscribe();
    online.spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(event) if !super::in_foreground() => ring(&engine, &event),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

/// Asks once for alerts, sounds and the badge; iOS remembers the answer. Only with mail on
/// servers: the demo store never rings.
pub fn ask_permission() {
    if super::online().is_none() {
        return;
    }
    let done = RcBlock::new(|granted: Bool, _: *mut NSError| {
        log(&format!("notifications {}", if granted.as_bool() { "allowed" } else { "not allowed" }));
    });
    UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge,
        &done,
    );
}

/// Where taps go from now on; a tap that launched the app is handed over right away.
pub fn on_tap(open: impl Fn(String) + 'static) {
    OPEN.with(|slot| *slot.borrow_mut() = Some(Box::new(open)));
    deliver();
}

fn deliver() {
    let Some(thread) = TAPPED.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    OPEN.with(|slot| match &*slot.borrow() {
        Some(open) => open(thread),
        // Not yet wired: keep it for `on_tap`.
        None => *TAPPED.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread),
    });
}

/// Rings for one event of the engine, as the Tauri app did.
fn ring(engine: &Engine, event: &EngineEvent) {
    let prefs = prefs();
    match event {
        EngineEvent::ShipmentsChanged { notices } => {
            for notice in notices {
                if let Some((title, body)) = notify::shipment_notification(&prefs, notice) {
                    show(&title, &body, None);
                }
            }
        }
        EngineEvent::NewsChanged { notices } => {
            for notice in notices.iter().filter(|notice| !super::push::covers(&notice.account_id)) {
                if let Some((title, body)) = notify::news_notification(&prefs, notice) {
                    show(&title, &body, None);
                }
            }
        }
        EngineEvent::ApprovalsChanged { notices, .. } => {
            for notice in notices.iter().filter(|notice| !super::push::covers(&notice.account_id)) {
                if let Some((title, body)) = notify::approval_notification(&prefs, notice) {
                    show(&title, &body, None);
                }
            }
        }
        EngineEvent::MailReceived { account_id, message_ids } => {
            if super::push::covers(account_id) || !prefs.rings_now(account_id) {
                return;
            }
            mail(engine, &prefs, message_ids);
        }
        _ => {}
    }
}

/// New mail: a sign-in code rings on its own; the rest as one notification.
fn mail(engine: &Engine, prefs: &NotifyPrefs, message_ids: &[String]) {
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match engine.code_notification(prefs, id, notify::NotifyPlatform::Ios) {
            // iOS can't tell a banner from the lock screen: the body is what may show locked.
            Some((code, note)) => show(&note.title, &note.locked_body, Some((&code.thread_id, id))),
            None => plain.push(id.clone()),
        }
    }
    if plain.is_empty() {
        return;
    }
    let Ok(messages) = engine.messages(&plain) else { return };
    let mails: Vec<notify::NotifiedMail<'_>> = messages
        .iter()
        .map(|message| notify::NotifiedMail {
            name: message.from.name.as_deref(),
            email: &message.from.email,
            subject: &message.subject,
            snippet: &message.snippet,
        })
        .collect();
    let (count, newest) = notify::lines(&mails);
    let Some((title, body)) = notify::mail_notification(prefs, count, &newest) else { return };
    // One mail opens with a tap; several leave UwUMail at the list.
    let opens = match messages.as_slice() {
        [message] => Some((message.thread_id.as_str(), message.id.as_str())),
        _ => None,
    };
    show(&title, &body, opens);
}

/// Hands a notification to the system right away. `opens`: the conversation and mail a tap opens.
fn show(title: &str, body: &str, opens: Option<(&str, &str)>) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    if let Some((thread, message)) = opens {
        let keys = [NSString::from_str(THREAD_ID), NSString::from_str(MESSAGE_ID)];
        let values = [NSString::from_str(thread), NSString::from_str(message)];
        let info: Retained<NSDictionary<NSString, NSString>> =
            NSDictionary::from_retained_objects(&[&*keys[0], &*keys[1]], &values);
        // SAFETY: a dictionary of strings, which is property-list content as `userInfo` wants.
        let _: () = unsafe { msg_send![&*content, setUserInfo: &*info] };
        content.setThreadIdentifier(&NSString::from_str(thread));
    }
    let id = NSString::from_str(&format!("uwumail-{}", uuid_like()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
}

/// A notification's own id: the time to the nanosecond is unique enough on one device.
fn uuid_like() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default()
}

/// A string kept in a notification's `userInfo`.
fn info_string(info: &NSDictionary, key: &str) -> Option<String> {
    let key = NSString::from_str(key);
    // SAFETY: `userInfo` is a dictionary; a missing key gives nil.
    let value: Option<Retained<AnyObject>> = unsafe { msg_send![info, objectForKey: &*key] };
    value?.downcast::<NSString>().ok().map(|value| value.to_string())
}
