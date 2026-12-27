# Architecture

```
┌──────────────────────────── UwUMail desktop app ─────────────────────────────┐
│                                                                              │
│  WebView (React UI)                           Rust process (Tauri shell)     │
│  ┌────────────────────────────┐   commands    ┌───────────────────────────┐  │
│  │ Layouts: Simple / Pro      │ ────────────▶ │ apps/desktop/src-tauri    │  │
│  │ Mail, compose, settings    │ ◀──────────── │  commands.rs, events      │  │
│  │ Calendar, contacts         │    events     └────────────┬──────────────┘  │
│  └────────────────────────────┘                            │                 │
│                                                            ▼                 │
│                                                      ┌───────────────────┐   │
│                                                      │ crates/uwumail-core│  │
│                                                      │  accounts, sync,  │   │
│                                                      │  smtp, store, fts │   │
│                                                      └──┬──────────┬─────┘   │
└─────────────────────────────────────────────────────────┼──────────┼─────────┘
                                                          │          │
                                   OS keychain ◀──────────┘          ▼
                                   (passwords, tokens)   IMAP / SMTP or JMAP servers
```

## Components

### `crates/uwumail-core` — the mail engine

Plain Rust library without any Tauri dependency, so it can be tested on its own
and reused (CLI, future sync server).

| Module | Responsibility |
| --- | --- |
| `autoconfig` | Find server settings from an address: Thunderbird ISPDB, the domain's own autoconfig, RFC 6186 SRV records, MX-based provider lookup, then educated guesses |
| `secrets` | Store passwords and OAuth refresh tokens in the OS keychain (`keyring`) |
| `oauth` | Authorization code flow with PKCE and a loopback redirect for Microsoft and Google |
| `imap` | Connect (TLS / STARTTLS), authenticate (LOGIN / XOAUTH2), list folders with special-use detection, sync, IDLE |
| `jmap` | JMAP client (RFC 8620/8621): discovery, sign-in with password or API token, method calls, blobs, EventSource push |
| `jmap_sync` | Mailboxes and emails into the store from saved states; keywords, moves, deletes and sending via EmailSubmission |
| `sync` | Per-account task: incremental header sync (CONDSTORE when available, otherwise UIDNEXT + flag window), body prefetch, change events |
| `smtp` | Send through submission (465 TLS / 587 STARTTLS), then store in the Sent folder |
| `mime` | Parse with `mail-parser`, build with `mail-builder`, sanitize HTML with `ammonia` |
| `tnef` | winmail.dat: decoded with `crates/uwumail-tnef` (copied as it is from UwUMail Server) whenever a mail is read (see [winmail.dat](#winmaildat)) |
| `threading` | Conversation grouping (Message-ID / In-Reply-To / References, Gmail thread IDs when present) |
| `store` | SQLite (WAL) with migrations and an FTS5 index for instant search |
| `contacts` | Address books over JMAP Contacts or CardDAV; recipient suggestions also learn from sent and received mail |
| `mail_images`, `image_size` | Remote pictures of mail for the reader (`uwuimg:`): fair, quick fetching, a small memory cache, and their sizes before they show |
| `ocr` | Text in a mail's pictures: limits, picture sizes, the UwUMail server's `Email/imageText` answer mapped to the app's ids, the `TextRecognizer` the platform hands in (see [Text in pictures](#text-in-pictures)) |
| `birthdays` | Birthdays and anniversaries of the contacts: the server's birthdays calendar, a local one for other mailboxes, and moving birthday events into contacts |
| `assist` | The AI assistant: the UwUMail server's (`server`), or providers called from this device (`provider`, `local`), with the prompts, answer checks, spam signals and stream parser they share (see [AI assistant](#ai-assistant)) |

The mail server is always the source of truth. The local store is a cache that
can be deleted at any time and rebuilt.

### JMAP

Each account uses either IMAP + SMTP or JMAP. Setup looks for JMAP next to the
IMAP settings (known providers such as Fastmail, the `_jmap._tcp` SRV record,
then `https://<domain | mail host | mail.<domain> | jmap.<domain>>/.well-known/jmap`)
and picks JMAP when a server answers; the account settings can switch back to
IMAP (and forth), which rebuilds the local cache.

- **Sign-in:** HTTP Basic with the password; if the server refuses it, the same
  secret is tried as a Bearer token (Fastmail API tokens).
- **Addresses:** self-hosted servers often announce a public hostname that isn't
  reachable from the client (reverse proxy, LAN). If the announced API address
  can't be reached, UwUMail uses the origin of the session URL it was given.
- **Sync:** mailboxes become folders (path = mailbox id, nesting from
  `parentId`). The first sync lists the newest 400 emails per mailbox; later
  syncs only fetch `Email/changes` since the saved state. Emails up to 2 MB are
  downloaded whole; bigger ones are stored from their headers and downloaded on
  open. An email in several mailboxes is shown in one (trash, junk, inbox,
  custom, drafts, sent, archive — first match).
- **Push:** an EventSource connection wakes the sync on every state change,
  with a check every minute when the server offers no push. On Android a
  server that announces a Web Push key (`urn:ietf:params:jmap:webpush-vapid`,
  UwUMail Server 0.14 and newer) can push through UnifiedPush instead (see
  Android below; `jmap_push.rs`, `engine/push_ops.rs`).
- **Sending:** the message is built like for SMTP, uploaded, imported into Sent
  and submitted with an explicit envelope (so Bcc works); if the submission
  fails, the Sent copy is removed.
- **Tests:** `dev/stalwart.sh` starts Stalwart with two users;
  `tests/stalwart.rs` covers setup, nested mailboxes, sending with attachments,
  push, flags in both directions, reply threading and trash.

### IMAP sync

- **How far a folder is synced** is kept per folder (`folders.synced_uid`) and moves on only once everything up to
  there is stored. A broken connection therefore fetches the rest next time, and hits of a server search don't move it.
- **One folder** the server refuses to open is skipped and logged; only a lost connection ends the run.
- **Commands** have a time limit each, and commands that would do something twice (copy, append, create, rename) are
  not repeated after a lost connection. A server without IDLE is asked at a fixed interval.
- **Sent copy:** when storing it fails, the engine tries again later while the app runs, and the draft stays until then.

### MIME limits

Every message is measured by `mime_limits` (nesting, parts, header fields, boundary searches; the same as the server's
`uwumail-store/src/mime_limits.rs`) before `mail-parser` reads it. A message beyond the limits stays in the list with a
note instead of its text.

### Settings sync

A UwUMail server keeps one settings document per login
(`urn:uwumail:jmap:settings`, UwUMail-Server `docs/jmap-settings.md`) that the
webmail and the apps share. The engine only carries it (`jmap_settings.rs`,
commands `settings_sync_accounts`, `load_user_settings`, `save_user_settings`)
and reports `settings:changed` when a push names `UserSettings`, and once push
is up. Everything else happens in the page, in two files that are identical in
UwUMail-Webmail:

- `lib/settingsSync.ts` maps settings onto keys (choices one key each, some in a
  feature's namespace such as `mail.detectEvents` and `assist.refineEvents`,
  lists one key per entry, signatures `signature:<id>`), checks values the way the server
  does, and merges: the first time lists become the union of both sides and the
  server's choices win; after that the server wins unless a change made here is
  still waiting.
- `lib/settingsSyncQueue.ts` sends changes batched after a short pause, with
  `ifInState`; on `stateMismatch` it reads, merges and sends again. Changes made
  offline wait in `localStorage` and go out on the next push, reconnect or retry.
  Keys the server refuses stay on the device.

`state/accountSync.ts` picks the account (Settings → Accounts, "Sync settings";
first account that can by default, or off), keeps signatures in the local
database and cleans the ones that come in. Device-only settings (layout,
density, swipes, motion, app lock, background, updates, workspaces) never
travel. `tests/uwumail_server.rs` runs against a local server:

```bash
# in UwUMail-Server: create a.test and mini@a.test, then serve with plain HTTP
UWUMAIL_LISTEN__PROXY=127.0.0.1:18080 … cargo run -p uwumail-server -- serve
UWUMAIL_TEST_SERVER=http://127.0.0.1:18080 UWUMAIL_TEST_LOGIN=mini@a.test \
UWUMAIL_TEST_PASSWORD=… cargo test -p uwumail-core --test integration uwumail_server:: -- --test-threads=1
```

### Contacts

Address books come from where each mailbox keeps them (`contacts/`,
`engine/contacts_ops.rs`), the same way as calendars:

- **UwUMail server:** JMAP Contacts (RFC 9610, `urn:ietf:params:jmap:contacts`,
  UwUMail-Server `docs/jmap-contacts.md`), cards as JSContact.
- **Other password mailboxes:** CardDAV (RFC 6352). The home is found like the
  calendar's (RFC 6764: `_carddavs._tcp`, `/.well-known/carddav`, principal,
  `addressbook-home-set`) or typed in under Settings → Mailboxes. The same
  `DavClient` rules hold: HTTPS only, the password only to the mailbox's own
  sites, size-limited answers. A book is read with one listing and
  `addressbook-multiget` batches, and vCards become JSContact with `calcard`.
  What JSContact has no field for stays in the card, so a change made here keeps
  what a phone put there. CardDAV can't store a default address book, so the
  default is kept on this device (`address_book_prefs`).
- **Microsoft and Google sign-ins:** none for now.

As for calendars, the search for a CardDAV server asks the mail domain's
website, so it waits until the contacts or the contact editor open
(`contacts_accounts(look: false)` answers from what is known). Opening a mail
and typing a recipient never start it. A search that found nothing is kept in the
database (`caldav_none_at`, `carddav_none_at`) for 30 days, so a mailbox without
a server doesn't offer the calendar or the contacts after every start; a CalDAV
or CardDAV address typed in under Settings, or going back to searching, forgets
it, and "Check" there searches again.

There is no local copy. Each account's books and cards are kept in memory for
five minutes, until a change made here, or until a JMAP push names
`AddressBook` or `ContactCard`; `contacts:changed` tells the page. The page gets
every card as JSContact with ids of the app (`account:remote`) and turns it into
the view's shape in `backend/contacts.ts`, kept like the webmail's. Saving sends
a JMAP patch of just what the editor changed: the server applies it over JMAP,
and over CardDAV the engine applies it to the card read just before and writes it
back with `If-Match` (without a condition when the server only has weak ETags).
"This mailbox has no calendar or address book" is remembered only when every
address answered; a server that was down is asked again. Recipient suggestions list the address books first, then
the addresses learned from mail. A contact shows the local mail from and to its
addresses (`MailboxView::Contact`), and on request what the server still has. The
vCard export (`export_contacts`) writes one file from the JSContact cards, so what
JSContact has no field for is missing in it. `tests/carddav_hostile.rs` covers discovery,
reading, writing and hostile answers against local stubs.

### Birthdays

Birthdays follow UwUMail-Server `docs/birthdays.md` (0.18.0) and look like the
webmail's (`birthdays/`, `engine/birthday_ops.rs`, `features/calendar/BirthdayImport.tsx`).

- **UwUMail server:** the server keeps a read-only calendar with a yearly event
  per birthday and anniversary (`uwuBirthdays` on the calendar). Its events
  carry `uwuBirthday` (contact, kind, label, year), from which the app works out
  the age of each year and titles like "Mia Mood (27)" in the app's language.
  With `urn:uwumail:jmap:birthdays`, `Birthdays/scan` finds birthday events in
  the other calendars and `Birthdays/import` moves them into contacts; the
  server deletes the event in the same transaction. Imports go out in parts of
  200. Reminders per contact (`uwuReminders`) are sent by the server as mail, so
  the editor offers them only for these accounts.
- **Other mailboxes (CardDAV):** the app makes a read-only calendar
  `account:uwu-birthdays` from the account's cards, only while one of them has a
  date. Its colour and whether it's shown are kept on this device
  (`calendar_prefs.color` and `hidden`); its name is the app's.
  The scan reads the CalDAV calendars itself with the server's rules (all-day and
  yearly or marked as a birthday; at most 20,000 events, 1,000 finds and 10
  contacts per find). An import writes the card first and then deletes the event
  with its ETag, so a failed delete leaves the event but never loses the date.
  There are no reminders for these accounts: nothing would send them while the
  app is closed.

