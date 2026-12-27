# Security audit — UwUMail 0.2.0-beta.1

September 2026. Scope: the whole repository at the state of the `0.2.0-beta.1` release — the mail engine
(`crates/uwumail-core`), the desktop shell (`apps/desktop/src-tauri`), the UI (`apps/desktop/src`), the Windows
installer and updater (`apps/setup`, `updates.rs`), and the build and release pipeline including the public
`MinifyX/UwUMail-Releases` repository.

This report describes weaknesses and how they were fixed. It deliberately leaves out step-by-step reproduction.
To report a new issue, see [SECURITY.md](../SECURITY.md).

## Summary

| Severity | Found | Fixed | Accepted |
| --- | --- | --- | --- |
| High | 3 | 3 | 0 |
| Medium | 8 | 8 | 0 |
| Low | 10 | 10 | 0 |
| Informational | 11 | — | 11 |

All High, Medium and Low findings are fixed in 0.2.0-beta.1. The informational items are known limits of the
current design; they are listed with the reasoning so they can be revisited.

## Threat model

UwUMail's main attacker is **whoever sends a mail**: anyone can put arbitrary HTML, headers, attachments and links
in front of the user. Secondary attackers are **the network** (open Wi-Fi, a hostile DNS resolver), **a server
the user didn't mean to trust** (redirects, autoconfig answers, sender websites), and **the release supply chain**
(GitHub Actions, the update feed). Malware already running as the same Windows user is out of scope: it can read
the user's files and keychain regardless of UwUMail.

What an attacker wants: the account password or token, other mail, files on the computer, running code, or
confirmation that an address is read.

## How UwUMail is protected (unchanged strengths)

- **Mail HTML** is sanitized in Rust (ammonia, allow-list), then rendered in an iframe without script permission.
  Remote images are blocked until the user allows them per message or sender.
- **The app page** runs under a strict Content Security Policy (`script-src 'self'`, no `object`, no forms,
  `base-uri 'none'`) with a frozen JavaScript prototype.
- **Secrets** live in the OS keychain and are never written to the database, logs or the page's storage.
- **Tauri capabilities** limit what the page may call; file access goes through the engine, not the page.
- **TLS** certificates are always verified; there is no "accept invalid certificate" switch.
- **Updates** are signed with a minisign key that is not in the repository; the public key is compiled in.
- **OAuth** uses PKCE and a random `state`; client secrets are not treated as confidential.

## Findings

### High

**H1 — Attachment previews could run a disguised web page inside the app.** *Fixed.*
Previews load cached attachments through Tauri's asset protocol. When the file type couldn't be recognized, the
protocol served the file as a web page, and the PDF preview framed whatever it was given. An HTML file named like
a PDF could therefore run as a page inside UwUMail's window, in an origin that is allowed to read other cached
attachments.
Fix: the PDF preview first checks both the served content type and the PDF file signature and shows a plain
"not a PDF" message otherwise (`previews.tsx`, `looksLikePdf`). Images, audio and video only use elements that
never execute documents.

**H2 — "Save attachment" wrote to any path the page chose.** *Fixed.*
The save command accepted a destination path from the page. Any script that ever managed to run in the page
could have written attacker-controlled content anywhere the user can write, including the Startup folder.
Fix: the engine opens the native save dialog itself and only writes where the user picked (`save_attachment` in
`lib.rs`). The page-side dialog permission was removed from the capabilities.

**H3 — Sending mail could attach arbitrary local files.** *Fixed.*
Outgoing attachments could reference a file path. A compromised page could have mailed out any readable file,
for example browser profiles or SSH keys.
Fix: attachments are only accepted as data the user added in the composer; the path variant no longer exists
(`model.rs`, `smtp.rs`).

### Medium

**M1 — The warning for dangerous files lived only in the page.** *Fixed.*
Opening an executable attachment asked for confirmation in the UI, but the open command itself ran any file.
Fix: the engine shows a native Windows warning dialog before opening a dangerous file; the page can't skip it.
The red hint in the viewer stays.

**M2 — Quoted mail in replies and forwards bypassed the mail sandbox.** *Fixed.*
Replying put the original HTML into the composer, which is part of the app page. Styles from the mail leaked
into the app, remote tracking images loaded without asking, and HTML-to-text conversion parsed the mail in the
live document.
Fix: quoted HTML goes through a strict sanitizer (`lib/safeHtml.ts`) that removes remote content, styles, forms,
media, SVG and event handlers; plain text is produced from an inert document. The sanitized composer content is
cleaned again before sending.

**M3 — A waiting update was trusted from a user-writable file.** *Fixed.*
On start, UwUMail ran the setup named in `updates/pending.json`. Any program could have edited that file to start
something else under the "UwUMail update" label.
Fix: the setup path is fixed by version, and the release signature is verified again right before the file runs.
Each download gets one attempt (`updates.rs`).

**M4 — Update feeds could offer an older release as new.** *Fixed.*
Only the setup file is signed, not the version number in the feed. An altered feed could have announced an old,
validly signed setup as a newer version and rolled the app back.
Fix: in update mode the setup refuses to replace a newer installed version (`check_not_older` in `install.rs`).

**M5 — JMAP sign-in data could follow redirects to other servers.** *Fixed.*
Session discovery re-sent the password after redirects, including to another site or from HTTPS to HTTP, and
accepted HTTPS sessions that pointed at plain-HTTP endpoints.
Fix: credentials are only re-sent within the same site and never downgraded; an HTTPS session with non-HTTPS
endpoints is refused (`jmap.rs`, `may_send_credentials`).

