// What the app leaves for this extension in the shared app group (src/apple_push.rs writes it):
// per account the name to show and the Web Push keys, so the extension can tell whose push it
// is by whose key opens it. And the other way: verifications the extension couldn't answer,
// for the app to hand to its engine the next time it runs.

import Foundation

struct PushStore {
    struct Account {
        let id: String
        let name: String
        let privateKey: Data
        let auth: Data
    }

    let accounts: [Account]
    let directory: URL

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
        return PushStore(accounts: list.sorted { $0.id < $1.id }, directory: directory)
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

    /// Keeps a message for the app: one JSON object per line.
    func leaveForApp(account: Account, message: Data) {
        let line: [String: String] = [
            "account": account.id,
            "body": String(decoding: message, as: UTF8.self),
        ]
        guard var data = try? JSONSerialization.data(withJSONObject: line) else { return }
        data.append(0x0A)
        let url = directory.appendingPathComponent("push-inbox.jsonl")
        if let handle = try? FileHandle(forWritingTo: url) {
            handle.seekToEndOfFile()
            handle.write(data)
            handle.closeFile()
        } else {
            try? data.write(to: url, options: .atomic)
        }
    }
}
