# Slint-Spike auf iOS und Android (Stand 2026-12-13)

Gemessen auf einem MacBook (Apple Silicon, Xcode 27.2): iOS-Simulator iPhone 17 mit iOS 27.2,
Android-Emulator „Medium Phone“ mit API 37 (arm64, Google-Play-Image). Demo-Store wie auf dem Desktop
(5000 Mails, beim Start geparst, ohne Env-Variable auf Android immer 5000).

## Bauen

- iOS: `apps/native/scripts/ios-app.sh simulator|device`. Dabei entsteht ein .app ohne Xcode-Projekt. Die
  Info.plist enthält das Scene-Manifest mit `SlintWindowSceneDelegate`, das iOS 27 verlangt. Für
  ein Gerät braucht es ein Provisioning-Profil für `app.uwumail.nativespike` (`UWUMAIL_PROFILE`).
- Android: `apps/native/scripts/android-apk.sh`. Das APK entsteht ohne Gradle: NativeActivity, die
  Rust-Bibliothek, `classes.dex` mit dem Java-Helfer für den WebView und eine Signatur mit dem
  Debug-Key. Nötig ist **NDK 30**, weil die vorgebauten Skia-Binaries von Slint `__hash_memory` aus
  dem libc++ von NDK 30 brauchen. Mit NDK 29 bricht `dlopen` ab. libc++ wird statisch gelinkt.

## Ergebnis

| | iOS (Simulator) | Android (Emulator) |
|---|---|---|
| Läuft, Phone-Layout, Safe Area | ja | ja |
| Mail-Body im System-WebView | WKWebView, ohne JS, ohne Website-Daten, Navigation blockiert | android.webkit.WebView in einem PopupWindow, ohne JS/Netz, Navigation blockiert |
| Screenreader, Slint-Oberfläche | **ja**, AccessKit (accesskit_ios): Listenzeilen mit Label, Button „Zurück zur Liste“, Texte | **ja**, mit Slint-Patch (siehe unten): Listenzeilen mit Label, „Zurück zur Liste. Button“, Region „Nachricht“ |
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

## Offene Punkte

- **TalkBack auf Android (Stand 2026-12-14): gelöst per Patch.** Slints Android-Backend hat in 1.19
  keine Accessibility. Upstream liegt dafür eine offene Serie (slint-ui/slint #15055 gemergt, #15056,
  #15057, #14977, #15058, #14976, #15059), die das Backend über `accesskit_android` anbindet. Sie ist
  auf 1.19.1 zurückportiert und liegt als Branch `vendor/slint-1.19-a11y` in diesem Repo (nur die
  Rust-Crates, Einzelcommits unter `patches/`). Das Root-`Cargo.toml` bindet ihn per
  `[patch.crates-io]` ein. Fällt weg, sobald Slint die Serie veröffentlicht.
  Geprüft im Emulator (API 37, TalkBack 17): Antippen liest die Zeile („Ungelesen, UwUMail Team,
  Rechnung Dezember (#3), 12.12. 11:39. In list“), Wischen vor/zurück geht Zeile für Zeile, über die
  letzte sichtbare Zeile hinaus scrollt die Liste mit, Doppeltippen öffnet die Mail, „Zurück zur
  Liste“ ist ein Button und führt zurück. uiautomator findet die Zeilen per `content-desc`.
  Rest: Die Liste meldet sich als „Nachrichten. List. List“ (ListView und innere Flickable sind beide
  `List`); im Mail-Kopf sind Betreff und Absender nicht einzeln erreichbar (`accessible-role: none`
  in app.slint); Zeilen gelten in uiautomator als `clickable=false`, obwohl sie ACTION_CLICK haben
  (accesskit_android setzt `setClickable` nicht).
  Testen ohne Gerät: Gesten müssen über die Emulator-Konsole kommen
  (`adb emu event mouse <x> <y> 0 1|0`), `adb shell input` umgeht TalkBacks Touch-Explorer.
- iOS: Listenzeilen haben noch keinen Button-/Selected-Trait. Die UI-Rolle `list-item` wird auf iOS zu
  „Other“.
- iPhone-Gerät: gebaut und signiert, aber nicht installiert, weil das Gerät offline war und das
  Profil fehlt. Damit ist auch VoiceOver auf dem echten Gerät noch offen. Den Simulator-Baum hat ein
  XCUITest geprüft (`slint-spike-shots/mobile/axprobe`).
- Der WebView-Ort wird alle 10 ms gepollt, das ist eine Abkürzung aus dem Desktop-Spike.
- Auf dem iPhone ist unter dem Listenkopf eine Lücke von etwa 60 pt, vermutlich durch die versteckte
  Suchzeile. Nicht gegen den Basis-Branch geprüft.
