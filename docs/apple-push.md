# New mail through Apple's push service

On the iPhone, the iPad and in the Mac App Store build, JMAP accounts on servers that push over
Web Push (UwUMail Server 0.14 and newer) get new mail through Apple's push service (APNs), the
way Android gets it through UnifiedPush. Apple only takes pushes for UwUMail signed with
UwUMail's own key, which no self-hosted server has, so
[UwUPush Relay](https://github.com/MinifyX/UwUPush-Relay) stands in between, at
`https://push.minifyx.de`. To the mail server it is an ordinary Web Push service.

```
app    ── APNs token + server's VAPID key ──▶ relay ──▶ endpoint
app    ── PushSubscription/set {endpoint, keys, types} ──▶ mail server
server ── Web Push, encrypted for the device ──▶ relay ──▶ APNs ──▶ notification extension
```

- `src-tauri/src/apple_push.rs` gets the token (a method added to the app delegate), makes a
  Web Push key pair per account, asks the relay for an endpoint and subscribes the server through
  the engine like on Android, with `alerts_only`: only `EmailDelivery`, `CalendarAlert` and, where
  the server has them, sign-in codes, approvals and news. Apple shows every push, so changes that
  aren't worth a notification are never asked for.
- The keys and the account names are in `push.json` in the app group (`group.app.uwumail` on
  iOS, `7N8YX2CL7J.app.uwumail` on the Mac), never the mail passwords, together with the
  notification settings the extension follows (`prefs`: show content, code on the lock screen,
  news, muted accounts, quiet hours; rewritten when they change). The file is kept out of
  backups; a restored device makes new keys. On the Mac, other unsandboxed programs of the same
  user can read the group container: accepted, the keys only open pushes, never mail.
- An account the server took the subscription for (`subscribed` in `push.json`) rings through
  the push alone: desktop.rs and ios.rs show no notification of their own for its mail, news
  and approvals, so nothing comes twice.
- `src-tauri/apple/NotificationService` is the notification service extension (Swift, built by
  `scripts/apple-notify-ext.sh`, no Xcode project). It decrypts the push (RFC 8291) with the key
  that opens it, which also says whose it is, and shows "New mail" with the account as title, the
  sign-in code, the news source and so on, as the settings let it (`PushStore.shown`, like
  uwumail_core::notify: other people's texts only with "show content", cleaned and cut to 120
  characters; the code only with "code on the lock screen"; no sound for muted accounts and in
  quiet hours). The relay's own text ("New message") stays when nothing can be read. A
  verification it leaves as one file in `push-inbox/` (at most 50); the app answers it the next
  time it runs (every 30 seconds while it does).
- The background refresh stays: it is how IMAP accounts and servers without Web Push get mail.

- Sender and subject: for an `EmailDelivery` push, with "Show sender and subject" on and the
  account not muted (`PushStore.wantsMail`), the extension asks the account's server itself for
  the newest mail in the inbox (`Email/query` + `Email/get`: from, subject, preview, receivedAt,
  keywords, and `verification` where the server finds sign-in codes). Only an unread mail received
  in the last ten minutes counts; the notification then reads sender (title), account (subtitle)
  and subject, cleaned like the other texts. A mail with a sign-in code says only "New sign-in
  code" unless "code on the lock screen" is on. Five seconds at most, 64 KiB at most, status 200,
  no redirects, no cookies; whatever fails leaves "New mail". The "Show sender and subject"
  switch is what turns it off; no setting of its own.
- The login for that comes from apple_push.rs (`keep_access`, `Engine::push_access`): API address
  (https only), JMAP account, inbox id and the `Authorization` header the server took, one
  Keychain item per account (service `app.uwumail.push`) in the group
  `7N8YX2CL7J.app.uwumail.push`, readable after the first unlock. The app has it as its second
  `keychain-access-groups` entry (its own items stay in the first), the extension as its only
  one (scripts/ios-sign.sh, scripts/build-mas.mjs). The item is rewritten on every registration
  round and removed with the account. Never in `push.json`.

## Tests

`Tests/main.swift` checks the decryption against RFC 8291's example, the shared files, what
the settings let a notification show, and the request for the newest mail and reading its answer;
on
Linux with swift-crypto:

```bash
dir=$(mktemp -d) && mkdir -p "$dir/Sources/Run"
cp apps/desktop/src-tauri/apple/NotificationService/{WebPush,PushStore}.swift \
   apps/desktop/src-tauri/apple/NotificationService/Tests/main.swift "$dir/Sources/Run/"
cp apps/desktop/src-tauri/apple/NotificationService/Tests/Package.swift.txt "$dir/Package.swift"
docker run --rm -v "$dir":/w -w /w swift:6.0 swift run -q
```

## Once, in the developer portal

The API (`node scripts/asc.mjs bundle`) registers `app.uwumail.notify` and switches on Push and
App Groups; three things it can't do:

1. Keys → new key with "Apple Push Notifications service (APNs)": the `.p8` goes to the relay
   (`APNS_KEY_FILE`, `APNS_KEY_ID`, team `7N8YX2CL7J`).
2. Identifiers → App Groups → `group.app.uwumail`.
3. Identifiers → `app.uwumail` and `app.uwumail.notify` → App Groups → pick `group.app.uwumail`.

The next CI run remakes the profiles that became invalid on the way.