Dates come from JSContact `anniversaries` (birth and wedding) and from Apple's
`X-ABDATE`; a year of 0 or 1604 or `X-APPLE-OMIT-YEAR` means "no year". A
birthday on 29 February falls on 28 February in other years. Every place that
shows a birthday shows the age: the calendar views with a cake, the event
popover with a button to the contact, the contact list and the contact page.

### Invitations

Invitations in mail follow the webmail (`features/calendar/Invitation.tsx`) and
the server's iTIP code, which `calendar/itip.rs` copies as it is.
`calendar/invite.rs` reads the first `text/calendar` part (at most 1 MiB, 50
attendees shown), decides whether the sender may say this (the organizer for
requests and cancellations, an attendee for replies; security audit WEBMAIL-2)
and writes iTIP REPLY mails. `engine/invite_ops.rs` finds the event by UID and
answers where it lives:

- **UwUMail server:** `CalendarEvent/set` of the participant's status with
  `sendSchedulingMessages`; the server mails the organizer.
- **Microsoft / Google:** the event found by `iCalUId` / `iCalUID`; Graph
  `accept` / `tentativelyAccept` / `decline`, Google a patch of the attendee's
  `responseStatus` with `sendUpdates=all`.
- **Everything else:** the event (with `SCHEDULE-AGENT=CLIENT` on the
  organizer) goes into the CalDAV calendar that has it or the default one, or
  into the read-only "Invitations" calendar on this device (`local_invites`,
  at most 2,000 events), then a `METHOD:REPLY` mail goes out over SMTP or JMAP
  submission.

SEQUENCE decides whether a mail is new, the same, an update or
outdated; outdated mails can't be answered. Mails for one date of a series are
merged into the stored series. Cancellations remove the event or add an EXDATE,
only after a click. Reply mails are shown, not applied to stored copies.

### `apps/desktop/src-tauri` — the shell

Thin layer that owns the app lifecycle: windows, tray, notifications, updater,
and the command/event bridge. Each Tauri command maps to one core function.
Long-running work (sync, IDLE) lives in core tasks that push events such as
`mail:changed` and `account:status` to the UI.

Desktop and Android share this crate; `src/lib.rs` holds the commands and
`src/desktop.rs` / `src/android.rs` (both as `platform`) what differs: tray,
updater and dialogs on desktop, the Kotlin bridge on Android.

### Android

The Android app is the same Tauri app (`tauri.android.conf.json`, package
`app.uwumail`, Android 10+). The Gradle project in `src-tauri/gen/android` is
checked in because it carries UwUMail's own Kotlin code.

- **The engine lives as long as the process**, not as long as the window:
  `UwuApplication.onCreate` starts it through `crates/uwumail-android`, and
  the Tauri window borrows it (`tauri::async_runtime::set` joins its Tokio
  runtime). That way `MailWatchService`, a foreground service with a quiet
  notification, keeps IMAP IDLE and JMAP push connected without a window.
  When Android destroys the window while the service runs, the next start
  goes through `RelaunchActivity` into a fresh process, because a web view
  can't be attached to a second activity.
- **Bridge:** Rust calls `UwuBridge.call(method, json)` and Kotlin calls
  `UwuNative.call(method, json)` — one JNI function each way, on jni 0.21
  like tao and wry (0.22 failed its class lookups on Android). Kotlin handles
  the Android Keystore (passwords), notifications with actions, shares and
  `mailto:` intents, opening files, Downloads, the APK installer and the
  system bars.
- **Sign-in with Microsoft or Google:** the browser comes back through
  `app.uwumail://oauth`. `Launch.kt` passes only that URL to
  `Engine::finish_sign_in`, which hands it to the waiting sign-in (state and
  PKCE checked there); the link itself is never logged.
- **TLS:** IMAP, SMTP, JMAP and HTTPS check certificates against Mozilla's
  root list (`uwumail_core::tls`), because Android's own check needs Java
  classes loaded before the first connection. Certificates a user installed
  on the phone aren't trusted yet.
