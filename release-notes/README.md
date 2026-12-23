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

- de: Konten verbinden sich sofort neu, wenn du das Fenster nach vorn holst (auch unter Windows, nicht nur nach dem Minimieren).
- en: Accounts reconnect right away when you bring the window to the front (on Windows too, not only after minimizing).
- de: Mails und Anhänge lassen sich in UwUDocs ablegen („In UwUDocs ablegen“ im Mail-Menü und in der Anhang-Ansicht). Verbinden mit dem Kopplungscode aus UwUDocs unter Einstellungen › Postfächer; erkannte Belege können automatisch abgelegt werden. Braucht einen UwUMail-Server, der das kann.
- en: Mails and attachments can be filed in UwUDocs ("File in UwUDocs" in the mail menu and the attachment viewer). Connect with the pairing code from UwUDocs under Settings › Mailboxes; recognised receipts can be filed automatically. Needs a UwUMail server that supports it.
- de: Aus „Belege“ wird am Computer „Dokumente“: nach der Anmeldung bei UwUDocs (einmal je Postfach, Passwort wird nicht gespeichert) stehen deine UwUDocs-Dokumente mit in der Liste, zum Ansehen, Herunterladen, Öffnen in UwUDocs, Löschen und Einsortieren. Belege in UwUDocs sind markiert, „Nicht in UwUDocs“ zeigt den Rest, einzeln oder ausgewählt ablegen. Braucht einen UwUMail-Server neuer als 0.58.
- en: On computers, "Receipts" becomes "Documents": once you log in to UwUDocs (once per mailbox, the password isn't stored) your UwUDocs documents are in the list too, to view, download, open in UwUDocs, delete and sort into areas. Receipts in UwUDocs are marked, "Not in UwUDocs" shows the rest, to file one by one or as a selection. Needs a UwUMail Server newer than 0.58.
- de: Kontakte mit PRM auf dem Handy: iPhone-Widget und Steuerelement „Gerade gesprochen“, Kurzbefehl „Kontakt mit … festhalten“, Chat-Exporte über „Teilen“ importieren, „Wie war's?“ nach Treffen mit Antworten direkt in der Mitteilung; Android: Anrufliste (nur außerhalb von Google Play), „Chat importieren“ im Teilen-Menü, dieselbe Nachfrage nach Treffen.
- en: Contacts with PRM on the phone: iPhone widget and control "Just talked", shortcut "Record contact with …", import chat exports via Share, "How was it?" after meetings with answers right in the notification; Android: call log (outside Google Play only), "Import chat" in the share menu, the same question after meetings.
- de: Space sortiert mit KI: schnell notierte Notizen werden zu Aufgaben, Erinnerungen, Terminen, Notizen oder Journal-Einträgen, eine Mitteilung sagt, was daraus wurde, mit „Rückgängig“; „Mit KI sortieren“/„Neu sortieren“ im Eingang, Bereich „Sortiert“, Schalter in den Einstellungen. Aufgaben bekommen eine Erinnerungszeit, die Erinnerung kommt als Mitteilung auf Computer, iPhone und Android, ein Klick öffnet die Aufgabe. Braucht einen UwUMail-Server neuer als 0.60.
- en: Space sorts with AI: quick notes become tasks, reminders, events, notes or journal entries, a message says what came of them, with "Undo"; "Sort with AI"/"Sort again" in the inbox, a "Sorted" area, a switch in the settings. Tasks get a reminder time, the reminder comes as a notification on computers, iPhone and Android, a click opens the task. Needs a UwUMail Server newer than 0.60.
- de: Journal mit Stimmung, Fotos und einem Impuls des Tages; Abend-Rückblick „Was hast du heute geschafft?“ als Mitteilung, der Rest geht mit einem Tipp auf morgen. Notizen, Aufgaben und Journal lassen sich mit Kontakten, Mails, Terminen und UwUDocs-Dokumenten verknüpfen, Vorschläge der KI mit einem Klick; Kontakte und Mails zeigen „Im Space“. Space-Einstellungen mit Voreinstellungen. Braucht einen UwUMail-Server ab der Version mit Space Phase 3.
- en: Journal with mood, photos and a prompt of the day; an evening review "What did you get done today?" as a notification, the rest moves to tomorrow with one tap. Notes, tasks and journal entries link to contacts, mails, events and UwUDocs documents, the AI's suggestions with one click; contacts and mails show "In Space". Space settings with presets. Needs a UwUMail Server with Space phase 3.
- de: Rückblick in Space: Die KI schaut auf ein oder mehrere Jahre zurück, mit Zusammenfassung, Zahlen je Jahr, Themen, Menschen (verlinkt zum Kontakt), schönen Momenten und Vergleich. Der Rückblick steht als eigener Eintrag im Journal. Im Dezember fragt eine Mitteilung „Dein Jahr im Rückblick?“ (abschaltbar in den Space-Einstellungen). Braucht einen UwUMail-Server mit Space Phase 5.
- en: Year review in Space: the AI looks back on one or more years, with a summary, numbers per year, themes, people (linked to the contact), good moments and a comparison. The review is an entry of its own in the journal. In December a notification asks "Your year in review?" (can be switched off in the Space settings). Needs a UwUMail Server with Space phase 5.
- de: iPhone: Pakete, Dokumente, Kontakte und Space laden beim ersten Öffnen zuverlässig; ist ein Postfach gerade nicht erreichbar, steht dort ein Fehler mit „Erneut versuchen“ statt einer leeren Liste, und die Liste lädt nach, sobald es wieder da ist. Kontakte verschwinden nach dem Bearbeiten nicht mehr. Ein reines JMAP-Postfach, dessen Adresse gar kein JMAP spricht, gilt jetzt als „nicht erreichbar“ und wird später erneut versucht.
- en: iPhone: parcels, documents, contacts and Space load reliably the first time; when a mailbox can't be reached, there's an error with "Try again" instead of an empty list, and the list loads once it is back. Contacts no longer vanish after editing. A JMAP-only mailbox whose address doesn't speak JMAP at all now counts as "can't be reached" and is tried again later.
- de: Mail lesen am Handy wie bei Apple Mail: unten vier große Knöpfe (Löschen, Archiv, Verschieben, Antworten mit Allen antworten und Weiterleiten), lang drücken zeigt den Namen; oben Zurück, vorige/nächste Mail, Stern und „…“. Im „…“ steht jetzt jede Aktion der Mail, gruppiert und mit Löschen zuletzt, auch am Computer; KI-Aktionen sind dort statt im Funkeln-Knopf. Langes Drücken auf eine Mail in der Liste öffnet ein Menü mit allen Wisch- und Auswahl-Aktionen.
- en: Reading mail on the phone like Apple Mail: four big buttons at the bottom (Delete, Archive, Move, Reply with Reply all and Forward), a long press shows the name; at the top Back, previous/next mail, star and "…". The "…" now holds every action for the mail, grouped and with Delete last, on computers too; AI actions live there instead of behind the sparkles. A long press on a mail in the list opens a menu with every swipe and selection action.
- de: Handy: HTML-Mails gehen über die ganze Bildschirmbreite, ohne Karte und Rand drumherum, und sind dadurch größer und besser lesbar. Die Leseseite scrollt nur noch nach oben und unten und rutscht nicht mehr seitwärts; eine herangezoomte Mail lässt sich weiter in sich verschieben. Das Datum steht unter dem Absender und wird auch auf schmalen Handys nicht mehr abgeschnitten.
- en: Phone: HTML mail spans the whole screen width, without a card or margin around it, so it is larger and easier to read. The reader only scrolls up and down and no longer drifts sideways; a zoomed-in mail can still be moved around inside itself. The date sits under the sender and is no longer cut off on narrow phones.
- de: „Als Paket erkennen“ im Mail-Menü: der Server liest die Mail noch einmal als Versandmail; ohne lesbare Sendungsnummer öffnet „Sendung hinzufügen“ schon ausgefüllt. Auf Wunsch werden künftige Mails des Absenders auch erkannt (in den Einstellungen unter Postfächer wieder entfernbar), „Rückgängig“ in der Mitteilung. Braucht einen UwUMail-Server, der das kann.
- en: "Recognize as parcel" in the mail menu: the server reads the mail again as a shipping mail; without a readable tracking number "Add shipment" opens already filled in. Optionally future mail from the sender is recognized too (removable in Settings under Mailboxes), with "Undo" in the toast. Needs a UwUMail Server that supports it.
- de: Handy: Jeder Tab hat denselben Kopf wie die Postfächer, mit deinem Bild links, runden Knöpfen rechts und dem Namen des Tabs als großem Titel. Die Bereiche eines Tabs (Kalender: Liste/Tag, Kontakte: Heute/Alle Kontakte/Kanäle, Pakete/Belege, News: Ungelesen/Alle/Quellen) sitzen groß unten über der Tab-Leiste, in Daumennähe. Die Suche in Mail ist jetzt oben rechts, die Tab-Leiste ist auf jedem Tab gleich breit, „Kalender“ und „Kontakte“ werden nicht mehr abgeschnitten. News-Quellen sehen aus wie die Postfächer.
- en: Phone: every tab has the same head as the mailboxes, with your picture on the left, round buttons on the right and the tab's name as the large title. A tab's areas (Calendar: List/Day, Contacts: Today/All contacts/Channels, Parcels/Receipts, News: Unread/All/Sources) sit large at the bottom above the tab bar, in thumb reach. Mail search is now top right, the tab bar has the same width on every tab, "Calendar" and "Contacts" are no longer cut off. News sources look like the mailboxes.
- Vor dem Tag (iOS): im Developer-Portal `app.uwumail.widgets` und `app.uwumail.share` der App Group `group.app.uwumail` zuordnen (docs/ios.md), sonst lehnt TestFlight den Upload ab.
