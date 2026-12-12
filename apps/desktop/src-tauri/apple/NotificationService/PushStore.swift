// What the app leaves for this extension in the shared app group (src/apple_push.rs writes it):
// per account the name to show and the Web Push keys, so the extension can tell whose push it
// is by whose key opens it. And the other way: verifications the extension couldn't answer,
// for the app to hand to its engine the next time it runs.
// And sender and subject of new mail: the request for the newest mail in the inbox, and what its
// answer lets the notification say (the login for it is in the Keychain, never in these files).

import Foundation

struct PushStore {
    struct Account {
        let id: String
        let name: String
        let privateKey: Data
        let auth: Data
    }

    /// The app's notification settings (`prefs` in push.json, from notify_prefs.rs).
    struct Prefs {
        var showContent = true
        var codeOnLockScreen = false
        var news = true
        var muted: Set<String> = []
        /// Minutes after midnight and the days (bit 0 = Sunday), as uwumail_core::notify::QuietHours.
        var quiet: (from: Int, to: Int, days: Int)?

        func isQuiet(at date: Date) -> Bool {
            guard let quiet else { return false }
            let calendar = Calendar.current
            let day = calendar.component(.weekday, from: date) - 1
            let minute = calendar.component(.hour, from: date) * 60 + calendar.component(.minute, from: date)
            let listed = { (day: Int) in quiet.days & (1 << (day % 7)) != 0 }
            if quiet.from == quiet.to { return listed(day) }
            if quiet.from < quiet.to { return listed(day) && quiet.from <= minute && minute < quiet.to }
            // Past midnight: belongs to the day it starts on.
            return (listed(day) && minute >= quiet.from) || (listed((day + 6) % 7) && minute < quiet.to)
        }
    }

    /// What a notification says: a text key, with what goes into its `%@`.
    struct Shown: Equatable {
        var key: String
        var argument: String?
        /// No sound and no lighting up: a muted account, quiet hours, news switched off.
        var quiet = false
        /// A verification for the app to answer.
        var keep = false
    }

    let accounts: [Account]
    let directory: URL
    var prefs = Prefs()

    /// The app group: "group.app.uwumail" on iOS, team-prefixed on the Mac.
    static var group: String {
        #if os(macOS)
        return "7N8YX2CL7J.app.uwumail"
        #else
        return "group.app.uwumail"
        #endif
    }

    static func sharedDirectory() -> URL? {
        #if os(Linux)
        return nil  // the tests run on Linux, with a directory of their own
        #else
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
        #endif
    }

    static func load(from directory: URL? = nil) -> PushStore? {
        guard
            let directory = directory ?? sharedDirectory(),
            let data = try? Data(contentsOf: directory.appendingPathComponent("push.json")),
            let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let accounts = json["accounts"] as? [String: [String: Any]]
        else { return nil }
        let list = accounts.compactMap { id, entry -> Account? in
            guard
                let name = entry["name"] as? String,
                let key = (entry["key"] as? String).flatMap({ Data(base64url: $0) }),
                let auth = (entry["auth"] as? String).flatMap({ Data(base64url: $0) })
            else { return nil }
            return Account(id: id, name: name, privateKey: key, auth: auth)
        }
        var store = PushStore(accounts: list.sorted { $0.id < $1.id }, directory: directory)
        let prefs = json["prefs"] as? [String: Any] ?? [:]
        store.prefs.showContent = prefs["showContent"] as? Bool ?? true
        store.prefs.codeOnLockScreen = prefs["codeOnLockScreen"] as? Bool ?? false
        store.prefs.news = prefs["news"] as? Bool ?? true
        store.prefs.muted = Set(prefs["muted"] as? [String] ?? [])
        if let quiet = prefs["quiet"] as? [String: Any],
            let from = quiet["from"] as? Int, let to = quiet["to"] as? Int, let days = quiet["days"] as? Int
        {
            store.prefs.quiet = (from, to, days)
        }
        return store
    }