**M6 — Links: nothing opened, and nothing warned about misleading ones.** *Fixed.*
The opener permission had no URL scope, so every link failed. At the same time there was no defence against the
classic phishing pattern of link text showing one address while the link goes elsewhere.
Fix: the opener is scoped to `https`, `http` and `mailto`. When the visible text names a different site than the
real target, Nyu asks first and shows both addresses; ordinary links open directly (`lib/links.ts`,
`LinkWarning.tsx`).

**M7 — DLL search order for a setup started from Downloads.** *Fixed.*
Windows looks for some DLLs next to the executable first. A setup started from the Downloads folder could load a
DLL that a website had dropped there earlier.
Fix: both executables are linked so imported system DLLs load from System32 only (`/DEPENDENTLOADFLAG`), and the
setup restricts runtime DLL loading to System32 before anything else happens.

**M8 — Release pipeline: unpinned actions, unprotected feed branch, broken hand-over.** *Fixed.*
Workflows referenced third-party actions by movable tags, the feed branch of the public releases repository could
be deleted or force-pushed, and the hand-over branch didn't contain the publishing workflow, so GitHub would never
have published a release.
Fix: every action is pinned to a full commit SHA; `main` of `UwUMail-Releases` is protected against deletion and
force-pushes by a ruleset; the hand-over branch now builds on `main`; the publishing workflow validates the
version and branch name before using them.

### Low

**L1 — Line breaks in names, subjects and message ids.** *Fixed.*
These values often come from received mail (replying copies them). A line break made the mail library panic, and
in message ids could have added header lines. Fix: header values are reduced to a single line, message ids to
their allowed characters (`smtp.rs`).

**L2 — Any local program could cancel an OAuth sign-in.** *Fixed.*
The loopback listener gave up on the first request with a wrong `state`. Fix: such requests are answered and
ignored; sign-in continues until the real redirect or the timeout (`oauth.rs`).

**L3 — The composer's "insert link" accepted script URLs.** *Fixed.* Only `https`, `http` and `mailto` targets
are accepted.

**L4 — Gaps in dangerous-file detection.** *Fixed.*
The list missed several Windows types (for example `.appref-ms`, `.settingcontent-ms`, `.library-ms`, `.xll`,
`.one`, web archives and HTML pages). Names with trailing dots or spaces and right-to-left override characters
could look harmless. Fix: extended list in engine and UI, invisible direction characters removed from displayed
names, trailing dots and spaces ignored for the check.

**L5 — The mail background wrapper was added after sanitizing.** *Fixed.* The wrapper that carries a mail's body
background is now built before sanitizing, so its attributes go through ammonia too (`mime.rs`).

**L6 — Attachment files outlived their account.** *Fixed.* Removing an account or switching its protocol now
deletes the cached attachment files of its messages (`engine.rs`).

**L7 — Sender pictures could reach into the local network.** *Fixed.*
A company website's icon links or redirects could point at `localhost`, IP addresses or local names, making
UwUMail send requests to devices on the user's network. Fix: pictures only load from HTTPS URLs with a public
domain name, redirects included (`pictures.rs`, `is_public_web_url`).

**L8 — Autoconfig accepted HTTP redirects and odd domains.** *Fixed.*
Server settings decide where the password goes, but an autoconfig answer could arrive after a redirect to plain
HTTP, and the address's domain went into lookup URLs unchecked. Fix: answers must arrive over HTTPS; the domain
must be a plain host name; the address is URL-encoded (`autoconfig.rs`).

**L9 — Unencrypted connections without a warning.** *Fixed.* Manual setup with "no encryption" or an `http://`
JMAP address still works (local test servers), but shows a clear warning that the password and mail travel
readable.

**L10 — No dependency audit.** *Fixed.* CI runs `cargo audit` and `pnpm audit --prod` on every push. The audit
found one advisory (RUSTSEC-2026-0285 in rustls), fixed by updating rustls to 0.23.45.

### Informational (accepted for now)

- **I1 — Local data isn't encrypted.** The mail cache, attachments and pictures are readable by the Windows user
  and anyone with access to the disk. Recommendation for users: device encryption (BitLocker / FileVault).
- **I2 — Keychain entries are readable by the same user.** This is how Windows Credential Manager, macOS Keychain
  and Secret Service work for unprivileged apps.
- **I3 — Executables aren't code-signed yet.** Windows SmartScreen warns on first download. Update integrity
  doesn't depend on this (minisign), but first-install integrity relies on downloading from the official
  releases page. Code signing is on the roadmap.
- **I4 — The install folder is writable by the user.** That is what installing without admin rights means; a
  same-user process could replace the executable. The same applies to the short window between verifying an
  update and starting it.
- **I5 — The update feed repository can be written by its deploy key and admins.** GitHub doesn't allow limiting
  pushes to GitHub Actions on repositories owned by a personal account. Signatures (M3) and the downgrade check
  (M4) keep a tampered feed from installing anything unsigned or older.
- **I6 — Sender pictures tell the sender's website that mail arrived.** At most once per domain per 30 days, from
  the user's IP address, not per message. A domain name that resolves to a private address isn't filtered. The
  feature can be turned off under Reading.
