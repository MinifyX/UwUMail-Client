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
let approval: [String: Any] = ["@type": "McpApprovalRequest", "summary": String(repeating: "x", count: 500)]
precondition(store.shown(approval, for: account).argument?.count == 120)
precondition(hidden.shown(approval, for: account) == .init(key: "PUSH_APPROVAL"))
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
// Sender and subject of new mail: only for mail, with "show content", not for a muted account.
let delivery: [String: Any] = ["@type": "StateChange", "changed": ["a1": ["Email": "s2", "EmailDelivery": "s2"]]]
precondition(store.wantsMail(delivery, for: account) && !store.wantsMail(mail, for: account))
precondition(!store.wantsMail(code, for: account))
var muted = store
muted.prefs.muted = ["b"]
precondition(!muted.wantsMail(delivery, for: account))
var closed = store
closed.prefs.showContent = false
precondition(!closed.wantsMail(delivery, for: account))
// The request: https only, the codes only where the server finds them.
let access: [String: Any] = [
    "api": "https://mail.example.com/jmap/", "account": "u1", "inbox": "m1", "auth": "Basic eDp5", "codes": true,
]
let ask = PushStore.newestMailRequest(access)!
precondition(ask.url.absoluteString == "https://mail.example.com/jmap/" && ask.auth == "Basic eDp5")
let sent = try JSONSerialization.jsonObject(with: ask.body) as! [String: Any]
precondition((sent["using"] as! [String]).contains("urn:uwumail:jmap:verification"))
let calls = sent["methodCalls"] as! [[Any]]
precondition(calls.map { $0[0] as! String } == ["Email/query", "Email/get"])
precondition(((calls[0][1] as! [String: Any])["filter"] as! [String: String]) == ["inMailbox": "m1"])
precondition(((calls[1][1] as! [String: Any])["properties"] as! [String]).contains("verification"))
var plainServer = access
plainServer["codes"] = false
let plainSent = try JSONSerialization.jsonObject(with: PushStore.newestMailRequest(plainServer)!.body) as! [String: Any]
precondition(!(plainSent["using"] as! [String]).contains("urn:uwumail:jmap:verification"))
for api in ["http://mail.example.com/jmap/", "https://", "file:///etc/passwd", "mail.example.com"] {
    var bad = access
    bad["api"] = api
    precondition(PushStore.newestMailRequest(bad) == nil, api)
}
precondition(PushStore.newestMailRequest(["api": "https://mail.example.com/"]) == nil)
// The answer: the newest mail when it is new, cleaned and cut like other texts.
let now = ISO8601DateFormatter().date(from: "2026-12-12T10:05:00Z")!
func answer(_ email: [String: Any]) -> Data {
    let list: [String: Any] = ["accountId": "u1", "list": [email], "notFound": []]
    let query: [String: Any] = ["ids": ["e1"]]
    let json: [String: Any] = ["methodResponses": [["Email/query", query, "0"], ["Email/get", list, "1"]]]
    return try! JSONSerialization.data(withJSONObject: json)
}
let fresh: [String: Any] = [
    "id": "e1", "receivedAt": "2026-12-12T10:04:30Z", "keywords": [:] as [String: Any],
    "from": [["name": "Shop\u{202E}\n Team", "email": "shop@example.com"]],
    "subject": "Deine Bestellung", "preview": "Hallo", "verification": NSNull(),
]
precondition(PushStore.newestMail(in: answer(fresh), now: now) == .init(sender: "Shop Team", text: "Deine Bestellung"))
var bare = fresh
bare["from"] = [["name": NSNull(), "email": "shop@example.com"]]
bare["subject"] = " "
bare["receivedAt"] = "2026-12-12T10:04:30.250Z"
precondition(PushStore.newestMail(in: answer(bare), now: now) == .init(sender: "shop@example.com", text: "Hallo"))
var read = fresh
read["keywords"] = ["$seen": true]
precondition(PushStore.newestMail(in: answer(read), now: now) == nil, "already read")
var old = fresh
old["receivedAt"] = "2026-12-12T09:00:00Z"
precondition(PushStore.newestMail(in: answer(old), now: now) == nil, "not the one just delivered")
precondition(PushStore.newestMail(in: Data(#"{"methodResponses":[["error",{"type":"invalidArguments"},"0"]]}"#.utf8), now: now) == nil)
var huge = fresh
huge["preview"] = String(repeating: "x", count: PushStore.maxAnswer)
precondition(PushStore.newestMail(in: answer(huge), now: now) == nil, "too big")
// A mail with a sign-in code shows the code only where the settings let it.
var coded = fresh
coded["verification"] = ["kind": "otp", "code": "123456"]
let codeMail = PushStore.newestMail(in: answer(coded), now: now)!
precondition(codeMail.code)
precondition(store.shown(codeMail) == .init(key: "PUSH_CODE"))
var lockScreen = store
lockScreen.prefs.codeOnLockScreen = true
precondition(lockScreen.shown(codeMail) == .init(key: "PUSH_TEXT", argument: "Deine Bestellung"))
precondition(store.shown(PushStore.Mail(sender: "x", text: nil)) == .init(key: "PUSH_NEW_MAIL"))
print("ok")
