# Release notes

One file per version, named after it: `0.2.0.json`, `0.2.0-beta.1.json`. The release workflow refuses to run
without it. The text appears under "What's new" in UwUMail's update hint and on the GitHub release page.

```json
{
  "de": "- Kurze, verständliche Punkte\n- Was Leute merken, nicht wie es gebaut ist",
  "en": "- Short, plain points\n- What people notice, not how it's built"
}
```

## Releasing a version

1. Set the version in `Cargo.toml` (workspace), `apps/desktop/src-tauri/tauri.conf.json`,
   `apps/setup/src-tauri/tauri.conf.json` and the `package.json` files.
2. Add `release-notes/<version>.json`.
3. Push the release commit to `main` and wait for the desktop, Android and iOS workflows of that commit (the
   release takes their setups, APK and IPA; every commit on `main` builds to the end, also when more is merged).
4. Tag `v<version>` and push the tag. The release workflow does the rest: it takes the setups for Windows
   (x64 and ARM) and macOS (universal) and the Linux packages (x64 and arm64) that the desktop workflow built
   and tested for that commit, signs what the updater downloads, and publishes them with the APK, the unsigned IPA and
   `SHA256SUMS.txt`. Then it updates the feeds, UwUMail's own pacman repository (`uwumail-bin`,
   signed with the `PACMAN_SIGNING_KEY` secret, on the `pacman` branch) and the AUR package `uwumail-bin` (once the
   `AUR_SSH_PRIVATE_KEY` secret exists; until then the job only leaves a notice). The files, all without the
   version in their name:
   - `UwUMail-windows-x64-setup.exe`, `UwUMail-windows-arm64-setup.exe`
   - `UwUMail-macos-universal.dmg`
   - `UwUMail-linux-x64.deb`, `UwUMail-linux-arm64.deb`, `UwUMail-linux-x64.rpm`, `UwUMail-linux-arm64.rpm`
   - `UwUMail-linux-x64-portable.tar.gz`, `UwUMail-linux-arm64-portable.tar.gz`
   - `UwUMail-android.apk`, `UwUMail-ios.ipa`
   - for the in-app updater only: `UwUMail-update-macos-universal`, `UwUMail-update-linux-x64.AppImage`

   Which file is for whom is in [docs/install.md](../docs/install.md). Installed apps check that an update's
   signature names the versioned file they expect (`UwUMail-Setup-<version>.exe`, ...), so the workflow signs
   a copy under that name and publishes the same bytes under the stable one (`scripts/release-feeds.mjs`).

5. The same tag sends the store builds on their own, beside the release: TestFlight for iPhone, iPad and Mac
   (`ios.yml`, `mas.yml`, [docs/app-store.md](../docs/app-store.md)) and Google Play's internal testing
   (`play.yml`, [docs/play-store.md](../docs/play-store.md)). Its "What's new" is this file, too.

If GitHub can't run the workflow, publish the Windows setup from a PC instead: with the tag checked out,
run `pnpm release`. That publishes Windows x64 only; ARM PCs, Macs and Linux PCs then skip this version. It needs the update signing key, either as `TAURI_SIGNING_PRIVATE_KEY` +
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` or as a folder with `uwumail-update.key` and `PASSWORT.txt` in
`UWUMAIL_UPDATE_KEY_DIR`. It waits until the release and the update feed are online and checks them.

Versions with a suffix (`-beta.1`) go to the Beta channel only; plain versions go to everyone.

## For the next release

- PRM, Space and receipts are gone, so UwUMail is a mail app again. Contacts keep groups, pictures, birthdays,
  search and the editor.
- Contacts can be exported as a vCard again, one of them or a whole address book, and a contact shows the mails from
  and to its addresses.
- "File documents" in the account settings sends mails and attachments to UwUDocs, Paperless-ngx or Papra, one
  service per account. Paperless-ngx and Papra need a UwUMail Server that offers them.
- A mail is sent once, also after a double click on "Send". Every open draft is kept on the device, not only the
  last one.
- When moving, deleting or marking a mail fails, UwUMail says so and shows the list as it really is.
- An attachment that can't be read is named instead of being left out silently.
- Android: long attachment names keep their ending, and a failed download leaves no half file behind.
- A newsletter that didn't load can be tried again.
- Better keyboard focus, clearer names for screen readers and more contrast for small text, also for done mail and
  hidden folders.
- Mail no longer goes missing when the connection breaks during the first sync or while a lot of new mail arrives. One
  folder that can't be read no longer stops the others.
- If the copy of a sent mail can't be stored in "Sent", UwUMail tries again and keeps the draft until then.
- One mail that can't be loaded no longer keeps the whole conversation from opening.
- Marking, moving and deleting works with thousands of mails at once.
- Calendars and contacts stay when a server is down for a moment, and moving an entry to another calendar or address
  book leaves no second copy. Moving a Microsoft event keeps reminders, categories and formatting; events with changed
  single dates, attachments or an online meeting are not moved, UwUMail says so instead.
- Android: package, news and approval notifications keep to "Show sender and subject", too, and notification settings
  hold when UwUMail runs in the background only.
- Switching updates from Beta to Stable drops a beta that was waiting, and a damaged download is fetched again.
- The warning signs for phishing know more tricks with links and more brands.
