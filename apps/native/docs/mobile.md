# Slint-Spike auf iOS und Android (Stand 2026-12-13)

Gemessen auf einem MacBook (Apple Silicon, Xcode 27.2): iOS-Simulator iPhone 17 mit iOS 27.2,
Android-Emulator „Medium Phone“ mit API 37 (arm64, Google-Play-Image). Demo-Store wie auf dem Desktop
(5000 Mails, beim Start geparst, ohne Env-Variable auf Android immer 5000).

## Bauen

- iOS: `apps/native/scripts/ios-app.sh simulator|iphone|device`, siehe „iOS als App“ unten.
- Android: `apps/native/scripts/android-apk.sh`. Das APK entsteht ohne Gradle: NativeActivity, die
  Rust-Bibliothek, `classes.dex` mit dem Java-Helfer für den WebView und eine Signatur mit dem
  Debug-Key. Nötig ist **NDK 30**, weil die vorgebauten Skia-Binaries von Slint `__hash_memory` aus
  dem libc++ von NDK 30 brauchen. Mit NDK 29 bricht `dlopen` ab. libc++ wird statisch gelinkt.

## Ergebnis

| | iOS (Simulator) | Android (Emulator) |
|---|---|---|
| Läuft, Phone-Layout, Safe Area | ja | ja |
| Mail-Body im System-WebView | WKWebView, ohne JS, ohne Website-Daten, Navigation blockiert | android.webkit.WebView in einem PopupWindow, ohne JS/Netz, Navigation blockiert |
| Screenreader, Slint-Oberfläche | **ja**, AccessKit (accesskit_ios): Listenzeilen mit Label, Button „Zurück zur Liste“, Texte | **nein**: Slints Android-Backend hat keine Accessibility, TalkBack sieht nur eine leere View |
| Screenreader, Mail-Body | ja, wenn der WKWebView *neben* winits View liegt (darin würde AccessKit ihn verdecken) | ja (Chromium-Baum) |
| Start bis „ready“ (5000 Mails) | ~1,4 s im Prozess, ~1,9 s ab Launch | `am start` TotalTime 1,5–1,6 s |
| Start bis „ready“ (200 Mails) | 70 ms im Prozess, ~0,5 s ab Launch | – |
| Speicher, nur Liste | 25 MB Footprint (16 MB bei 200 Mails) | 53 MB PSS |
| Speicher, Mail offen | 33 MB App + WebKit-Prozesse (55 + 51 + 46 MB) | 102 MB PSS App + 49 MB PSS WebView-Renderer |

Der Start besteht fast nur aus dem Parsen der Demo-Mails. Ein echter Store wird nur geöffnet.

## Mail lesen auf dem Handy (Stand 2026-12-14)

| | iOS (Simulator) | Android (Emulator) |
|---|---|---|
| Bilder nach „Bilder anzeigen“ | `uwuimg://picture?url=…` über einen `WKURLSchemeHandler` | `https://uwuimg.invalid/picture?url=…` über `shouldInterceptRequest` |
| Link im Body | `WKNavigationDelegate` fängt ihn ab | `shouldOverrideUrlLoading` fängt ihn ab |
| Link öffnen | Safari (`UIApplication openURL`) | Browser per `ACTION_VIEW` |
| Pull-to-refresh | ja, auch mit reduzierter Bewegung | ja |

- Die Bilder holt der Bild-Proxy aus dem Core (`MailImages`) auf einer eigenen Tokio-Runtime. Er gibt
  nur Bilder zurück (sniff, höchstens 10 MB), dazu `Cache-Control: private`, `nosniff` und eine
  Sandbox-CSP. Auf iOS liefert der Body-Timer die Antworten aus (`pump`). Auf Android wartet
  WebViews Lade-Thread auf die Antwort.
- Android bekommt eine https-Adresse auf einem reservierten Namen, weil WebView eigene Schemes wie
  `uwuimg:` nicht an `shouldInterceptRequest` gibt. `setBlockNetworkImage` ist aus, sonst verwirft
  Blink das Bild vorher. Das Netz bleibt durch `setBlockNetworkLoads` und die CSP gesperrt.
- Ein Link wird mit `links::check_link` geprüft. Ohne Befund öffnet er direkt, mit Befund fragt der
  Slint-Dialog „Vorsicht bei diesem Link“. Kein JavaScript im Body.
- `tls::set_privacy_proxy("")` wird jetzt beim ersten Bild gesetzt. Vorher wartete der
  `PrivacyClient` 15 s darauf, auch auf dem Desktop.
- Dialog-Fix: Der Primärbutton ruft erst `accepted()`, dann `close()`. Sonst lief der Handler der App
  nie, und der Body blieb verdeckt.
- Pull-to-refresh: `SwipeGestureHandler` nur bei Touch, nur am Listenanfang und ohne Auswahl. Der
  Fortschrittsring ist für Screenreader unsichtbar, der Button „Aktualisieren“ bleibt. Bei
  reduzierter Bewegung bleibt die Liste stehen, nur der Ring erscheint.