- **Offline window:** phones keep the last 90 days complete
  (`Engine::set_offline_days`); older mail is stored with headers and a
  preview, and `Engine::search_server` finds and adds mail that never came
  down.
- **Signing:** CI builds the APK unsigned, then signs it in a separate step
  with the key in the `UWUMAIL_ANDROID_KEYSTORE_*` secrets and checks the
  pinned certificate, so newer builds install over older ones and the key is
  never around while third-party build code runs.
- **App lock:** covers the UI (dialogs close while locked); with it on,
  notifications leave out sender and subject and Recents shows no preview.
- **UnifiedPush:** with a distributor app installed (ntfy, NextPush, Sunup, …)
  and the switch under Reading on, `Push.kt` registers every JMAP account whose
  server announces a Web Push key as its own UnifiedPush instance. The engine
  makes a JMAP `PushSubscription` (RFC 8620 §7.2) for the endpoint, with the
  connector's Web Push keys (RFC 8291) and a `deviceClientId` hashed from a
  random installation id and the account, answers the server's
  `PushVerification`, renews it about daily for another week (after syncs and
  from `PushRenewJob`, a periodic job), makes it again when the server lost it
  or the verification never came, and drops it when the server's key changed.
  The connector decrypts each push; a `StateChange` naming the login's accounts
  syncs right away under a wake lock. `MailWatchService` and its notification
  stop once every account is verified this way; IMAP accounts and other JMAP
  servers keep it.

### `apps/desktop/src` — the UI

React 19, Vite, Tailwind CSS 4, TypeScript.

- `backend/` — one `Backend` interface with two implementations:
  `TauriBackend` (real engine) and `DemoBackend` (in-memory sample data).
  `pnpm dev` runs the UI in a normal browser on demo data, which keeps UI
  work fast and makes screenshots reproducible.
- `state/` — UI state (zustand) and persisted settings.
- `i18n/` — English and German strings in two i18next namespaces per
  language: `neutral` (complete) and `playful` (overrides). `useT()` picks the
  namespace for the active tone; missing playful keys fall back to neutral.
- `features/` — mail list, reader, composer, onboarding, settings,
  calendar, contacts, and `features/dates` (appointments in mail, see "Dates
  in mail"; the finder itself is `lib/dates`).
  `features/mobile` is the phone layout below 700 px: list, reader, drawer,
  swipes, pull to refresh, app lock and the Android bridge hooks.

### Mail rendering

Message HTML is sanitized in Rust, then displayed in an `<iframe sandbox>`
without script permissions and with a CSP that blocks all remote content.
"Load remote images" re-renders with images allowed for that message. "Always
load" remembers the address or the company domain (the registrable domain from
the public suffix list, never a mail provider), kept in the settings and listed
under Settings → Reading.

Even allowed, the web view never loads a remote picture from its sender: the
reader rewrites every picture address to the app's `uwuimg:` scheme (with the
message's account), and the app's CSP allows no other remote images. Rust then
fetches it (`Engine::mail_image`): through the account's UwUMail server when it
offers `urn:uwumail:jmap:remote` (the server may go through a VPN, see the
server's docs/jmap-remote.md; for an IMAP account see "Sender pictures" below for
how its server is recognised), otherwise from this device through the privacy
proxy under Settings → Reading (`socks5://…`, `http://…`) when one is set. The
same proxy carries sender-picture lookups and one-click unsubscribes; mail,
calendars and updates never take it. Until the interface has said which proxy
it wants, these requests wait rather than leave without it.

A mail's text shows at once; its remote pictures follow. The reader document
names none of them (`features/mail/remotePictures.ts`): each `<img>` starts as a
transparent SVG placeholder of the size the mail gives it, with a shimmer, and
keeps its `uwuimg:` address aside. The page then asks for the sizes
(`Backend.imageSizes`, Tauri command `image_sizes` answering over a `Channel`,
stopped by `cancel_image_sizes` when the mail closes or after 20 s;
`Engine::image_sizes`). A UwUMail server that announces `imageSizesUrl` in
`urn:uwumail:jmap:remote` tells them itself (streamed NDJSON, at most 200
addresses; for IMAP accounts on such a server through the picture login). For
every other account the app fetches the pictures (`MailImages::probe`, at most
100 per mail) and reads each size from its header (`image_size`: PNG, GIF, JPEG,
WebP, SVG `width`/`height`/`viewBox`), keeping the bytes in a memory cache (at
most 32 MB and 2000 pictures, 5 minutes) that the following `uwuimg:` requests
and dark mode read from. A picture gets its real address once its placeholder
has the real size, so nothing moves when it arrives; one with both sides in the
mail loads at once. What can't be had becomes a quiet box of its size, a
tracking pixel (at most 2×2, or no size anywhere) stays an invisible speck. A
thin bar over the mail counts them in. Own fetching is kept fair: 3.5 s to
connect, 9 s per picture, at most 8 requests at once and 3 per host, so one slow
host never holds up the rest, and a host that didn't answer is left alone for a
minute. Dark mode recolors a picture only once its real one has loaded.

### winmail.dat

Outlook and Exchange sometimes pack a mail's body, attachments and meeting into
one `application/ms-tnef` part (`winmail.dat`). The mail stays as it came; the
engine decodes the part (at most four per mail, bounded by the decoder's
limits) whenever it reads the mail, for every kind of account, since it parses
the raw message itself: the attachments inside take its place in the list, in
their order and numbered like that for opening, with the meeting first as
`invite.ics` (`text/calendar` with METHOD REQUEST, CANCEL or REPLY, shown like
any invitation; a real `text/calendar` part of the mail wins), pictures the HTML
shows by `cid:` inline, and attached messages as `.eml` files. The TNEF body is
the mail's body when the MIME has none, so the reader, the preview and search
see it. Mail stored before this was read shows the TNEF part itself; it is read
again (once per run) when it is opened and the server can be reached.

Microsoft Safe Links (`*.safelinks.protection.outlook.com/?url=…`) are shown,
opened and copied as the links they wrap (`lib/safeLinks.ts`); the preview and
the search index read them that way too.

### Dates in mail

The reader offers the appointments a mail talks about for the calendar
(`apps/desktop/src/lib/dates`, `features/dates`, ported from UwUMail on the
web 0.18.0). It runs only for an open mail that isn't a draft or filed in
junk, when some account has calendars and Settings → Reading → "Find
appointments in mail" (`detectEvents`, on by default, synced as
`mail.detectEvents`) is on.

- **Rules, on this device.** The finder reads the same sanitized markup the
  reader shows (`readableBody`) and knows German and English dates, ranges,
  weekdays, times and zones, where a mail is quoted, forwarded or just its
  footer, and a title and place near the date. Nothing leaves the device for
  this. A bar above the mail lists what lies ahead ("3 appointments found",
  put away per mail; the list lives in local storage), and the dates in the
  text get a dotted underline with a card on click, Enter or Space.
- **Picture text.** When the mail has pictures of its own (embedded or
  attached, and remote ones only once they may load for this mail), the same
  rules read the text in them: `backend.imageText(messageId, remote)` asks the
  account's UwUMail server (`Email/imageText`) or the system's text
  recognition; `unavailable` just means no picture finds.
- **The AI assistant, opt-in.** Only where `assistFeatures(accountId)` offers
  `extractEvents` for the mail's account the bar shows "Check with AI";
  `extractEvents(messageId, includeImages)` is only called on that click, or
  for every opened mail with the assistant's `assistRefineEvents` setting
  (`assist.refineEvents`, off by default). Its finds merge with the rule finds
  (`lib/dates/merge.ts`): the same appointment shows once, the assistant's
  times, title and place win, a picture only adds what the text lacked. Its
  links are kept only when they are `https`, its texts are bounded.
- **Into the calendar.** "Add to calendar" opens the calendar's own event
  editor (mounted for the whole app by `LazyCalendarDialogs`) filled in with
  title, start and end on this device's clock, all-day, place and notes that
  quote the mail with its subject and sender; the first calendar offered is
  the default one of the mail's account. Nothing is saved until the person
  saves it there.