- **I7 — Autoconfig and MX lookups use the system resolver without DNSSEC**, and Thunderbird's ISPDB learns which
  domain is being set up. Settings come from HTTPS sources only; manual setup is always possible.
- **I8 — Notifications show sender and subject**, also on the lock screen if Windows is set to allow it.
- **I9 — Unmaintained transitive crates** (`unic-*`, `proc-macro-error`, the GTK 3 crates on Linux) come in through
  Tauri's dependencies and are tracked by `cargo audit` warnings. The same notice now stands for `chrono` and
  `chrono-tz`, which the engine uses itself; neither has a known vulnerability. Only `glib` 0.18.5 has an advisory:
  RUSTSEC-2024-0429, unsound iterators in `VariantStrIter`. The fix is in 0.20, which Tauri's GTK 3 stack can't use.
  UwUMail's own code never uses it. Accepted until Tauri moves on.
- **I10 — The page can call every app command.** Script injection into the app page would mean full access to
  mail and sending. This is why mail content never runs in the app page (sandboxed frames, sanitizers, CSP), and
  why file access and warnings were moved into the engine (H2, H3, M1).
- **I11 — Addons.** *Gone.* UwUMail loads no addons; the planned addon host was dropped.

## Verification

- Unit tests for the fixes: link comparison, quoted-HTML sanitizing, credential forwarding, header line breaks,
  dangerous names, public picture URLs, autoconfig domains and update downgrades (`cargo test --workspace`,
  `pnpm test`).
- `cargo clippy -D warnings`, `cargo audit`, `pnpm audit --prod`: clean.
- The release setup was started with the DLL restrictions and went through install, update and uninstall in the
  test sandbox.
- The link warning was checked in the UI with a link whose text and target differ.

## Recommendations for later

1. Code signing for Windows and macOS (I3).
2. An opt-in encrypted local store, or at least encrypted attachment cache (I1).
3. Proxying sender pictures, or loading them only for senders the user has written to (I6).
4. A dedicated review of the addon host before it ships (I11).
5. Repeating this audit before 1.0 and after larger features (drafts on the server, multiple identities).

---

# Addendum — the Android app and changes after 0.2.0-beta.1

September 2026, after the first Android APK. Scope: everything added since the audit above — the Android app
(`apps/desktop/src-tauri/gen/android`, the JNI bridge and engine host in `crates/uwumail-android`, `android.rs`),
the phone UI (`features/mobile`, app lock, share and `mailto:` handling), the shared TLS setup
(`uwumail_core::tls`), server search and the offline window, remote-image trust per sender, and the Android build
in CI.

## Summary

| Severity | Found | Fixed | Accepted |
| --- | --- | --- | --- |
| Medium | 4 | 4 | 0 |
| Low | 8 | 8 | 0 |
| Informational | 8 | — | 8 |

## Threat model additions

On a phone two more attackers matter: **other apps on the same phone**, which can send UwUMail shares, links and
intents, and **someone holding the unlocked phone**, which is what the optional app lock is for. A phone that is
rooted or already runs malware with elevated rights is out of scope.

## Findings

### Medium

**AM1 — The app lock could be passed through open dialogs and switched off without unlocking.** *Fixed.*
Dialogs use the browser's modal `<dialog>`, which is drawn above every other element, the lock screen included.
A dialog that was open when the lock kicked in (settings, the attachment viewer) stayed usable on top of it, and
Settings turned the lock off without asking. A native yes/no question left open in the background could also be
answered past the lock.
Fix: while locked, dialogs close and reopen after unlocking (`state/lock.ts`, `Dialog.tsx`). Turning the lock off
or choosing a longer delay asks for fingerprint, face or PIN first. Native questions count as "no" when UwUMail
goes to the background. The phone's own unlock screen no longer re-locks UwUMail when it returns.

**AM2 — Sharing to UwUMail could attach UwUMail's own private files.** *Fixed.*
UwUMail reads shared files with its own permissions. A share pointing at a `file://` path or at UwUMail's own file
provider would have put the mail cache or saved attachments into a new draft, one tap away from being sent.
Fix: only `content://` files offered by other apps are accepted (`Launch.kt`).

**AM3 — App packages from mail went straight to the installer.** *Fixed.*
APK files weren't on the dangerous list, and the type claimed in the mail decided which app opened an attachment,
so an app package could also arrive named like a PDF.
Fix: on Android, app packages (`apk`, `apks`, `apkm`, `xapk`, `aab`) from mail are never opened; they can only be
saved to Downloads, and the viewer explains why. The engine refuses them by name and by type (`check_openable`),
and Android picks the app from the file name, never from the mail's claim alone (`Files.kt`). On every platform
they are now marked as dangerous.

**AM4 — The signing key was present while third-party build code ran.** *Fixed.*
CI decoded the Android signing key before the build, so every npm, Cargo and Gradle build script could have read
it. Whoever holds the key can publish an APK that installs over UwUMail.
Fix: the APK is built unsigned; a separate step signs it with Android's own tools, removes the key right away and
checks that the certificate matches UwUMail's pinned fingerprint.

### Low

**AL1 — Notifications showed who wrote and what about, with the app lock on too.** *Fixed.* With the app lock on,
notifications only say that new mail arrived and in which mailbox. All mail notifications carry a neutral version
for secure lock screens that hide sensitive content.