    /// What the notification for `message` of `account` says, as the settings let it: like the
    /// app's own (uwumail_core::notify), texts of others only with "show content", the code only
    /// with "code on the lock screen", and nothing rings for a muted account or in quiet hours.
    func shown(_ message: [String: Any], for account: Account, at date: Date = Date()) -> Shown {
        let quiet = prefs.muted.contains(account.id) || prefs.isQuiet(at: date)
        let content = { (text: Any?) in prefs.showContent ? Self.plain(text as? String) : nil }
        switch message["@type"] as? String {
        case "PushVerification":
            return Shown(key: "PUSH_READY", quiet: true, keep: true)
        case "CalendarAlert":
            return Shown(key: "PUSH_ALERT", quiet: quiet)
        case "VerificationCode":
            let code = (message["verification"] as? [String: Any])?["code"]
            if prefs.codeOnLockScreen, let code = content(code) {
                return Shown(key: "PUSH_CODE_IS", argument: code, quiet: quiet)
            }
            return Shown(key: "PUSH_CODE", quiet: quiet)
        case "NewsNotification":
            let source = content(message["title"])
            return Shown(key: source == nil ? "PUSH_NEWS" : "PUSH_NEWS_FROM", argument: source, quiet: quiet || !prefs.news)
        case "McpApprovalRequest":
            let summary = content(message["summary"])
            return Shown(key: summary == nil ? "PUSH_APPROVAL" : "PUSH_APPROVAL_IS", argument: summary, quiet: quiet)
        default:
            return Shown(key: "PUSH_NEW_MAIL", quiet: quiet)
        }
    }

    /// Whether the push is about new mail whose sender and subject the notification may name:
    /// "show content" on, the account not muted.
    func wantsMail(_ message: [String: Any], for account: Account) -> Bool {
        let changed = message["changed"] as? [String: [String: Any]] ?? [:]
        return prefs.showContent && !prefs.muted.contains(account.id)
            && message["@type"] as? String == "StateChange"
            && changed.values.contains { $0["EmailDelivery"] != nil }
    }

    /// The most an answer about the newest mail may be; more is cut off and ignored.
    static let maxAnswer = 64 * 1024

    /// The JMAP request (RFC 8621) for the newest mail of the inbox, from what the app keeps in
    /// the Keychain (apple_push.rs `keep_access`): the API address (https only), the header to
    /// sign in with and the body. The sign-in code too, where the server finds them.
    static func newestMailRequest(_ access: [String: Any]) -> (url: URL, auth: String, body: Data)? {
        guard
            let url = (access["api"] as? String).flatMap({ URL(string: $0) }), url.scheme == "https",
            url.host?.isEmpty == false,
            let auth = access["auth"] as? String,
            let account = access["account"] as? String,
            let inbox = access["inbox"] as? String
        else { return nil }
        let codes = access["codes"] as? Bool == true
        var using = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"]
        var properties = ["from", "subject", "preview", "receivedAt", "keywords"]
        if codes {
            using.append("urn:uwumail:jmap:verification")
            properties.append("verification")
        }
        let calls: [[Any]] = [
            ["Email/query", [
                "accountId": account, "filter": ["inMailbox": inbox],
                "sort": [["property": "receivedAt", "isAscending": false]], "limit": 1,
            ], "0"],
            ["Email/get", [
                "accountId": account, "properties": properties,
                "#ids": ["resultOf": "0", "name": "Email/query", "path": "/ids"],
            ], "1"],
        ]
        guard let body = try? JSONSerialization.data(withJSONObject: ["using": using, "methodCalls": calls])
        else { return nil }
        return (url, auth, body)
    }

    /// A new mail as the notification names it: sender, subject (else the preview), and whether
    /// it carries a sign-in code.
    struct Mail: Equatable {
        var sender: String
        var text: String?
        var code = false
    }