- **Security.** The marks are inserted while the frame's document is built,
  after sanitizing, into a frame that still runs no scripts; the app listens
  to clicks through the same-origin document. A mail's own `data-uwu-date`
  attributes are removed first, so it can't bring clickable look-alikes.

### Drafts

The composer saves 2.5 seconds after the last change (at least every 15
seconds while typing) and when it closes. `Engine::save_draft` builds the
message like for sending, but keeps Bcc and a stable Message-ID, the draft
key: over IMAP it appends to the Drafts folder with `\Draft \Seen`, finds all
versions with `UID SEARCH HEADER Message-ID` and deletes all but the newest;
over JMAP it imports into the Drafts mailbox and destroys older emails with
the same `messageId` (compared on the client, because servers don't reliably
filter by that header). Sending with the key removes every version.
`open_draft` reads the saved message back, including Bcc and attachments.
Next to the server copy the composer keeps one local copy (local storage):
drafts that never reached the server come back on the next start, and on the
phone the open draft always comes back as its bar.

### Undo send

With undo send on (Settings → Writing, 10 seconds by default) the composer
hands the message to `Engine::queue_send`, which checks it can be built,
stores it in the `outbox` table and sends it when its time comes. The sender
claims the row (`claimed_at`) and `cancel_send` only takes unclaimed rows, so a
mail is either taken back or sent, never both. Queued mail survives closing
UwUMail and goes out on the next start. The result arrives as `send:done` or
`send:failed`; a failed mail is kept as a draft, or held in the outbox when
Drafts can't take it (see below).

### Send later

`Engine::send_later_info` says where a mailbox's mail sent later waits. A JMAP
mailbox whose server is a UwUMail server (`urn:uwumail:jmap:settings`) with a
`maxDelayedSend` in its submission capability gets `server`: `send_later`
imports the mail into Sent and creates an `EmailSubmission` with `sendAt`, as
the webmail does (`jmap_scheduled`). The server takes no change to a
submission but `undoStatus: canceled`, so a new time or "send now" cancels and
submits the same mail again: the cancel goes alone and must be confirmed (an
`updated` entry, or `canceled` when read again) before the new submission is
made in a request of its own, so a mail already on its way never goes twice;
a lost answer to the new submission is resolved by looking for the pending
submission of that mail. When the new submission fails the mail is put into
Drafts. Stopping moves it to Drafts as a draft; editing reads
it back for the composer (Bcc from the envelope) and destroys the server copy,
since the composer saves its own draft. The list leaves out submissions due
within a minute: those are somebody's undo window, not mail sent later.

Every other mailbox gets `local`: the mail goes into the `outbox` table with
`later = 1` (`store/send_later.rs`). One outbox task (`send_later_ops`) serves
the undo window and send later alike: it claims what is due by the wall clock
with one `UPDATE … SET claimed_at … RETURNING`, sends it, and naps until the
next entry but at most 30 seconds, so a time passed while the computer slept is
noticed soon after waking and one missed while UwUMail was closed goes on the
next start. A row leaves the outbox only once its mail went out or Drafts took
it. A later mail whose server certainly didn't take it (connect, TLS, login,
greeting, MAIL/RCPT/DATA, a 4xx answer) is put back with a new time (1, 2, 5,
10, 15, 30 minutes) before it is kept as a draft and `send:failed` fires. A
send that broke off after the message was handed over (SMTP) or whose
submission answer got lost (JMAP, `Client::call_submission`) is
`ErrorCode::MaybeSent` and never retried. Rows the person has to look at are
`held` and never go on their own: `failed` (Drafts couldn't take it either,
e.g. still offline) and `unsure` (may have gone out; also rows still claimed
when UwUMail starts, which were being sent when it stopped). They show in the
scheduled list with the reason; a new time or "send now" sends them again,
edit and stop work as usual (`send:failed` carries `held: true`). Changing the
time, sending now, stopping (held while Drafts is written, then taken out) and
editing only touch rows that are still there and not being sent, so nothing
goes twice. The engine runs while UwUMail does: in the tray on desktop, in the
foreground service on Android; iOS suspends it, so there it goes when opened.

Drafts: scheduling removes the mail's server draft like sending does, so there
is one copy and no other device sends it a second time; stopping brings it back
as a draft. Every change fires `scheduled:changed`.

### Moving, spam and blocked senders

Archive, trash, move and spam share one engine path (`Inner::move_to`) and
return every moved message with the folder it came from; the UI's "Undo"
(toast or `z`) moves them back. Spam and not spam set the `$Junk` /
`$NotJunk` keywords first where the server takes them, then move to the junk
folder or the inbox. Blocking a sender of an account on a UwUMail server puts
the address or `@domain` on that server's list over JMAP (`SenderList/get` and
`/set`, capability `urn:uwumail:jmap:senders`), so the server sorts new mail
into junk even while the app is closed. For every other account the entry
lives in `blocked_senders` on this device, and new inbox mail from it is moved
into junk during sync, before any notification. Blocking also marks the open
mail as spam.

Conversations leave out their messages in the trash, except in the trash
itself: there a conversation (id `trash:<thread>`) holds only what was trashed,
so a trashed reply shows up in the trash while the rest of its conversation
stays where it was.

Mail already in the target folder stays where it is, so trashing mail twice
never deletes it. Deleting for good is its own call, `Engine::delete_forever`,
which only touches mail lying in its account's trash; the UI asks first. An
IMAP message moved there moments ago still has a placeholder uid and is found
on the server by its Message-ID.

### Unsubscribing

