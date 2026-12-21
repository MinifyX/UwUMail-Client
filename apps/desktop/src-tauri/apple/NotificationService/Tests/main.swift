import Foundation
let message = Data(base64url: "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN")!
// RFC 8291's example keys, not secrets.
let rfcKey = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94"  // gitleaks:allow
let rfcAuth = "BTBZMqHH6r4Tts7J_aSIgg"  // gitleaks:allow
let key = Data(base64url: rfcKey)!
let auth = Data(base64url: rfcAuth)!
let plain = try WebPush.decrypt(message, privateKey: key, auth: auth)
precondition(String(decoding: plain, as: UTF8.self) == "When I grow up, I want to be a watermelon")
var wrong = auth; wrong[0] ^= 1
precondition((try? WebPush.decrypt(message, privateKey: key, auth: wrong)) == nil)
// PushStore: the account whose key opens it, and the inbox for the app.
let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
let other = Data(repeating: 7, count: 32).base64EncodedString()
let json = """
{"prefs":{"showContent":true,"news":true,"muted":[],"quiet":null},"accounts":{"a":{"name":"x@example.org","key":"\(other)","auth":"\(rfcAuth)"},
 "b":{"name":"me@example.org","key":"\(rfcKey)","auth":"\(rfcAuth)"}}}
"""
try Data(json.utf8).write(to: dir.appendingPathComponent("push.json"))
let store = PushStore.load(from: dir)!
let (account, _) = store.open(message)!
precondition(account.id == "b" && account.name == "me@example.org")
store.leaveForApp(account: account, message: Data(#"{"@type":"PushVerification"}"#.utf8))
store.leaveForApp(account: account, message: Data("{}".utf8))
let inbox = try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("push-inbox").path)
precondition(inbox.count == 2 && inbox.allSatisfy { $0.hasSuffix(".json") }, "\(inbox)")
// What the lock screen shows, as the settings let it.
let code: [String: Any] = ["@type": "VerificationCode", "verification": ["code": "123456"]]
var hidden = store
precondition(store.shown(code, for: account) == .init(key: "PUSH_CODE"), "code only with codeOnLockScreen")
hidden.prefs.codeOnLockScreen = true
precondition(hidden.shown(code, for: account) == .init(key: "PUSH_CODE_IS", argument: "123456"))
hidden.prefs.showContent = false
precondition(hidden.shown(code, for: account) == .init(key: "PUSH_CODE"))
let news: [String: Any] = ["@type": "NewsNotification", "title": "Feed\u{202E}\nName"]
precondition(store.shown(news, for: account) == .init(key: "PUSH_NEWS_FROM", argument: "Feed Name"))
precondition(hidden.shown(news, for: account) == .init(key: "PUSH_NEWS"))
let reminder: [String: Any] = ["@type": "SpaceReminder", "spaceTaskId": "st4", "title": "Zahnarzt"]
precondition(store.shown(reminder, for: account) == .init(key: "PUSH_REMINDER_IS", argument: "Zahnarzt"))
precondition(hidden.shown(reminder, for: account) == .init(key: "PUSH_REMINDER"))
let review: [String: Any] = ["@type": "SpaceReview", "date": "2026-12-21", "done": ["Steuer"], "doneCount": 1, "left": 2]
precondition(store.shown(review, for: account) == .init(key: "PUSH_REVIEW"))
let yearReview: [String: Any] = ["@type": "SpaceYearReview", "year": 2026]
precondition(store.shown(yearReview, for: account) == .init(key: "PUSH_YEAR_REVIEW"))
let approval: [String: Any] = ["@type": "McpApprovalRequest", "summary": String(repeating: "x", count: 500)]
precondition(store.shown(approval, for: account).argument?.count == 120)
precondition(hidden.shown(approval, for: account) == .init(key: "PUSH_APPROVAL"))
// Sender and subject only with "show content".
let preview: [String: Any] = [
    "@type": "EmailPreview", "count": 3, "subject": "Wochen\nplan", "from": ["name": "", "email": "nyu@example.net"],
]
precondition(store.shown(preview, for: account) == .init(key: "%@", argument: "Wochen plan · +2", title: "nyu@example.net"))
precondition(hidden.shown(preview, for: account) == .init(key: "PUSH_NEW_MAIL"))
let bare: [String: Any] = ["@type": "EmailPreview", "from": ["name": "Nyu"]]
precondition(store.shown(bare, for: account) == .init(key: "PUSH_NO_SUBJECT", title: "Nyu"))
// Muted accounts and quiet hours ring without sound.
let mail: [String: Any] = ["@type": "StateChange"]
precondition(store.shown(mail, for: account) == .init(key: "PUSH_NEW_MAIL"))
hidden.prefs.muted = ["b"]
precondition(hidden.shown(mail, for: account).quiet)
var night = store
night.prefs.quiet = (from: 22 * 60, to: 7 * 60, days: 0b1111111)
let late = Calendar.current.date(bySettingHour: 23, minute: 0, second: 0, of: Date())!
let noon = Calendar.current.date(bySettingHour: 12, minute: 0, second: 0, of: Date())!
precondition(night.shown(mail, for: account, at: late).quiet && !night.shown(mail, for: account, at: noon).quiet)
precondition(!night.shown(reminder, for: account, at: late).quiet, "a reminder rings in quiet hours")
print("ok")
