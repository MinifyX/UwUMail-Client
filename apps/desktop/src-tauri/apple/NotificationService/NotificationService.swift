// UwUMail's notification service extension: every push from UwUPush Relay comes through here
// before it is shown. The relay's placeholder ("New mail") is replaced by what the decrypted
// message says, without going to the network: which account, and what kind of news.
// Absender und Betreff kommen in einer späteren Stufe (docs/apple-push.md).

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
        switch message["@type"] as? String {
        case "PushVerification":
            // The app answers it the next time it runs; the server waits a day.
            store.leaveForApp(account: account, message: plain)
            content.body = text("PUSH_READY")
            content.sound = nil
        case "CalendarAlert":
            content.body = text("PUSH_ALERT")
        case "VerificationCode":
            let code = (message["verification"] as? [String: Any])?["code"] as? String
            content.body = code.map { String(format: text("PUSH_CODE_IS"), $0) } ?? text("PUSH_CODE")
        case "NewsNotification":
            content.body = (message["title"] as? String).map { String(format: text("PUSH_NEWS_FROM"), $0) }
                ?? text("PUSH_NEWS")
        case "McpApprovalRequest":
            content.body = (message["summary"] as? String) ?? text("PUSH_APPROVAL")
        default:
            content.body = text("PUSH_NEW_MAIL")
        }
    }
}

private func text(_ key: String) -> String {
    NSLocalizedString(key, comment: "")
}