**AL2 — Recents showed the last screen although the app lock was on.** *Fixed.* With the app lock on, Recents
shows an empty card (Android 13 and newer). Screenshots stay allowed.

**AL3 — "Archive" worked from the lock screen.** *Fixed.* It asks to unlock the phone first; "Mark as read" still
works directly.

**AL4 — Other apps could open UwUMail at a message of their choosing.** *Fixed.* Only UwUMail's own notifications
carry a random token that opening a message requires.

**AL5 — Shared files were copied without a size limit.** *Fixed.* Copying stops at 25 MB per file, and all shared
files together have to fit that limit too, so a share can't fill storage or memory.

**AL6 — Attachment names with line breaks could reword the warning dialog.** *Fixed.* Control characters are
removed from names for display and storage, including in the "can run programs" dialog. Names that are only dots
fall back to "attachment" on Android.

**AL7 — Line breaks in a server search could end the IMAP command.** *Fixed.* Control characters in search text
become spaces before quoting (`imap.rs`).

**AL8 — Build and update supply chain.** *Fixed.* An unused certificate-check library that Gradle fetched as
`latest.release` is gone; the Gradle distribution is pinned by checksum and CI validates the checked-in wrapper
jar; the Android update client only follows HTTPS.

### Informational (accepted for now)

- **AI1 — Certificates on Android** are checked against Mozilla's root list (`uwumail_core::tls`). Certificate
  authorities installed on the phone by the user aren't trusted, and there is no revocation check.
- **AI2 — Passwords can be decrypted while the phone is locked.** Background push needs them to reconnect. They
  are encrypted with a key in the Android Keystore; app data sits in the app sandbox under Android's file-based
  encryption and is excluded from backups and device transfers.
- **AI3 — The app lock protects the screen, not the engine.** Mail keeps syncing and notifications keep arriving;
  "Mark as read" works from a notification. The lock is only as strong as the phone's fingerprint, face or PIN.
- **AI4 — Hiding the Recents preview needs Android 13.** Older phones (Android 10–12) still show it.
- **AI5 — The WebView's IPC bridge is visible to every frame.** Tauri only accepts calls carrying the key that the
  main page gets, and mail frames can't run scripts. This matters for the addon review (I11).
- **AI6 — APKs are installed by hand for now.** Integrity of updates rests on Android's rule that an update must
  carry the same signing certificate; the key backup outside CI has to live in a password manager.
- **AI7 — Remote-image trust follows the From address,** which a sender can forge. The worst case is loaded remote
  images for that mail (tracking), not running code.
- **AI8 — Shared files UwUMail may read anyway** (for example its own saves in Downloads) can still be attached by
  another app's share. The draft shows every attachment and nothing is sent without the user.

## Verification

- New unit tests: control characters in names, app packages (engine and UI), IMAP search quoting and the share size
  budget. `cargo clippy -D warnings`, `cargo test`, `pnpm test`, `cargo audit` and `pnpm audit --prod`: clean.
- In the UI, dialogs were checked to close while locked and to come back after unlocking.
- The Android CI builds, signs and checks the certificate, and the emulator test starts the app, the background
  service, HTTPS and the relaunch after swiping UwUMail away.

## Recommendations for later

1. Trust remote images only for senders whose domain authenticated the mail (DMARC pass) (AI7).
2. An opt-in to trust user-installed certificate authorities, for self-hosted servers (AI1).
3. When background push is off, bind the Keystore key to the unlocked phone (AI2).
4. Include the Android IPC bridge in the addon host review (AI5, I11).

---

# Addendum — changes since 17 September 2026

22 September 2026. Scope: everything added to the client since the Android addendum — the fixes ported from the
webmail audit (links, `mailto:`, attachments including the native question before saving dangerous files,
unsubscribing by mail, cleaning pasted mail, drafts), blocking senders on a UwUMail server, the edit dialogs,
keyboard forwarding from the mail frame and Ctrl+A bulk actions, spam from the list and as a swipe, the link
question with remembered domains, status line, redirect detection and long-press sheet (`lib/links.ts`,
`redirects.ts`, `domains.ts`), the full address details, keeping the Bcc of sent mail (`bcc_json`), and the settings
sync with a UwUMail server (`jmap_settings.rs`, `lib/settingsSync.ts`, `settingsSyncQueue.ts`,
`state/accountSync.ts`). The Tauri capabilities, CSP, attachment handling, sender pictures, autoconfig, TLS, logs and
the Android components were checked again. The Windows setup, the release scripts, the updater changes for macOS
and Linux and the iOS app were still being built and are left for their own review.

Done with Claude, like the audits above.

## Summary

| Severity | Found | Fixed | Accepted |
| --- | --- | --- | --- |
| High | 1 | 1 | 0 |
| Medium | 2 | 2 | 0 |
| Low | 8 + 6 from the webmail | 14 | 0 |
| Informational | 10 | — | 10 |

All earlier findings (H1–H3, M1–M7, L1–L10, AM1–AM4, AL1–AL8) still hold; M8 and the release pipeline weren't part
of this pass. The webmail's review of the same days ([its audit](https://github.com/MinifyX/UwUMail-Webmail)) found
issues in code both share; those that apply to the app were ported (W-13 to W-21 below).

## Threat model additions

The settings sync adds **the mail server** as a source of settings. A UwUMail server the user signs in to is trusted
with their mail, but its copy of the settings is treated like any other input: someone who took the server over
should not be able to switch the client's protections off or run code in it.

