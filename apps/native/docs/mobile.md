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