The engine keeps a mail's `List-Unsubscribe` options. `Engine::unsubscribe`
sends the one-click POST (`List-Unsubscribe-Post`) itself, but only to HTTPS
URLs with a public domain and without following redirects, so a header can't
send requests into the local network. Otherwise it mails the list address from
the identity the newsletter went to, and as a last resort hands the page URL to
the app to open. A one click that was sent and refused comes back as
`OneClickFailed` with a short reason (host and status, never the link or the
server's text) and the way left (`mail` or `page`); nothing else happens until
the dialog asks again with `one_click: false`, like the webmail.

### Senders and signatures

Every mailbox can send from its own address and from identities: JMAP
mailboxes bring theirs from the server (`Identity/get`, checked every ten
minutes), and aliases can be added by hand. The engine refuses a From address
that isn't set up for that mailbox. Signatures are kept on this device per
sender address (`signatures` table); one can be the default for new mail and
one for replies. A row whose address is `@domain` is the device's signature for
all addresses of that domain, `*` the one for every domain; these never travel
with the settings sync (the server only takes signatures of one address).
Mailboxes on a UwUMail server with `urn:uwumail:jmap:signatures` keep
signatures per domain on the server instead (`SignatureSettings/get`/`set`,
`jmap_signatures.rs`); the page checks the answer field by field
(`backend/jmap/domainSignatures.ts`) and uses the webmail's rules
(`lib/domainSignatures.ts`, byte-identical). What an address sends with, first
match wins (`lib/localSignatures.ts`): its own device signatures, the server's
effective signature for addresses the server knows, the device's domain
signature, the device's one for every domain. The composer marks the inserted block with
`data-uwu-signature`, so switching the sender or picking another signature
replaces it; the marker is removed before sending.

Pictures in the HTML (`data:` URLs from signatures or pasting) become inline
parts in a `multipart/related` body with `cid:` links, because many mail
programs don't show `data:` images. Received mail works the other way round:
attachments keep their Content-ID, and the reader turns `cid:` links into blob
URLs of the cached files, which the mail frame's policy already allows.

### AI assistant

Writing help (write, rewrite with presets, adjust, translate, with a subject
proposal), summaries of a mail or a conversation, a second opinion on spam,
appointments read out of a mail, and labels. It is off until someone sets it
up, and it never acts on its own except for auto-labels, which are opt-in.

**Where it runs.** Each mailbox gets its assistant from a *scope*:

| Scope | For | What answers |
| --- | --- | --- |
| a UwUMail account's id | a JMAP account whose session has `urn:uwumail:jmap:assist` | the server (`assist::server`): every `Assist*` method with the login's own `accountId`, streamed through the session's `streamUrl` (SSE) |
| `device` | every other mailbox (IMAP, other JMAP servers) | the providers set up on this device (`assist::local` + `assist::provider`), called straight from Rust |

The page only sees scopes (`assist_scopes`) and per-mailbox features
(`assist_features {accountId}`, null hides everything). Both kinds answer in
the server's JMAP shapes with the app's own message ids; the page normalizes
them in `src/backend/assistConvert.ts`. Streamed pieces reach the page through
a Tauri channel; `assist_cancel` stops the request.

**Local providers.** OpenAI, Anthropic (API key only), Gemini, Mistral,
OpenRouter, Ollama and OpenAI-compatible servers. No ChatGPT sign-in on the
device. Keys go into the OS keychain (`assist-provider:<id>`); the page only
gets `hasKey` and the last four characters. Provider addresses must be
`https`, except `http` for Ollama and OpenAI-compatible servers on loopback or
private addresses; no logins, queries or fragments in them, and no redirects
are followed. "Test" lists the provider's models.

**Limits.** 60 s without a byte and 180 s per answer (20 s for the model
list); 1 MiB per answer body, 4 MiB per stream, 200 000 characters of text.
Mail goes to the model as quoted data, cut to 20 000 characters (4 000 for
labels), with at most 20 links. 10 providers and 30 labels on the device.
Every cut is by characters, never in the middle of one.

**Prompt injection.** The same rules as on the server: the prompts are the
server's, the mail is data between tags the mail can't close, JSON answers are
checked against their schema, a label can only be one of the person's own, and
written text is only a preview until the person clicks Insert or Replace.
Nothing is ever sent by the assistant.

**Spam check.** Facts first, as on UwUMail Server 0.22 (`assist/spam.rs` is a
copy of its `uwumail-assist` module). The facts are local signals: the
`Authentication-Results` and `X-Spam-Status` the receiving server wrote: only
headers above its intake line (the first `Received` from another host; local
hops, judged only by the IP addresses that server writes, never by a HELO,
don't count), or, on Gmail, an `Authentication-Results` right below it whose
authserv-id belongs to the host of that line. Results are read as RFC 8601
reads them (comments and quoted strings), and a From counts as authenticated
only with DMARC passing or, without a DMARC policy, a DKIM or SPF pass for its
own domain (`spam::authentic`, as on the server). Anything lower may be the sender's and counts for nothing, also
in what goes to a UwUMail server for a mail of another account. A results header with an unclosed comment
or quote or a stray `)` is believed not at all (a provider may have echoed the
sender's text into it; this also covers C6-2), and a method named twice keeps its
worse result. The sender
history counts in full only when the From is authentic, not at all when DMARC
failed or the results leave the From unaligned, and at half weight (at most 1.5
in all) when the mail carries no results; payment and urgency cues stay on
unless the known sender is also authentic (the server's M-1). Then how often
the sender wrote before and ended in junk, whether they are in the contacts, plus the
deterministic phishing checks of `phishing/` (a copy of UwUMail Server's,
change both together: lookalike, homoglyph and punycode domains against a brand list and the domains
of the contacts on this device, a display name that shows another address or
domain, link text that names another site than its link, credential requests).
`spam::assess` weighs them into a score and a band (clean to spam) that allows
only some verdicts; the schema's verdict enum holds just those. The model
answers with reasons `{text, evidence}`, `settle` moves a verdict outside the
band to the band's default (`modelVerdict` keeps the model's; on the device
"suspicious" always stays allowed), fact lines are tag-escaped like the mail, and `verify`
drops reasons whose quote isn't in the mail, that cite no listed fact, or claim
links or attachments the mail lacks (`reasonDetails`, `droppedReasons`). The
answer carries the assessment as `facts`. With a UwUMail account the server
does all of this; older servers answer without `facts` and the card shows the
old display.
Schemas go out with their properties in the order of `required`, since
providers make the model write them in that order.

#### Known limitations (security review)

Low findings of the 0.22 reviews, documented and not fixed:

- An emptied `Authentication-Results` of the receiver is skipped, so on an unusual receiver layout with several of its own results headers a sender can choose which of them counts (C6-1).
- Every device spam check downloads the whole raw message with no size check first; the 25 MiB cap applies only when parsing (`engine/assist_ops.rs`, `read_for_spam_check`).
- `sender_history` counts across all accounts, so history from account A counts for account B (`store/assist.rs`).
- `Device::effective` falls back to the first usable provider, so a provider set up only for writing also gets spam checks and labels unless another one is chosen per feature (info).
- A sender taken off a label by hand blocks that label for that From address whether or not the sender is authenticated; it can only suppress labels, never add one.
- `learn_by_hand` treats an unset `nonAiLabels` as on, `auto_label` as off.
- When the same address exists in two accounts, the composer can pick the other account's server signature (`localSignatures.ts`, `signatures.ts`).
- Two date-title regexes (`lib/dates/detect.ts`) are quadratic on long runs without spaces: at most about 1 s when opening a crafted mail.
- Device signatures for `@domain` or `*` stay after the last account on that domain is removed (info).

**Labels.** A label is a keyword on the mail (`messages.keywords`), set with
JMAP `Email/set` or IMAP `STORE +FLAGS`, the latter only where the folder's
`PERMANENTFLAGS` has `\*`. Auto-labels (device scope, opt-in) look at new
inbox mail after a sync: at most 20 mails at once and 200 per day, each with
its reason in the label log, undoable there. Mail is never moved or deleted.
The deciding is `crates/uwumail-labels`, a byte-identical copy of UwUMail
Server's crate, so the device and the server label alike (its docs/labels.md):
the eight base labels (de/en names, fixed definitions, `auto` switch, a label of
the same name adopted, a deleted one restorable with `{"base": …}`), then per
mail the label's rules, its detector or its base label's, learned senders, the
classifier and similar mails (by words), and the model only for the labels
these leave in doubt, with the facts read from the mail, hints and the person's
corrections (`label_shots`); "unsure" counts as no, the facts can rule a yes
out, a model saying yes to more than two labels is not believed, and a mail
gets at most a main label (0.8) and a second one (0.88). A label taken off a
sender's mail by hand stays off it (count −1). With the server that does this
device's AI, `AssistLabel/suggest` answers for the labels in doubt and the same
rules apply. `assist_check_overlap` warns of overlapping labels (the server's
`AssistLabel/checkOverlap`, or the crate's check on the device).

**Events.** `assist_extract_events {messageId, includeImages}` asks the
mailbox's assistant for appointments. With `includeImages` a UwUMail server
reads the pictures itself; on the device the text of the mail's embedded and
attached pictures (never remote ones) comes from `Engine::image_text` (see
[Text in pictures](#text-in-pictures)), at most 8 000 characters, as data like
the mail.

## Data locations

| Data | Where |
| --- | --- |
| Mail cache, contacts | `<app data>/uwumail.db` |
| Opened attachments (trimmed at 1 GB) | `<app data>/attachments/<message id>/` |
| Sender pictures without a UwUMail server (30 days per domain) | `<app data>/pictures/<domain>.<logo\|icon>.<ext>` |
| Passwords, OAuth refresh tokens | OS keychain, service `UwUMail` |
| AI providers, settings, labels, label log, usage (device scope) | `<app data>/uwumail.db` (`assist_*` tables) |
| AI provider keys (device scope) | OS keychain, service `UwUMail`, entry `assist-provider:<id>` |
| UI settings | WebView local storage (`uwumail.settings`) |
| Mails whose appointment bar was put away (newest 500) | WebView local storage (`uwumail.datesDismissed`) |

`<app data>` is `%APPDATA%\app.uwumail.desktop` on Windows,
`~/Library/Application Support/app.uwumail.desktop` on macOS and
`~/.local/share/app.uwumail.desktop` on Linux (from the Tauri identifier).
On Android it's the app's private data folder of `app.uwumail`; passwords are
encrypted with a key in the Android Keystore and kept in the app's private
preferences.

## Sender pictures

For company addresses the engine looks for a picture in this order: the BIMI
logo (`default._bimi.<domain>` TXT record, SVG over HTTPS), the app icon or
largest icon linked from the website, then `/favicon.ico`. It only contacts the
registrable domain (`news.mail.shop.example` → `shop.example`), over HTTPS,
without cookies or referrer, at most four domains at a time, and remembers the
result (including "nothing found") for 30 days. Addresses at mail providers
(Gmail, GMX, Outlook, …) and names without a public suffix never cause a
request, and icon links or redirects to IP addresses, `localhost` or local
names are ignored. The setting lives under Reading and is on by default.

With an account on a UwUMail server among the mailboxes, that server looks the
picture up instead (`/jmap/picture`), whichever mailbox the mail came to, and
the company never sees this device. Otherwise the lookup goes through the
privacy proxy when one is set; the BIMI record is asked of DNS directly.

Pictures are asked for per address (lowercased), like the webmail does. The
avatar first takes the own photo (a `data:` picture) of a contact that is
already loaded; no address book is loaded just for an avatar. Then the engine:
with a UwUMail server it asks the server per address, which answers with a
contact's photo or the person's own picture before a company's logo
(`X-Picture-Kind: photo|logo|icon`); its answers stay in memory for six hours
(2,000 addresses, 32 MB at most; five minutes when the server didn't answer,
with a cached company logo standing in meanwhile). With the setting off the
engine asks with `local=1` (nothing that needs another server, and from here
only the cache), and the avatar shows people's pictures only. Changed contacts
make every avatar ask again past the engine's memory. Pictures over 2 MB or
whose header claims more than 4096 × 4096 pixels are refused before anything
decodes them. SVGs (BIMI logos always are) reach the page only as `data:`
URLs, never as an asset URL of the app's own origin (audit W-35); cached raster
pictures load through the asset protocol. The contact editor's logo button asks
with `source=logo`.

That includes IMAP accounts on a UwUMail server. The server says what it is when
an IMAP connection opens (`UwUMail IMAP ready`), and only then does the engine
also sign in over JMAP, at the account's JMAP address or
`https://<imap host>/.well-known/jmap`, just to have its pictures fetched. That
sign-in lives apart from the JMAP accounts' connections, so nothing else treats
the account as a JMAP one, and one that fails is not tried again while the app
runs; other providers never see a JMAP sign-in at all.

## Server features of a UwUMail mailbox

Masked addresses (`https://www.fastmail.com/dev/maskedemail`), the own
profile picture (`urn:uwumail:jmap:profile`) and sharing calendars
(`urn:ietf:params:jmap:principals`, `shareWith` on JMAP calendars) are found
in the JMAP session of a mailbox, the same way as the assistant and domain
signatures. The engine calls them with the login it holds
(`jmap_masked.rs`, `jmap_profile.rs`, `calendar/jmap_cal.rs`,
`engine/account_ops.rs`); the page only gets the results. Every field the
page sends is checked against the server's limits first, and every answer is
read field by field with bounds (names lose control and bidi characters). A
profile picture reaches the engine as a `data:` URI the page cropped; its type
comes from its bytes (JPEG, PNG, WebP, GIF, never SVG) and only pictures come
back. Settings → Profile picture and Masked addresses show only for mailboxes
whose server offers them (`server_account_features`, 4 s per server), with a
choice of mailbox where there are several. Leaving a calendar someone shared
is `Calendar/set destroy` on it; the owner keeps it.

## Contact photos

The editor crops every picture to a square JPEG (`lib/pictures.ts`, as in the
webmail) and puts it into the card's JSContact `media`. UwUMail servers keep
it in the card, CardDAV as the vCard `PHOTO`. Microsoft Graph and Google People
keep photos apart from the contact: their cards carry the marker
`uwuRemotePhoto`, the engine takes the photo out of the patch and writes it
with `PUT/DELETE contacts/{id}/photo/$value` or
`updateContactPhoto`/`deleteContactPhoto` (`engine/photo_ops.rs`), and the
photo is fetched only when a contact opens (`contact_photo`, never for the
whole list). Google photo links are fetched without login and redirects, up
to 8 MB, and only from `*.googleusercontent.com`.

"Take photo" uses the system camera through a file input
(`accept="image/*" capture="user"`, phones only), not `getUserMedia`: no
camera permission for the web view and no live preview to build. On Android
wry's file chooser hands the camera app a file under the app's external
`Pictures/` folder (`file_paths.xml`), and the camera app needs no CAMERA
permission from UwUMail because none is declared. On iOS the web view's
picker offers "Take Photo" and asks with `NSCameraUsageDescription`
(`Info.ios.plist`). Desktops get "choose", drag and drop, and paste. The company
logo button takes the app's sender picture of the contact's address.

## Text in pictures

Some mails carry what matters only as a picture: a poster, an invitation, a
flyer with the date on it. `Engine::image_text` (command `image_text`) reads the
text in a mail's pictures so dates can be found there like in the text.

- **UwUMail accounts** (a JMAP session with `urn:uwumail:jmap:imagetext`) ask
  their server (`Email/imageText`, UwUMail-Server `docs/jmap-image-text.md`),
  which reads the pictures with Tesseract. The same request asks `Email/get`
  for the email's attachments, so the server's blob ids become the app's
  attachment ids (by Content-ID, then name and size, then position). A server
  whose OCR is off (`unavailable`) leaves the pictures to this device.
- **Every other mailbox** (IMAP, other JMAP servers) is read on this device,
  and its pictures never leave it for this. The engine takes the embedded
  (`cid:`) and attached PNG, JPEG, GIF and WebP pictures from the attachment
  cache or the message (downloaded once for all of them), and remote pictures
  only when the reader let this mail load them, fetched through
  `Engine::mail_image` like the reader's (the UwUMail server or the privacy
  proxy). The server's limits apply: at most 20 pictures, none under 64 pixels
  on a side (icons, spacers, tracking pixels), none over 10 MB or
  40 megapixels, 20 seconds a picture, 90 a mail, two pictures at a time on
  the device; the rest count in `skipped`. Results are kept in memory for the
  last 64 mails, unless a picture couldn't be fetched or read.

The recognizer is handed to the engine in `EngineOptions::recognizer` when the
app starts:

| Platform | Recognizer | Notes |
| --- | --- | --- |
| macOS, iOS | Vision `VNRecognizeTextRequest` (`crates/uwumail-ocr`, objc2) | Accurate level with language correction; the language is detected on macOS 13+ (iOS always, it needs 17); macOS 11–12 get a fixed list of Latin languages. iOS links `Vision` via `tauri.ios.conf.json`. |
| Windows | `Windows.Media.Ocr` (`crates/uwumail-ocr`, `windows` crate) | The first of the user's languages with an installed recognizer; `unavailable` when none has one. Pictures over `OcrEngine::MaxImageDimension` are shrunk first. |
| Android | ML Kit Latin text recognition from Google Play services (`PictureText.kt`, through `UwuBridge`) | The unbundled `play-services-mlkit-text-recognition`: the model comes with Play services (a few hundred KB in the APK instead of several MB per ABI for the bundled one). Without Play services the feature is `unavailable`. The picture crosses the bridge as a file in the app's cache, deleted right after. |
| Linux | none | `unavailable`: the feature stays quietly off. |

## Sign-in codes

A UwUMail server finds sign-in codes and links in incoming mail
(`urn:uwumail:jmap:verification`, UwUMail-Server `docs/jmap-verification.md`);
the app never looks for them itself. Other servers and IMAP have none.

- **Asking:** only when the session announces the capability (then it goes into
  every request's `using`). After a sync that brought or changed mail, after the
  first sync and when the earliest code ran out, `jmap_verification::fetch`
  sends `VerificationCode/query` (`{expired: false}`) with `Email/get` of the
  `verification` property in one request. Every field is checked again on the
  device (origin a host name, code 4–16 letters, digits or dashes, link `https`
  on the origin or below it, expiry at most a day after the mail came,
  `autofill` only for `source: header`). Codes of mail this device doesn't have
  are left out. `engine/verification_ops.rs` keeps them **in memory only**,
  never on disk; `Engine::verification_codes` (command `verification_codes`)
  gives the valid ones, newest first.
- **Push:** a Web Push subscription names `VerificationCode` in `types` when the
  server has the capability (existing ones get it on their next renewal); the
  pushed code itself is not trusted, it only starts a sync of that account.
- **UI:** `useVerificationCodes` (react-query) asks again on `mail:changed`,
  `mail:received`, `accounts:changed` and when the earliest code runs out; the
  code bar, the row chip and the reader hint count down on their own. `?demoCodes`
  in a dev build still shows the design with made-up codes.
- **Notifications:** a new mail with a code notifies as the code
  (`notify::code_notification`): title "Sign-in code from {sender}", body
  "482 913 · origin". With "Show sender and subject" off it is an ordinary
  hidden mail notification. The lock screen shows only the origin unless
  "Show code on the lock screen" is on (off by default).

| Platform | What the notification does |
| --- | --- |
| Android | Own notification with "Copy code" first, then "Mark as read" and "Archive". Copy goes to `NotificationActionReceiver`, which puts the code on the clipboard marked sensitive (`EXTRA_IS_SENSITIVE`) without opening UwUMail; the public (lock screen) version has the origin only, unless the setting allows the code. It goes away after 15 minutes. The texts come from the window's settings, kept in `notification-prefs.json` (`uwumail_core::notify_prefs`), so a process started by push knows them, too. Before the first window ever opened it uses the English defaults and never shows the code on the lock screen. |
| macOS, Windows, Linux | No buttons: `tauri-plugin-notification` has no actions on the desktop. The notification always shows the lock screen text (origin only by default, the whole code with the setting on); clicking opens UwUMail, where the code bar copies it. |
| iOS | No buttons either: the notification plugin has no action categories wired up yet. Same text as on the desktop; tapping opens UwUMail. |

**Autofill** (`autofill: true`) is not offered anywhere yet: the app has no
autofill mechanism (no Android `AutofillService`, no iOS one-time-code
provider), so the flag is only carried along.

## Approvals of AI assistants

A UwUMail server lets AI assistants (MCP connections) work in the mailbox, but
asks the person before they send, delete or change anything
(`urn:uwumail:jmap:mcp`, UwUMail-Server `docs/jmap-mcp.md`). Other servers and
IMAP have none of this; the app shows nothing for them.

- **Session:** `Session.mcp` is set only when the capability is in the session
  and in the own account's `accountCapabilities` (never for a shared mailbox);
  then it goes into every request's `using`. `enabled: false` means the
  assistants are switched off: approvals are still listed and can be declined,
  approving is refused.
- **Engine:** `jmap_mcp` reads `McpApproval/get` and `query` (pending ones and
  those of the last 7 days) and decides with `McpApproval/set` plus a fresh
  `get` in one request; `invalidPatch` means it no longer waits. Every text in
  `details` is cleaned of control and bidi characters and only ever shown as
  plain text, never as HTML. `engine/mcp_ops.rs` asks all JMAP accounts
  (`mcp_approvals`, 15 s each), one approval (`mcp_approval`) and decides
  (`mcp_decide`; a yes syncs the account). Nothing is stored on disk.
- **Push and notifications:** a sync looks at the approvals at the first sync
  after start and after a push named `McpApproval`; Web Push subscriptions name
  `McpApproval` and `McpApprovalRequest` in `types` (with sign-in codes; without
  them `types` is `null`, which has them anyway). The first look after start
  only learns what waits; each newer pending approval rings once
  (`ApprovalsChanged.notices`), as does an `McpApprovalRequest` push. The
  notification respects quiet hours but not a muted mailbox. Its title is
  "An AI assistant asks for your approval", its text the server's sentence, or
  "Open UwUMail to see what it wants to do." when the content is hidden.

| Platform | What the notification does |
| --- | --- |
| Android | "Look" opens UwUMail on the approval (`ACTION_OPEN_APPROVAL`, checked with the launch token); "Reject" declines it from `NotificationActionReceiver` without opening the app. The lock screen shows the title only. |
| macOS, Windows, Linux, iOS | No buttons; clicking opens UwUMail, where the banner above the list leads to the approval. |

- **UI:** `features/approvals`: `useApprovals` (react-query, read again on
  `approvals:changed`), `ApprovalsBanner` above the mail list while something
  waits, and `ApprovalsDialog` with the list and one approval: sender, every
  recipient marked known or not known, subject, the whole text, attachments
  with name and size; the mails to delete; the vacation reply; the event; the
  contact notes. "Send" (or "Approve") and "Reject", then what became of it.
- **AI drafts:** a draft with `$aiDraft` (kept as `$aidraft`) asks the server
  for its `uwuAiDraft` when it is opened (`ai_draft`): the composer and the
  reader say "Written by {name}".
- **Not for AI:** the base label `notForAI` (`$notforai`) comes with
  `AssistLabel/get`. It is never put on by itself, can't be renamed or deleted,
  and is offered wherever labels are set by hand. The engine keeps the keyword
  among a message's own keywords and lets it be set.

## Installer and updates

`apps/setup` is UwUMail's own installer, the same small Tauri app with Nyu on
Windows, macOS and Linux. It carries UwUMail inside (zstd-packed at build time
by `pnpm build:setup`, see [install.md](install.md) for the user's side) and
installs for the current user without admin rights. `--silent` does the same
without a window, which CI uses to test it.

### Windows

The payload is the UwUMail executable. There are two builds, x64 and ARM64
(`aarch64-pc-windows-msvc`, built natively on GitHub's `windows-11-arm`
runner); both install into the same place, so either replaces the other. The
key for updates is fixed when UwUMail is built: an x64 UwUMail on an ARM PC
(emulated) keeps asking for `windows-x86_64`. The WebView2 bootstrapper picks
the runtime for the system itself, and an ARM64 process finds WebView2's
registry entry under `WOW6432Node` just like an x64 one.

| What | Where |
| --- | --- |
| App and `uninstall.exe` | `%LOCALAPPDATA%\Programs\UwUMail` (changeable) |
| Shortcuts | Start menu (always, with the AppUserModelID notifications need), desktop (optional) |
| "Installed apps" entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\UwUMail` |
| Start with Windows | `HKCU\…\Run` → `UwUMail.exe --autostart` (starts hidden in the tray) |
| Default mail app | `HKCU\Software\Classes\UwUMail.mailto`, `Software\UwUMail\Capabilities`, `RegisteredApplications`, then Windows' default apps page |
| Remembered options | `HKCU\Software\UwUMail\Setup` |

The setup replaces the old NSIS installation of 0.1.0 and keeps mail data. The
uninstaller runs from a temporary copy so it can delete itself, and removes
mail data and keychain entries only if asked. Without WebView2 it offers to
download it first. `UWUMAIL_SETUP_SANDBOX=<folder>` redirects files, shortcuts
and registry keys for testing.

### macOS

One universal build for Apple chips and Intel (`universal-apple-darwin`:
Tauri builds both and joins them with `lipo`), app and setup alike. The payload is a tar of `UwUMail.app`; the download is
a `.dmg` with `UwUMail Setup.app`. Both bundles are signed ad hoc
(`codesign --sign -`): there's no Apple developer ID, and Apple chips refuse
unsigned code.

| What | Where |
| --- | --- |
| App | `~/Applications/UwUMail.app` |
| Start with the Mac | LaunchAgent `~/Library/LaunchAgents/app.uwumail.autostart.plist` → `… --autostart` |
| `mailto:` | `CFBundleURLTypes` in UwUMail's Info.plist (`Info.macos.plist`); the setup registers the app with Launch Services and calls `LSSetDefaultHandlerForURLScheme` |
| Remembered options | `~/Library/Application Support/app.uwumail.setup/setup.json` |

A LaunchAgent and not `SMAppService`: the setup has to switch autostart on for
another app, while `SMAppService` only lets an app register itself, and wants a
properly signed one. macOS may ignore or confirm the default-handler request;
the setup doesn't insist. UwUMail receives `mailto:` links as "open URL" events
(`RunEvent::Opened`), not on the command line.

### Linux

New installs come from Tauri's own `.deb` and `.rpm` (x86_64 and arm64,
package `uwumail`, system-wide in `/usr`), the AUR package `uwumail-bin`
(the `.deb`'s files, `packaging/aur/`, written by `scripts/aur.mjs`) or the
portable folder (the unpacked AppImage with a small launcher). The setup
below is no longer offered as a download; it is still built for x86_64 and
published as `UwUMail-update-linux-x64.AppImage`, because the copies it
installed before update through it.

The setup's payload is Tauri's AppImage of UwUMail, unpacked at build time and
packed as a tar: the installed app runs through its own `AppRun` without FUSE
and starts quicker.

| What | Where |
| --- | --- |
| App | `~/.local/share/uwumail/app` (the folder is private, `0700`) |
| Menu entry and icon | `~/.local/share/applications/uwumail.desktop`, `~/.local/share/icons/hicolor/*/apps/uwumail.png` |
| Command | `~/.local/bin/uwumail`, a two-line launcher for `AppRun` (only if nothing else has that name; a link would make `AppRun` look for its libraries in `~/.local/bin`) |
| Start when signing in | `~/.config/autostart/uwumail.desktop` → `… --autostart` |
| `mailto:` | `MimeType=x-scheme-handler/mailto` in the menu entry, the default in `~/.config/mimeapps.list`, plus `xdg-mime default` |
| Remembered options | `~/.local/share/uwumail/setup.json` |

Everything the setup starts gets a clean environment without the variables an
AppImage's start script sets, so UwUMail never looks for libraries in the
setup's (by then gone) AppImage and vice versa.

### How macOS and Linux install

The app is unpacked next to its place (`.UwUMail.app.new-<pid>`), checked, and
renamed into place; the old version is moved aside first and only deleted once
the new one is there. The tar can't set setuid bits or make anything writable
for others, and can't write outside its folder. Uninstalling works from the
setup's page ("Uninstall UwUMail" under Options); the folder to remove never
comes from the command line.

### Updates

The app checks `stable.json` or `beta.json` on the `updates` branch of this
repo 20 seconds after start and every six hours (`tauri-plugin-updater`,
signature checked against the public key in `tauri.conf.json`), unless "Look for
updates automatically" under About is off; then only the button asks. The loop
waits until the interface has said which, so a stored "off" holds from the
start. Android does the same with its APK feed. Each feed has
one entry per system, under Tauri's platform keys. The plugin looks for
`<os>-<arch>-<bundle>` first and then `<os>-<arch>`, where the bundle type is
patched into the program when Tauri packs it: a UwUMail from the `.deb` finds
`linux-x86_64-deb`, the unpacked AppImage the setup installed finds
`linux-x86_64`.

| Key | Release file | Name in the signature |
| --- | --- | --- |
| `windows-x86_64` | `UwUMail-windows-x64-setup.exe` | `UwUMail-Setup-<version>.exe` |
| `windows-aarch64` | `UwUMail-windows-arm64-setup.exe` | `UwUMail-Setup-<version>-arm64.exe` |
| `darwin-aarch64` | `UwUMail-update-macos-universal` | `UwUMail-Update-<version>-macos-apple-silicon` |
| `darwin-x86_64` | `UwUMail-update-macos-universal` | `UwUMail-Update-<version>-macos-intel` |
| `linux-x86_64` | `UwUMail-update-linux-x64.AppImage` | `UwUMail-Setup-<version>-x86_64.AppImage` |
| `linux-{x86_64,aarch64}-deb` | `UwUMail-linux-{x64,arm64}.deb` | `UwUMail-<version>-linux-{x86_64,aarch64}.deb` |
| `linux-{x86_64,aarch64}-rpm` | `UwUMail-linux-{x64,arm64}.rpm` | `UwUMail-<version>-linux-{x86_64,aarch64}.rpm` |

Release files carry no version, so the website can always link to the latest
one. UwUMail, however, only takes an update whose signature's trusted comment
names the versioned file of the version the feed announces
(`release_file_name` in `updates.rs`): the feed's version number isn't signed,
and without this an altered feed could pass off an older, validly signed
update as a newer one. The signature covers the bytes and that comment, not the
download address, so the release job signs a copy under the versioned name and
publishes the same bytes under the stable one (`scripts/release-feeds.mjs`).
The versioned names for the setups are what every released UwUMail expects and
never change.

On macOS the download is the setup program from inside `UwUMail Setup.app`, on
its own (and signed ad hoc on its own): one file the signature covers
completely, with nothing to unpack before it is checked. It runs fine outside
its bundle. It is universal, so both Mac keys point to the same file, signed
once under each name.

The app saves the download into its local data folder (`…/updates`, private to
the user on macOS and Linux, the file only executable by the user), shows Nyu's
hint, and either restarts into it now or on the next start (`--update
--relaunch --wait-pid`). Right before the setup runs, its signature is checked
again, and in update mode the setup refuses to replace a newer installed
version, because the version number in the feed isn't signed. On Linux the
setup AppImage unpacks itself into that private folder
(`APPIMAGE_EXTRACT_AND_RUN`, `TMPDIR`) instead of mounting with FUSE. On macOS
and Linux only a UwUMail running from where the setup installed it updates
itself through the setup.

A UwUMail from the `.deb` or `.rpm` updates through its package instead, but
only if dpkg (`/var/lib/dpkg/info/uwumail.list` lists the program) or rpm
(`rpm -qf` names `uwumail`) really installed it: the AUR package carries the
`.deb`'s program, which says "deb" inside, and pacman keeps that one up to
date. The package waits in the private updates folder until "Restart now",
which checks the signature again and runs `pkexec dpkg -i` or `pkexec rpm -U
--oldpackage` (rpm orders `0.3.0-beta.2` after `0.3.0` and would refuse the
final version otherwise), then restarts UwUMail. The plugin's own package
install isn't used: it only works on the update it just downloaded, not on one
waiting from before a restart.

## Security

See [security-audit.md](security-audit.md) for the threat model, the last audit
and accepted risks, and [SECURITY.md](../SECURITY.md) for reporting issues. In
short: mail content never runs in the app page; file access, the dangerous-file
warning and save locations are decided in Rust, not by the page; links only
open for `https`, `http` and `mailto`, with a warning when the text shows a
different site than the target. The AI assistant's keys stay in the keychain
and never reach the page or the log; what it sends and accepts is listed under
[AI assistant](#ai-assistant).

## Build and release

- Every push: typecheck, lint, unit tests, `cargo clippy`, `cargo test`
  (including integration tests against GreenMail and Stalwart), `cargo audit`
  and `pnpm audit --prod`. All actions are pinned to commit SHAs.
- Every push to `main`: the Windows setup as a workflow artifact; the
  universal macOS setup (built on `xcode-27`, installed, started, updated and
  uninstalled in a throwaway home folder there and on `macos-15-intel`), and
  for Linux x64 and arm64 the `.deb`, `.rpm` and portable folder (the `.deb`
  installed and started, the portable folder started, on Ubuntu 22.04 and
  24.04 of each processor) plus the x64 setup AppImage put through the same
  paces as the Mac setup (`.github/workflows/desktop.yml`); the signed Android
  APK with its emulator test; the unsigned iPhone IPA with its simulator test.
- Tags `vX.Y.Z` (or `vX.Y.Z-beta.N`): a GitHub release here with every file
  under a stable name (Windows and Mac setups, Linux packages and portable
  folders, the APK and the IPA the Android and iOS workflows built and tested
  for that commit, the updater's files), the update feeds on the `updates`
  branch (`scripts/release-feeds.mjs`, see `release-notes/README.md`), and the
  AUR package `uwumail-bin` (only with the `AUR_SSH_PRIVATE_KEY` secret). The branch holds nothing else and is protected
  against deletion and force pushes. When GitHub can't run the workflow,
  `pnpm release` on a Windows PC publishes the Windows setup the same way; its
  feeds then only list Windows, so Macs and Linux PCs skip that version.
- The old `MinifyX/UwUMail-Releases` repo, which 0.2.0-beta.2 and older ask for
  updates, is archived; releases no longer write to it.