## Findings

### High

**NH1 — A Unicode space after a dangerous extension switched off the warning.** *Fixed.*
The dangerous-file check ignored trailing dots and ASCII spaces only, while the attachment cache trims every kind
of space before it writes the file. A name ending in an invisible space was therefore not flagged, but landed on
disk as a plain program and opened without the native question (M1).
Fix: the check trims the same spaces and also checks the name the file gets on disk (`attachments.rs`,
`is_dangerous`; the UI in `lib/attachments.ts` follows). Installer, theme, search-connector, add-in and Access
formats were added to the list.

### Medium

**NM1 — Attachments weren't marked as downloaded from the internet.** *Fixed.*
Browsers and other mail programs tag downloaded files with Windows' "Mark of the Web". Without it, SmartScreen,
Office's Protected View and its macro block never applied to attachments opened or saved from UwUMail, so any gap in
the dangerous list, or a click on "Open anyway", met no second line of defence.
Fix: cached attachments, saved copies and saved `.eml` files get the `Zone.Identifier` stream
(`mark_from_internet` in `attachments.rs`, `save_file` in `desktop.rs`).

**NM2 — The server's settings copy could switch protections off silently.** *Fixed.*
Every device took all synced choices from the server, including "ask before opening links" off and "always load
remote images". A server someone else controls could have removed both protections from every device at once.
Fix: those two choices only ever get stricter from the server; switching one off takes a choice on the device
itself (`holdBackWeakening` in `state/accountSync.ts`). Settings explains this under the sync account.
Accepted limit: the lists of trusted link domains and trusted senders still sync both ways, additions included, so
a server someone else controls can add an entry. Each entry only lifts the question for that one domain or sender.

### Low

**NL1 — Links reached the system as raw text.** *Fixed.* The page called the opener plugin directly; its scope only
matched the link text against a pattern and handed it on unchanged, so characters the dialog never showed (quotes,
spaces, line breaks) could reach the browser's command line. Links now go through the app's own `open_link`
command, which accepts only `https`/`http` and opens the parsed, normalized address (`links.rs`); the page lost the
opener permission.

**NL2 — Built-in object names in synced settings.** *Fixed.* Choices were recognized with an `in` check, which is
also true for names like `toString` or `__proto__`. A server could put such keys into the app's settings or stop
the sync. Only the list's own keys count now (`isChoiceKey`).

**NL3 — Link text naming a shared or public name vouched for everything beneath it.** *Fixed.* Text saying
`github.io`, `co.uk` or a storage host counted as the same site as any page under it, so such a link wasn't flagged
as going elsewhere. A name covers its subdomains only where its owner owns them (`sameSite` in `lib/links.ts`).

**NL4 — Direction controls in display names.** *Fixed.* A right-to-left override left open in a sender's name could
turn the address or the names shown next to it around. Every name in the header is isolated from its neighbours
(webmail W-21), and the address shows any such characters instead of obeying them.

**NL5 — Unsubscribing by mail to an address the dialog didn't name.** *Fixed.* The engine accepted bare host names
and IP addresses that the dialog, which names the address first, doesn't show. Both now want a dotted domain.

**NL6 — Markup dropped into the composer wasn't cleaned.** *Fixed.* A passage dragged out of a mail went into the
composer as it was, and its remote images loaded in the app page past the image blocker. The signature editor
cleaned neither pasted nor dropped markup. Both editors now clean both (`droppedHtml.ts`, shared with the webmail,
W-20).

**NL7 — Leaving during an unlock question skipped the app lock.** *Fixed.* Time in the background wasn't noted
while a fingerprint or PIN question was up (for example the check before turning the lock off). It counts now
unless UwUMail is back in front when the question is answered (`state/lock.ts`).

**NL8 — Shared files were all copied before the size budget applied.** *Fixed.* The 25 MB limit for a whole share
(AL5) was enforced after copying, so one share of many large files could fill the phone's storage. Copying stops
at the budget and at 100 files, and failed copies are removed (`Launch.kt`).

### Ported from the webmail review

The link and settings code is shared with UwUMail-Webmail; these fixes from its review apply to the app as well and
were taken over unchanged (all Low, all fixed):

- **W-13** — a link on a remembered domain that forwards to another site asks again and never offers its domain.
- **W-14** — with the question switched off, lookalike hosts and user names in front of the host still ask.
- **W-15** — common second levels under country domains (`co.ke`, `com.ng`) and more hosting platforms count as
  suffixes, so a remembered site no longer stands for a whole country suffix.
- **W-16** — the status line never truncates the registrable domain of a long address.
- **W-17** — middle clicks, dragged links and SVG links go through the question too (the frame sandbox already
  stopped them; the check no longer depends on it).
- **W-18** — the click or held key that opened the link question can't also answer it.

W-19 (inherited names in synced settings) is NL2, W-20 is NL6 and W-21 is NL4 above.

### Informational (accepted for now)

- **NI1 — Synced list entries are taken from the server as they are.** Trusted senders, remembered link domains and
  per-sender looks are one entry each. The server already knows when mail is read, a misleading link always asks,
  and every entry is visible and removable in Settings. Signatures from the server are cleaned before they are kept.
- **NI2 — Misleading-link detection reads the link's text content.** Styles can make the visible text differ from
  it. That's why every link asks by default and the question always shows the real address; with the question off,
  the detection is a best effort.