- Geprüft: VoiceOver-Baum per XCUITest („Aktualisieren“, Zeilen als Buttons, Link und Bild im
  WebView, „Bilder anzeigen“ erreichbar). Auf Android nur die Funktion, weil die Accessibility von
  PR #94 nicht in diesem Branch ist. Screenshots: `slint-spike-shots/mobile-reader`.

## iOS als App (Stand 2026-12-14)

Die native App ist jetzt `app.uwumail`, also dasselbe Bundle wie die Tauri-App, und ersetzt sie an
Ort und Stelle: gleicher Container, gleicher Datenordner (`Library/Application Support/app.uwumail`),
gleiche Keychain-Einträge. Hat dieser Ordner ein Postfach, läuft die Engine direkt darauf
(`engine::Online::from_env`), sonst zeigt die App bis zur Konten-Einrichtung die Demo-Daten.

- **Bauen ohne Xcode-Projekt**, wie die Push-Extension: `ios-app.sh` baut das Programm mit cargo
  und setzt das Bundle zusammen: `apps/native/ios/Info.plist` (Keys der Tauri-`Info.ios.plist`),
  Icon per `actool`, `PrivacyInfo.xcprivacy`, die Extension `UwUMailNotify.appex`
  (`scripts/apple-notify-ext.sh`, unverändert) und die SDK-Keys, die sonst Xcode einträgt.
  - `simulator`: ad-hoc signiert, ohne Entitlements (der Simulator startet sonst nicht).
  - `iphone`: unsigniert plus `UwUMail-<version>-unsigned.ipa` in derselben Form wie die Tauri-IPA,
    also für `scripts/ios-sign.sh` (App-Store-Profile, Push, App Group) und TestFlight.
  - `device`: Development-Signatur mit `UWUMAIL_PROFILE`/`UWUMAIL_NOTIFY_PROFILE`, Push aus Apples
    Sandbox (`UWUMAIL_APS_ENV=sandbox` beim Bauen). Auf dem Mac liegt bisher nur das
    Wildcard-Profil; `UWUMAIL_DEV_PLAIN=1` signiert damit ohne Push und App Group.
- **`src/ios/`** portiert die iOS-Teile der Tauri-App: `refresh.rs` (BGAppRefreshTask
  `app.uwumail.refresh`, vor dem Start von UIKit registriert; dazu 20 s Weiterlaufen nach dem
  Verlassen, damit eine gerade ankommende Mail noch klingelt), `notify.rs` (Mitteilungen für Mail,
  Codes, Pakete, News und Freigaben mit deutschen Texten, nur wenn die App nicht vorne ist; ein Tipp
  öffnet die Unterhaltung, auch beim Kaltstart) und `push.rs` (APNs über UwUPush Relay und
  `push.json` in `group.app.uwumail`, wie `apple_push.rs`). winit setzt keinen App-Delegate; `push.rs`
  setzt einen eigenen, der das APNs-Token entgegennimmt.
- Geprüft im Simulator (iPhone 17, iOS 27.2) gegen Stalwart (`dev/stalwart.sh`): Refresh-Runde
  (`UWUMAIL_REFRESH_NOW=1`, Ergebnis in `background-refresh.json`), Mitteilung „Leni Lange /
  Fünfte Testmail“ nach dem Wechsel auf den Home-Bildschirm, Tippen öffnet die Mail. VoiceOver-Baum
  per XCUITest: Listenzeilen und Tab-Leiste als Buttons (Tab mit „Selected“), Leser mit
  Aktionen und Mail-Text im WebView. Kein APNs-Token im Simulator (ohne Entitlements); Push auf dem
  Gerät braucht Development-Profile mit Push und App Group.
- Die Lücke von etwa 60 pt unter dem Listenkopf kam von der versteckten Suchzeile: ein
  unsichtbares Element behält seinen Platz im Layout, und die Mindesthöhe des Textfelds schlug
  `max-height: 0`. Jetzt steckt die Zeile in einem Rechteck mit fester Höhe 0.

## Offene Punkte

- **TalkBack ist der Blocker auf Android.** In Slint 1.19 ist das winit-Backend auf Android
  ausdrücklich ausgeschlossen (`i-slint-backend-selector`: `cfg(not(target_os = "android"))`), obwohl
  accesskit_winit und accesskit_android Android können. Mögliche Wege: das Android-Backend von Slint
  um einen AccessibilityNodeProvider erweitern (über AccessKit) oder das winit-Backend auf Android
  freischalten, jeweils bei Slint upstream oder als Patch.
- iPhone-Gerät: noch nicht installiert. Als `app.uwumail` würde ein Development-Build die
  installierte Tauri-App samt ihren Daten ersetzen; dafür braucht es außerdem Development-Profile für
  `app.uwumail` und `app.uwumail.notify` mit Push und App Group (`node scripts/asc.mjs profiles`).
  Damit sind Push und VoiceOver auf dem echten Gerät noch offen. Den Simulator-Baum prüft ein
  XCUITest (`slint-spike-shots/mobile/axprobe`, Bundle-ID auf `app.uwumail` stellen).
- Der WebView-Ort wird alle 10 ms gepollt, das ist eine Abkürzung aus dem Desktop-Spike.
