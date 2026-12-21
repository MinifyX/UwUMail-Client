// UwUMail's notification service extension: every push from UwUPush Relay comes through here
// before it is shown. The relay's placeholder ("New mail") is replaced by what the decrypted
// message says, without going to the network: which account, and what kind of news, as the
// app's notification settings let it (PushStore.shown), with sender and subject when the server
// sends them (`EmailPreview`, docs/apple-push.md).

import Foundation
import UserNotifications

final class NotificationService: UNNotificationServiceExtension {
    private var deliver: ((UNNotificationContent) -> Void)?
    private var content: UNMutableNotificationContent?

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        deliver = contentHandler
        let content = (request.content.mutableCopy() as? UNMutableNotificationContent)
            ?? UNMutableNotificationContent()
        self.content = content
        content.title = "UwUMail"
        content.body = text("PUSH_NEW")
        Self.describe(request.content.userInfo, into: content, store: PushStore.load())
        finish()
    }

    override func serviceExtensionTimeWillExpire() {
        finish()
    }

    private func finish() {
        guard let deliver, let content else { return }
        self.deliver = nil
        deliver(content)
    }

    /// Fills `content` from the push. Leaves the placeholder when nothing can be read.
    static func describe(
        _ info: [AnyHashable: Any], into content: UNMutableNotificationContent, store: PushStore?
    ) {
        guard
            info["enc"] as? String == "aes128gcm",
            let body = (info["wp"] as? String).flatMap({ Data(base64url: $0) }),
            let store,
            let opened = store.open(body),
            let message = try? JSONSerialization.jsonObject(with: opened.1) as? [String: Any]
        else { return }
        let (account, plain) = opened
        content.title = account.name
        content.threadIdentifier = account.id
        content.userInfo["uwumailAccount"] = account.id
        // A reminder's tap opens its task: the app reads these as the notification plugin's
        // `extra` (src/ios_notifications.rs, `space_extras`).
        if message["@type"] as? String == "SpaceReminder", let task = message["spaceTaskId"] as? String {
            content.userInfo["__EXTRA__"] = ["spaceAccountId": account.id, "spaceTaskId": task]
        }
        if message["@type"] as? String == "SpaceReview" {
            content.userInfo["__EXTRA__"] = ["spaceReviewAccountId": account.id]
        }
        if message["@type"] as? String == "SpaceYearReview", let year = message["year"] as? Int {
            content.userInfo["__EXTRA__"] = ["spaceYearReviewAccountId": account.id, "spaceYearReviewYear": String(year)]
        }
        let shown = store.shown(message, for: account)
        if shown.keep {
            // The app answers it the next time it runs; the server waits a day.
            store.leaveForApp(account: account, message: plain)
        }
        if let title = shown.title {
            content.subtitle = account.name
            content.title = title
        }
        content.body = shown.argument.map { String(format: text(shown.key), $0) } ?? text(shown.key)
        if shown.quiet {
            content.sound = nil
            if #available(iOS 15.0, macOS 12.0, *) {
                content.interruptionLevel = .passive
            }
        }
    }
}

private func text(_ key: String) -> String {
    NSLocalizedString(key, comment: "")
}
