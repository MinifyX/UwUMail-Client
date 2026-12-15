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
  that opens it, which also says whose it is, and shows sender and subject (or "New mail" with the
  account as title), the sign-in code, the news source and so on, as the settings let it (`PushStore.shown`, like
  uwumail_core::notify: other people's texts only with "show content", cleaned and cut to 120
  characters; the code only with "code on the lock screen"; no sound for muted accounts and in
  quiet hours). The relay's own text ("New message") stays when nothing can be read. A
  verification it leaves as one file in `push-inbox/` (at most 50); the app answers it the next
  time it runs (every 30 seconds while it does).
- The background refresh stays: it is how IMAP accounts and servers without Web Push get mail.

Sender and subject come from the server itself, encrypted like everything else: the subscription
names `EmailPreview` next to `EmailDelivery`, and a server that knows it sends sender, subject and
how many came in place of `EmailDelivery` (UwUMail-Server docs/jmap-push.md). The extension shows
the sender as title, the account below and the subject as text, only with "show content"; a server
without previews still rings with "New mail". This way the extension needs no password and no
network, also while the device is locked.

## Tests

`Tests/main.swift` checks the decryption against RFC 8291's example, the shared files and what
the settings let a notification show; on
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
3. Identifiers → `app.uwumail`, `app.uwumail.notify`, `app.uwumail.widgets` and `app.uwumail.share`
   (PRM's extensions, [ios.md](ios.md)) → App Groups → pick `group.app.uwumail`.

The next CI run remakes the profiles that became invalid on the way.