- **NI3 — "Registrable domain" is a heuristic,** not the full Public Suffix List. Remembering a domain covers all of
  its subdomains; shared hosting and storage hosts are never offered.
- **NI4 — "Also archive" when unsubscribing matches the From address,** which a sender can forge. The switch is
  visible in the dialog and the move can be undone.
- **NI5 — A Bcc line in a received mail shows in the address details.** A sender can write it, just like a forged
  To or Cc. Outgoing mail never carries Bcc, and replies don't use it.
- **NI6 — Link handling in the mail frame starts once the frame has loaded.** A click before that navigates the
  frame itself, which the sandbox (no scripts, popups, top navigation or external protocols) and the app's
  `frame-src` stop: nothing opens outside UwUMail.
- **NI10 — Switching the sync account adds this device's lists there.** Picking another account (or the automatic
  choice after the old one was removed) merges this device's trusted senders, link domains and signatures into the
  new server's copy. In the webmail that could mix two people's data in one browser (W-12); in the app all accounts
  belong to the person using the device, so the merge is intended.
- **NI7 — The main window has no navigation guard in the engine.** Nothing known can navigate it: the page's CSP
  forbids forms and scripts from elsewhere, drops from outside the window are off, and a link dragged within the
  window doesn't navigate. A guard would be a cheap extra layer once it can be tested on Android too.
- **NI8 — Android intents.** A malformed intent from another app can crash UwUMail on Android 10–12 while it reads
  the extras; the check that keeps app packages away from the installer compares the claimed type exactly; the
  main activity uses the default task affinity. None of this gets past a check today.
- **NI9 — JMAP answers have no size limit.** A hostile server can make the app use a lot of memory (the push stream
  is capped).

## What was checked and held up

- Links from mail open only after the question (or for a remembered domain): forms, `<base>`, `<meta>`, SVG and
  script URLs are removed by both sanitizers; `target=_blank` and new windows are blocked by the frame sandbox and
  the WebView; keyboard activation arrives as a click; the system's own link menu is suppressed.
- Remembered domains are never offered for disguised, plain-`http`, internationalized, IP-address, user-name or
  shared-hosting links; ports and a trailing dot don't change the domain. The dialog, status line and sheet show the
  parsed address with user names, decoded internationalized names and lookalike warnings; redirect detection only
  informs and never decides what opens.
- Signatures from the server go through the composer's cleaner and keep only embedded pictures; the page's CSP
  blocks inline scripts anyway. Oversized values are refused on both sides.
- Keys forwarded from the mail frame are the reader's own key presses; the frame runs no scripts.
- Bcc of sent mail stays in the local store only; SQL is parametrized throughout, including the `bcc_json`
  migration and the full-text search.
- Sender pictures, autoconfig, TLS verification, OAuth and logs are as described above; no secrets are logged.
- Android: only the main activity is exported; the file provider, backups, cleartext traffic, notification
  actions and the WebView settings are as in the addendum above.

## Verification

- New unit tests: Unicode spaces and new lure formats (engine and UI), the mark of the web on Windows, web links for
  the system, shared names in link text, built-in names and weakened protections from the server, direction
  controls in names, unsubscribe addresses and the app lock timer; with the webmail's tests for the ported link,
  drop and settings fixes.
- `cargo fmt --check`, `cargo clippy -D warnings` (core and app), `cargo test` (core), `pnpm typecheck`, `lint`,
  `test` and `format:check`: clean. `cargo audit`: no vulnerabilities (the unmaintained crates from I9 remain);
  `pnpm audit --prod`: clean.
- The Android change was built by CI only; it wasn't tried on a phone. That Windows honours the mark on an opened
  attachment was not tried by hand; the test checks that the stream is written.

## Recommendations for later

1. Port NM2 and NL3 to UwUMail-Webmail: NM2 lives in the app's own sync glue, NL3 in `lib/links.ts`, which is
   otherwise identical in both.
2. A navigation guard for the main window (NI7) and a size limit for JMAP answers (NI9).
3. Hardening for Android intents (NI8): catch unreadable extras, normalize claimed types, an empty task affinity.

---

# 2026-09-22 — Installer, Updater und Release

22 September 2026. Scope: UwUMail's own setup on all three desktop systems (`apps/setup`: install, update,
uninstall, the Windows registry and shortcuts, the macOS LaunchAgent and Launch Services, the Linux launcher,
menu and autostart entries and `mimeapps.list`), the updater and its hand-over (`updates.rs`), how the app takes
start arguments and `mailto:` links, the single-instance check, the build and release scripts
(`scripts/build-setup.mjs`, `release.mjs`, `release-feeds.mjs`) and the workflows (`release.yml`, `desktop.yml`,
`android.yml`, `ios.yml`, `ci.yml`), including the iOS build. The rest of the app had its own pass the same day.

Done with Claude, like the audits above.

## Summary

| Severity | Found | Fixed | Accepted |
| --- | --- | --- | --- |
| Medium | 3 | 3 | 0 |
| Low | 9 | 9 | 0 |
| Informational | 8 | — | 8 |

M3, M4, M7 and M8 from the first audit still hold; IR4 closes the gap M4 left.

## Threat model additions

