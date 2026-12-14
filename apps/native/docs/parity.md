# Parität: Tauri-App gegen native App

Stand 14.12.2026, Basis `native/foundation` (a99f401). Grundlage: `apps/desktop/src/features/*`
gegen `apps/native`. Die Logik liegt für alles unten schon in `uwumail-core` (Engine-Methoden in
Klammern); in `apps/native` fehlt jeweils die Oberfläche und die Verdrahtung.

Legende: **fertig** = in `native/foundation`, **Thread** = ein anderer Thread baut es,
**Paket 1** = schließt dieser Thread (Branch in Klammern).

## Mail

| Tauri | Native | Wer |
|---|---|---|
| Liste, Unterhaltungen, Mehrfachauswahl, Suche + Suchhilfe | fertig | – |
| Archivieren, Löschen, Endgültig löschen, Spam, Gelesen, Markieren, Rückgängig | fertig | – |
| Verschieben, Labels setzen, Später (Snooze) | fertig | – |
| Sync, Pull-to-refresh, Tastenkürzel (j/k/e/…) | fertig | – |
| Leser: HTML-Body, Bilder, Links mit Warnung, Phishing-Hinweis, Anhänge öffnen/speichern | fertig | – |
| Einladungskarte im Leser | PR #107 | Hauptthread |
| Sofortige Aktionen, Zurückstellen online | in Arbeit | Hauptthread |
| Abmelden-Knopf (`unsubscribe`) | fehlt | Paket 1 (`native/parity-reader`) |
| Code-Leiste: Bestätigungscodes kopieren (`verification_codes_for`) | fehlt | Paket 1 (`native/parity-reader`) |
| Termine/Fristen-Leiste im Leser (`mail_dates`, „Erinnern“ = Snooze) | fehlt | Paket 1 (`native/parity-reader`) |
| Paket-Chip im Leser (`shipments`) | fehlt | Paket 1 (`native/parity-reader`) |
| Abwesenheits-Banner (`vacations`) | fehlt | Paket 1 (`native/parity-reader`) |
| Anhang-Vorschau im Fenster, Frage bei gefährlichen Dateien, Text in Bildern (`image_text`, OCR) | fehlt | Paket 1 (`native/parity-reader`) |
| Ordner anlegen, umbenennen, löschen, leeren (`create_folder` …) | fehlt | Paket 1 (`native/parity-organize`) |
| Labels in der Seitenleiste + Labels verwalten (`label_counts`, `set_keywords`) | fehlt | Paket 1 (`native/parity-organize`) |
| Absendergruppen: eigene Ansicht + Verwaltung (`sender_groups` …) | fehlt | Paket 1 (`native/parity-organize`) |
| Maskierte Adressen (`masked_addresses` …) | fehlt | Paket 1 (`native/parity-organize`) |
| Composer, Antworten, Signaturwahl, Später senden | PR #100 | Composer-Thread |
| KI-Zusammenfassung, Spam-Check, Labels vorschlagen | PR #99 + Folge-PRs | Assistent-Thread |

## Bereiche

| Tauri | Native | Wer |
|---|---|---|
| Kalender | fertig | – |
| Kontakte, PRM | PR #101 (Teil 1) | Einstellungen/Kontakte-Thread |
| Assistent-Seite | PR #99 | Assistent-Thread |
| Pakete + Belege (`shipments`, `create/update/mark/merge/delete_shipment`) | fehlt | Paket 1 (`native/parity-sections`) |
| Reports: Übersicht, Zuweisen, Erledigt, Digest-Banner (`report_overview`, `set_assignee`, `set_done`) | fehlt | Paket 1 (`native/parity-sections`) |
| News: Feeds, Leser, OPML, Aufbewahrung (`news_*`) | fehlt | Paket 1 (`native/parity-sections`) |
| Backup-Suche + Zurückholen (`search_backups`, `restore_backup_mail`) | fehlt | Paket 1 (`native/parity-tools`) |

## Einstellungen und Werkzeuge

| Tauri | Native | Wer |
|---|---|---|
| Konten, OAuth, Onboarding, Anmelden erneut | PR #101 + Folge | Einstellungen-Thread |
| Darstellung, Lesen, Schreiben, Profil, Sicherheit, Signaturen, Abwesenheit, Vorlagen, Benachrichtigungen, Datenschutz-Proxy, Blockierte Absender, Über | PR #101 + Folge | Einstellungen-Thread |
| KI-Anbieter, Zustimmungen | Folge-PR | Assistent-Thread |
| Mail-Regeln / Sieve (`mail_rules`, `save_mail_rules`, `validate_mail_rules`) | fehlt | Paket 1 (`native/parity-tools`) |
| Freigaben für KI-Entwürfe und MCP (`mcp_approvals`, `mcp_decide`, `ai_draft`) | fehlt | Paket 1 (`native/parity-tools`) |
| Geteilte Postfächer teilen (Share-Dialog, `add_shared_mailbox`) | fehlt | Paket 1 (`native/parity-tools`) |
| Workspaces (Konten bündeln, Umschalter) | fehlt | Paket 1 (`native/parity-tools`) |
| Befehlspalette + Tastenkürzel-Übersicht | fehlt | Paket 1 (`native/parity-tools`) |
| App-Sperre, Update-Hinweis, Tray, Benachrichtigungen, mailto | fehlt | Plattform-Threads |
| Demo-Modus über alle Bereiche | teilweise | Paket 9 |
| Umzug Tauri → native (Daten, Schlüsselbund, Einstellungen) | fehlt | Paket 10 |

## Regeln für Paket 1

- Logik nur aus `uwumail-core`. Wo dem Core etwas fehlt, kommt es in den Core (mit Test), nicht in
  `apps/native`.
- Je Bereich eine eigene Datei `src/<bereich>.rs` + `ui/<bereich>.slint`; `lib.rs` und `app.slint`
  bekommen nur die Haken. So bleiben Konflikte mit den anderen Threads klein.
- UwUSuite Design 2.1 (Tokens aus `ui/tokens.slint`, Bausteine aus `ui/components`), Texte auf
  Deutsch wie in der Tauri-App, `accessible-role`/`accessible-label` an allem Bedienbaren,
  Tastatur erreichbar, Phone/Tablet/Desktop.