    /// The mail in the answer to `newestMailRequest`, if it is one just delivered: unread and
    /// received at most ten minutes before `now`. `nil` otherwise, and the notification stays as it is.
    static func newestMail(in answer: Data, now: Date = Date()) -> Mail? {
        guard
            answer.count <= maxAnswer,
            let json = try? JSONSerialization.jsonObject(with: answer) as? [String: Any],
            let responses = json["methodResponses"] as? [[Any]],
            let get = responses.first(where: { $0.first as? String == "Email/get" }), get.count > 1,
            let email = ((get[1] as? [String: Any])?["list"] as? [[String: Any]])?.first,
            let received = (email["receivedAt"] as? String).flatMap(date),
            now.timeIntervalSince(received) < 600,
            (email["keywords"] as? [String: Any])?["$seen"] == nil
        else { return nil }
        let from = (email["from"] as? [[String: Any]])?.first
        guard let sender = plain(from?["name"] as? String) ?? plain(from?["email"] as? String) else { return nil }
        let code = email["verification"].map { !($0 is NSNull) } ?? false
        return Mail(sender: sender, text: plain(email["subject"] as? String) ?? plain(email["preview"] as? String), code: code)
    }

    /// A JMAP UTCDate, with or without fractions of a second.
    private static func date(_ text: String) -> Date? {
        let format = ISO8601DateFormatter()
        if let date = format.date(from: text) { return date }
        format.formatOptions.insert(.withFractionalSeconds)
        return format.date(from: text)
    }

    /// The text under the sender for `mail`, like the app's own (uwumail_core::notify): a mail
    /// with a sign-in code only says so, unless the code may show on the lock screen.
    func shown(_ mail: Mail) -> Shown {
        if mail.code && !prefs.codeOnLockScreen { return Shown(key: "PUSH_CODE") }
        return mail.text.map { Shown(key: "PUSH_TEXT", argument: $0) } ?? Shown(key: "PUSH_NEW_MAIL")
    }

    /// Text written by others on one line, as uwumail_core::notify::notification_text has it:
    /// no control, direction or invisible characters (the joiner stays, emoji need it), at most
    /// 120 characters. `nil` when nothing is left.
    static func plain(_ text: String?) -> String? {
        guard let text else { return nil }
        var kept = String.UnicodeScalarView()
        for scalar in text.unicodeScalars {
            switch scalar.properties.generalCategory {
            case .control, .lineSeparator, .paragraphSeparator, .spaceSeparator:
                kept.append(" ")
            case .format:
                if scalar == "\u{200D}" { kept.append(scalar) }
            case .privateUse, .surrogate, .unassigned:
                continue
            default:
                kept.append(scalar)
            }
        }
        let line = String(kept).split(separator: " ").joined(separator: " ")
        if line.isEmpty { return nil }
        return line.count > 120 ? String(line.prefix(119)) + "…" : line
    }

    /// The account whose key opens `body`, and what it says.
    func open(_ body: Data) -> (Account, Data)? {
        for account in accounts {
            if let plain = try? WebPush.decrypt(body, privateKey: account.privateKey, auth: account.auth) {
                return (account, plain)
            }
        }
        return nil
    }

    /// Keeps a message for the app: one whole file each in `push-inbox`, at most 50, so the app
    /// can take them one by one while more come.
    func leaveForApp(account: Account, message: Data) {
        let kept: [String: String] = [
            "account": account.id,
            "body": String(decoding: message, as: UTF8.self),
        ]
        let inbox = directory.appendingPathComponent("push-inbox", isDirectory: true)
        try? FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
        guard
            ((try? FileManager.default.contentsOfDirectory(atPath: inbox.path))?.count ?? 0) < 50,
            let data = try? JSONSerialization.data(withJSONObject: kept)
        else { return }
        try? data.write(to: inbox.appendingPathComponent(UUID().uuidString + ".json"), options: .atomic)
    }
}
