// UwUMail's notification service extension: every push from UwUPush Relay comes through here
// before it is shown. The relay's placeholder ("New mail") is replaced by what the decrypted
// message says: which account, and what kind of news, as the app's notification settings let it
// (PushStore.shown). For new mail it then asks the account's server for sender and subject of the
// newest mail in the inbox, with the login the app keeps in a shared Keychain group, for at most
// five seconds; whatever goes wrong, the notification stays as it was (docs/apple-push.md).

import Foundation
import Security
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
        let store = PushStore.load()
        guard
            let store,
            let account = Self.describe(request.content.userInfo, into: content, store: store),
            let access = Self.access(for: account.id),
            let ask = PushStore.newestMailRequest(access)
        else { return finish() }
        var newest = URLRequest(url: ask.url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 5)
        newest.httpMethod = "POST"
        newest.httpShouldHandleCookies = false
        newest.setValue(ask.auth, forHTTPHeaderField: "Authorization")
        newest.setValue("application/json", forHTTPHeaderField: "Content-Type")
        newest.httpBody = ask.body
        Fetch.run(newest) { [self] answer in
            guard deliver != nil else { return }
            if let answer, let mail = PushStore.newestMail(in: answer) {
                let shown = store.shown(mail)
                content.title = mail.sender
                content.subtitle = account.name
                content.body = shown.argument.map { String(format: text(shown.key), $0) } ?? text(shown.key)
            }
            finish()
        }
    }

    override func serviceExtensionTimeWillExpire() {
        DispatchQueue.main.async { self.finish() }
    }

    private func finish() {
        guard let deliver, let content else { return }
        self.deliver = nil
        deliver(content)
    }

    /// Fills `content` from the push. Leaves the placeholder when nothing can be read. Returns the
    /// account when it is new mail whose sender and subject may be shown.
    static func describe(
        _ info: [AnyHashable: Any], into content: UNMutableNotificationContent, store: PushStore
    ) -> PushStore.Account? {
        guard
            info["enc"] as? String == "aes128gcm",
            let body = (info["wp"] as? String).flatMap({ Data(base64url: $0) }),
            let opened = store.open(body),
            let message = try? JSONSerialization.jsonObject(with: opened.1) as? [String: Any]
        else { return nil }
        let (account, plain) = opened
        content.title = account.name
        content.threadIdentifier = account.id
        content.userInfo["uwumailAccount"] = account.id
        let shown = store.shown(message, for: account)
        if shown.keep {
            // The app answers it the next time it runs; the server waits a day.
            store.leaveForApp(account: account, message: plain)
        }
        content.body = shown.argument.map { String(format: text(shown.key), $0) } ?? text(shown.key)
        if shown.quiet {
            content.sound = nil
            if #available(iOS 15.0, macOS 12.0, *) {
                content.interruptionLevel = .passive
            }
        }
        return store.wantsMail(message, for: account) ? account : nil
    }

    /// What the app keeps for reading the account's newest mail (apple_push.rs `keep_access`).
    private static func access(for account: String) -> [String: Any]? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "app.uwumail.push",
            kSecAttrAccount as String: account,
            kSecAttrAccessGroup as String: "7N8YX2CL7J.app.uwumail.push",
            kSecUseDataProtectionKeychain as String: true,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data
        else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }
}

/// One request for the newest mail: an answer of at most `PushStore.maxAnswer` bytes with status
/// 200, no redirects (the login goes only to the API address the app knows), no cookies or cache.
/// Hands over the answer, or nil, on the main queue.
private final class Fetch: NSObject, URLSessionDataDelegate {
    private var answer = Data()
    private var done: ((Data?) -> Void)?

    static func run(_ request: URLRequest, done: @escaping (Data?) -> Void) {
        let fetch = Fetch()
        fetch.done = done
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForResource = 5
        // The session holds its delegate until the task is over (finishTasksAndInvalidate).
        URLSession(configuration: config, delegate: fetch, delegateQueue: .main).dataTask(with: request).resume()
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }

    func urlSession(
        _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        completionHandler((response as? HTTPURLResponse)?.statusCode == 200 ? .allow : .cancel)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        answer.append(data)
        if answer.count > PushStore.maxAnswer { dataTask.cancel() }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        session.finishTasksAndInvalidate()
        let done = self.done
        self.done = nil
        done?(error == nil ? answer : nil)
    }
}

private func text(_ key: String) -> String {
    NSLocalizedString(key, comment: "")
}
