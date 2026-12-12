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
{"accounts":{"a":{"name":"x@example.org","key":"\(other)","auth":"\(rfcAuth)"},
 "b":{"name":"me@example.org","key":"\(rfcKey)","auth":"\(rfcAuth)"}}}
"""
try Data(json.utf8).write(to: dir.appendingPathComponent("push.json"))
let store = PushStore.load(from: dir)!
let (account, _) = store.open(message)!
precondition(account.id == "b" && account.name == "me@example.org")
store.leaveForApp(account: account, message: Data(#"{"@type":"PushVerification"}"#.utf8))
store.leaveForApp(account: account, message: Data("{}".utf8))
let inbox = try String(contentsOf: dir.appendingPathComponent("push-inbox.jsonl"), encoding: .utf8)
precondition(inbox.split(separator: "\n").count == 2, inbox)
print("ok")