Two attackers matter here beyond the sender of a mail. **The release supply chain**: every build runs thousands of
third-party build scripts (npm, Cargo, Gradle), so nothing that runs later on the same runner can be assumed
clean. **Another account on the same computer**: it can't read the user's files, but it shares `C:\`, `/tmp` and
whatever else is open to everyone. Programs already running as the same user are still out of scope (I4).

## Findings

### Medium

**IR1 — The update-signing key reached runners that had just built the app.** *Fixed.*
The Windows, macOS and Linux release builds received the updater key. The build script took it out of the
environment before building and handed it only to the signing command, but a build script that ran earlier could
leave a process behind that waits for that command on the same runner.
Fix: the builds are unsigned. A job of its own on a fresh runner signs the four files the updater downloads,
installs nothing but the Tauri CLI from the lockfile (no install scripts) and checks every signature before
uploading it (`release.yml`, job `sign`; `desktop.yml` no longer takes the key at all).

**IR2 — The Android keystore was decoded on the runner that built the APK.** *Fixed.*
AM4 moved signing into a step after the build; the same leftover-process argument as in IR1 applies within one job.
Fix: the build job uploads the unsigned APK, a separate job signs it with Android's own tools and checks the
certificate (`android.yml`).

**IR3 — An install folder outside the profile could be open to every account on the PC.** *Fixed.*
On Windows the folder can be changed. A folder created right under `C:\` (and on many other drives) inherits
permissions that let every signed-in account change files in it, so another account could have replaced UwUMail's
program or the uninstaller and had it run as the user.
Fix: the setup gives the install folder a protected permission list (the user, SYSTEM and administrators), so
nothing inherited applies any more (`system.rs`, `restrict_to_user`). Best effort on drives without permissions.

### Low

**IR4 — An older setup could still be announced as a newer version.** *Fixed.*
M4 made the setup refuse to replace a newer UwUMail. That check needs to know the installed version; on Linux it
comes from the setup's own record, and without it an older, validly signed setup would have been installed. A
refused update was also downloaded and handed over again and again.
Fix: the signature's signed comment names the file it was made for, which carries the version. UwUMail only takes
a setup whose signature names this version's file for its own system, both after the download and right before
the hand-over (`updates.rs`, `signed_for_version`).

**IR5 — macOS: the single-instance socket lay in the shared `/tmp`.** *Fixed.*
tauri-plugin-single-instance listens on a fixed name in `/tmp`. Another account on the Mac could create that socket
first; UwUMail would then quit on every start and send that account its start arguments, `mailto:` links included.
Fix: on macOS a small check of UwUMail's own keeps the socket in the user's private temporary folder, and only if
that folder really belongs to the user alone (`background.rs`, `single_instance`). Windows (session-local mutex)
and Linux (session D-Bus) keep the plugin.

**IR6 — The uninstaller's temporary copy started `cmd` and `ping` by name.** *Fixed.*
The copy runs from the temp folder, where Windows looks for a program started by name first, and cmd looks for
`ping` in its current folder. Fix: `cmd.exe` by its full System32 path, running in System32.

**IR7 — The WebView2 bootstrapper had a fixed name in the temp folder.** *Fixed.*
A file of that name, or a DLL next to it, placed there earlier would have been used. Fix: it is downloaded into a
fresh folder of its own, which is removed afterwards.

**IR8 — The Linux update setup inherited variables of the AppImage runtime.** *Fixed.*
UwUMail starts the verified setup AppImage with the runtime's extract-and-run mode. The runtime also reads
variables that point it at another image than the one just checked (`TARGET_APPIMAGE`) or keep what it unpacked.
Fix: these, `LD_PRELOAD` and everything else AppRun sets are cleared before the hand-over, as the setup does when it
starts the app.

**IR9 — Publishing only checked that a signature file existed.** *Fixed.*
A wrong key or a mix-up of files would have gone out and failed on every installed app. Fix: writing the feeds
verifies each signature against the key in `tauri.conf.json` and its file name, before the release is created
(`release-feeds.mjs`, `checkSignature`; also used by `release.mjs`).

**IR10 — The push to the old feed repository trusted the first SSH host key it saw.** *Fixed.*
Fix: GitHub's published ed25519 host key is pinned for that push.

**IR11 — Files downloaded by hand had nothing to be checked against.** *Fixed.*
Fix: every release carries `SHA256SUMS.txt`; [install.md](install.md) says how to compare.

**IR12 — The FUSE workaround in the docs unpacked the setup into the shared `/tmp`.** *Fixed.*
Fix: [install.md](install.md) points `TMPDIR` at a private folder for `--appimage-extract-and-run`.

### Informational (accepted for now)

- **IRI1 — Between checking a setup and starting it.** The signature is verified on the file that then runs by
  path; a program of the same user could swap it in that moment, just as it could replace the installed app (I4).
- **IRI2 — Signing secrets are repository secrets.** A workflow started by someone with write access, on any branch,
  could read them. Only the owner has write access today. A GitHub environment for releases, limited to `v*` tags
  and with a required reviewer, would bind the keys to releases; it needs a change in the repository settings.
- **IRI3 — The signing job still runs the Tauri CLI with the key.** It is pinned by the lockfile and installed
  without scripts; a minimal minisign signer would shrink this further.
- **IRI4 — Library variables of the user's own session apply.** `DYLD_*` on macOS (ad-hoc signed, no hardened
  runtime) and `LD_*` on Linux reach UwUMail and the setup when the user's session sets them. Only the same user can.
- **IRI5 — Download addresses in the feed aren't restricted.** The feed address itself is fixed and HTTPS-only; the
  signature decides what runs. A tampered feed could point elsewhere and learn IP addresses, but not install anything.
- **IRI6 — Permission limits of IR3.** A folder that another account created beforehand stays under that account's
  ownership, which keeps the right to change permissions; FAT drives and some network shares have none.
- **IRI7 — Unsigned platforms.** The macOS setups are signed ad hoc and not notarized, the iPhone IPA is unsigned
  (I3). Their integrity rests on GitHub's HTTPS and the checksums.
- **IRI8 — The Windows `mailto:` command line.** `"UwUMail.exe" "%1"` could get an extra argument from a link with a
  quote in it; the app only knows `--autostart` and `mailto:` links, so nothing more can be switched on that way.

## What was checked and held up

- Every update path verifies the release signature on the downloaded bytes and again on the file right before it
  runs; the setup's path is fixed by version inside a private folder (0700 on macOS and Linux, the setup itself
  0700, written with `create_new`); `pending.json` names nothing that is trusted.
- The feed address is compiled in and HTTPS-only (the updater refuses anything else in release builds); the channel
  is a local setting, not part of the settings sync. Release notes are shown as text.
- Start arguments: the setup knows `--update`, `--relaunch`, `--wait-pid`, `--silent` and `--uninstall`; on macOS
  and Linux the place to remove never comes from the command line, on Windows `--dir` only removes UwUMail's own
  file names. The app reads only `--autostart` and `mailto:` links; GTK is initialized without the command line,
  the desktop entry passes the link as one argument (`%u`), macOS delivers it as an Apple event.
- Unpacking: the app comes out of the setup itself, without setuid bits (`mask 022`, permissions not preserved),
  every entry inside the target folder, next to its place and then swapped in. Removing never follows links: the
  app folder, leftovers and data folders are removed as links if they are links.
- Launcher (`sh` single quotes), desktop entries (Desktop Entry quoting, control characters refused) and the
  LaunchAgent (XML-escaped, program arguments without a shell, 0644) are quoted correctly; `~/.local/bin/uwumail`
  only replaces a launcher of UwUMail's own; `~/.local/share/uwumail` is 0700.
- Windows: DLLs load from System32 only (M7); shortcuts, the uninstall entry, autostart and `mailto:` quote the
  program path; the setup's web view data stays in the user's temp folder.
- CI: every action is pinned to a commit; permissions are read-only except for the publishing job; no workflow puts
  `github.event` values into a script; pull requests from forks get no secrets; the release checks the APK
  certificate and takes APK and IPA only from successful runs of the same commit.

## Verification

- New unit tests: the protected install folder on Windows (`closes_the_folder_to_other_accounts`), signatures
  bound to their version (`signatures_must_name_the_version_they_were_made_for`). The signature check of the
  release scripts was tried with a throwaway key: right file, wrong name, changed bytes and another key.
- `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` for the setup and the app on Windows;
  `pnpm typecheck`, `lint`, `test` and `format:check`: clean.
- The macOS and Linux code (single-instance check, update hand-over) was built and smoke-tested by the desktop
  workflow on GitHub's runners, not on a real Mac or Linux desktop. The new signing job only runs for a release tag
  and hasn't run yet; the next release is its first test.

## Recommendations for later

1. A GitHub environment for the signing secrets, limited to release tags (IRI2).
2. A minimal minisign signer for the signing job instead of the Tauri CLI (IRI3).
3. Code signing and notarization once there is a certificate (I3, IRI7).

# 2026-12-27: Follow-up to the sync, calendar and update code

Scope: the mail engine (IMAP, JMAP, store), calendars and contacts at other providers, stored sign-ins, notifications,
the updaters and the phishing checks. Done with Claude, like the audits above. Read and tested against local servers and stubs only.

- **MIME structure without limits (high), `mime.rs` and every other caller of `mail-parser`:** a hostile message could
  end the app while it was read, again at every sync. Fixed: `mime_limits`, the server's limits, runs before every parse
  in the engine. `uwumail-labels/src/mail.rs` parses on its own but nothing in the app calls it; the server's copy leads.
- **App password for somebody else's mailbox, `engine/login_ops.rs`:** the login a server answered with was not compared
  with the account. Fixed: a sign-in for another address is refused when an account signs in again.
- **Long sign-ins in the keychain, `secrets.rs`:** replacing one in place could leave a mix of old and new parts. Fixed: the
  new parts are written first, then the marker switches.
- **Hidden sender and subject on Android, `Notifications.kt`, `notify_prefs.rs`:** some notifications ignored the
  setting, and a process started by push did not know it. Fixed: every kind checks it, and the settings are kept on disk.
- **Waiting updates, `uwumail-android/src/updates.rs`, `src-tauri/src/updates.rs`:** a damaged download stayed in the way
  and a waiting beta survived the change to Stable. Fixed: the digest is compared before installing, a damaged file is
  fetched again, and Stable drops the beta. Signature checks are unchanged.
- **Phishing checks, `phishing/`:** link addresses in unusual spelling were not recognised, tags inside a word hid the
  site a link text names, and with a text and an HTML version only the text was read for cues. Fixed, with the server's
  current brand list and cues. The splitting of link texts is still open in the server's `html.rs`.

Not checked: real Microsoft, Google and Apple accounts and services, and phones.
