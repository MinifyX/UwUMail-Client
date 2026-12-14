# The native app on macOS

What the Tauri app does around its window on the Mac, the native app does with AppKit itself
(`src/macos.rs`, through objc2), so it can take the Tauri app's place.

## Around the window

- **Menu bar:** UwUMail (About, check for updates, Settings ⌘,, Services, hide, quit ⌘Q),
  Ablage (Neue E-Mail ⌘N, close ⌘W), Bearbeiten (AppKit's undo, cut, copy, paste, select all,
  Mails durchsuchen ⌘F), Darstellung (Mail ⌘1, Kalender ⌘2, Kontakte ⌘3, Assistent ⌘4, full
  screen ⌃⌘F), Postfach (Neue E-Mails abrufen ⇧⌘N, the unified places), E-Mail (Antworten ⌘R,
  Allen antworten ⇧⌘R, Weiterleiten ⇧⌘F, archive, delete, move, label, snooze, spam, flag,
  unread), Fenster, Hilfe. The same menus and keys as the Tauri app (`useMacShell.ts`): every key
  carries ⌘, so none is taken from a text field, and the page's single keys stay. The edit items
  are AppKit's own actions: they reach the mail's web view (copy from a mail); where nothing
  answers them they stay grey and the key goes on to the page (⌘A in the list).
- **Menu bar icon** (right): open UwUMail, get new mail, quit.
- **Dock:** the inbox's unread count as the badge. Closing the window only hides it; UwUMail
  keeps fetching mail and stays in the Dock and the menu bar. A click on the Dock icon brings the
  window back (Apple event `rapp`), ⌘Q or "Beenden" quits.
- **Notifications:** new mail while UwUMail isn't in front, one notification per account that
  every new mail replaces until UwUMail is looked at again; a mail with a sign-in code gets its
  own. Texts from `uwumail_core::notify`, delivered as `NSUserNotification` (as the Tauri app;
  no permission prompt). A click brings the window.
- **mailto:** `CFBundleURLTypes` in the Info.plist; the link arrives as the Apple event `GURL`,
  also the one UwUMail was started for. Until the composer is in (native/composer) it only says
  so.
- **Keychain:** the passwords are the app's own items through `keyring` (apple-native), the same
  as the Tauri app's, as long as the bundle ID stays `app.uwumail.desktop`.
- **Opening links and files:** `NSWorkspace`, which also works in the App Store's sandbox.

All of it goes to the page as a `shell::Command` on Slint's event loop, never straight in.

## The app bundle

```bash
apps/native/scripts/macos-app.sh                      # UwUMail.app for this Mac
apps/native/scripts/macos-app.sh --universal --dmg    # Apple chip and Intel, plus a disk image
UWUMAIL_BUNDLE_ID=app.uwumail.nativetest apps/native/scripts/macos-app.sh   # next to the real one
```

The bundle is laid out as the Tauri app's: bundle ID `app.uwumail.desktop`, program
`Contents/MacOS/uwumail-desktop`, minimum macOS 11. UwUMail's setup installs it to
`~/Applications/UwUMail.app` and its LaunchAgent starts that program, so switching the setup over
is only `UWUMAIL_SETUP_PAYLOAD=target/macos-native/UwUMail.app` when the setup is built
(`scripts/build-setup.mjs`). Signed ad hoc like the Tauri app's (no Developer ID, docs/install.md);
`MACOS_SIGN_IDENTITY` signs with a certificate and the hardened runtime instead.

## Updates

`src/updates.rs` reads the same signed feed as the Tauri app (`updates` branch), checks the
setup against the same release key and that the signature names this version's file, keeps it in
`~/Library/Application Support/app.uwumail.desktop/updates` and hands over to the setup
(`--update --wait-pid <pid> --relaunch`) on the next start or from the app menu ("Neu starten und
auf … aktualisieren"; the toast says the same). Only a UwUMail the setup installed updates itself;
a debug build never does. The release workflow needs no change: the setups it publishes install
whichever app they carry.

## Mac App Store

```bash
node scripts/build-mas.mjs --native                   # build and check, unsigned
node scripts/build-mas.mjs --sign target/macos-native-mas/UwUMail.app   # sign, package
```

`--store` builds without the updater (feature `self-update` off; build-mas.mjs checks the feed's
address isn't in the program), bundle ID `app.uwumail`, the privacy manifest and
`ITSAppUsesNonExemptEncryption`. Signing, entitlements (sandbox, network, user-selected files),
profiles and the notification extension are the Tauri build's, unchanged (docs/app-store.md).

Still open for the store build:

- Push through Apple (`apple_push.rs` in the Tauri app): registering for remote notifications
  needs the app delegate, which winit owns. Until then new mail rings while UwUMail runs.
- Saving an attachment writes to `~/Downloads`, which the sandbox doesn't allow without the
  Downloads entitlement; the Tauri build asks with the save panel instead.
- Default mail app and opening at login (`macos_system.rs`) belong to the settings page.

## Trying it

`cargo run -p uwumail-native` starts outside a bundle: menus, Dock badge and the window all work,
but macOS shows no notifications and sends no `mailto:` links to a program without a bundle.
For those, build the bundle with a test ID and open it:

```bash
UWUMAIL_BUNDLE_ID=app.uwumail.nativetest apps/native/scripts/macos-app.sh --out target/uwu-test
open target/uwu-test/UwUMail.app
open -a target/uwu-test/UwUMail.app "mailto:ada@example.com?subject=Hallo"
```
