# Native App auf Android (Stand 2026-12-14)

Die native App ersetzt auf Android die Tauri-App: gleiche App-ID `app.uwumail`, gleicher Datenordner
(`Context.getDataDir()`, darin `uwumail.db`), gleiche Kotlin-Seite für alles, was Android-APIs braucht.
Nur das Fenster ist anders: statt Tauri-WebView eine `NativeActivity`, in der Slint zeichnet.

## Aufbau

- `apps/native/android/`: Gradle-Projekt (Gradle 9.7, AGP 9.4 mit eingebautem Kotlin, compileSdk 37,
  targetSdk 36, minSdk 29). Die Rust-Bibliothek kommt über `app/src/main/jniLibs` (nicht eingecheckt).
- `MainActivity` erbt von `android.app.NativeActivity` und lädt `libuwumail_native.so`
  (`android_main` in `src/lib.rs`).
- Die Mail-Engine läuft für den ganzen Prozess (`crates/uwumail-android`), gestartet in
  `UwuApplication.onCreate`, also auch ohne Fenster: Foreground-Service (`MailWatchService`),
  UnifiedPush (`UwuPushService`, `PushRenewJob`), Benachrichtigungs-Buttons, `BootReceiver`.
  Das Fenster leiht sie sich (`src/android.rs`, `Online::shared`).
- Die Kotlin-Dateien sind aus `apps/desktop/src-tauri/gen/android` übernommen. Angepasst:
  `MainActivity` (NativeActivity statt TauriActivity, ohne AppCompat/Splash-Bibliothek; der
  System-Splash kommt aus dem Theme), `UwuNative` (Bibliotheksname, `back()`), `UwuBridge`
  (`toBackground`), `Relaunch` (setzt `ending`).
- JNI: `Java_app_uwumail_UwuNative_{start,handOverContext,call,back}` in `src/android.rs`.
  `handOverContext` gibt den ndk-context ab, bevor android-activity ihn für das Fenster setzt.

## Verhalten

- Zurück: eigener `OnBackInvokedCallback` (Priorität Overlay) ruft `step-back()` in `ui/app.slint`:
  Drawer zu, offene Mail zu (Phone), anderer Bereich → Mail. Auf der Liste geht UwUMail in den
  Hintergrund (`moveTaskToBack`), wie in der Tauri-App. Slints eigener Back-Callback hätte das
  Fenster beendet; `finish()` ist deshalb überschrieben.
- Fenster weg, Prozess lebt (Service): Slint richtet seine Plattform nur einmal pro Prozess ein,
  darum startet `Relaunch` den Prozess neu, wie bisher.
- Tippen auf eine Mail-Benachrichtigung öffnet den Thread (`launch::take`, Suche im Posteingang).
  Composer (mailto, Teilen), Freigaben und News folgen mit ihren Seiten.
- Updater (nur GitHub-Build, Feature `self-update`): prüft im Hintergrund, ein Toast mit
  „Installieren“ öffnet den Android-Installer. Kanal Beta, wenn die eigene Version eine ist.
  Einstellungen dafür kommen mit der Einstellungsseite.
- Benachrichtigungsrecht wird beim ersten Fenster erfragt (Android 13+).

## Bauen

    apps/native/scripts/android.sh debug     # app.uwumail.dev, neben einer installierten UwUMail
    apps/native/scripts/android.sh release   # unsigniertes Release-APK
    UWUMAIL_ANDROID_PLAY=1 apps/native/scripts/android.sh bundle   # AAB ohne Updater
    apps/native/scripts/android.sh debug arm64-v8a x86_64           # weitere ABIs

Braucht NDK 30 (Skia), ein JDK ab 17 (Android-Studio-jbr reicht, auch JDK 25), `node` für den
versionCode (`scripts/play.mjs version-code`). Signieren wie in `android.yml`: Gradle baut ohne Key,
signiert wird getrennt mit `apksigner`; lokal geht auch `UWUMAIL_ANDROID_KEYSTORE`,
`…_KEYSTORE_PASSWORD`, `…_KEY_ALIAS`, `…_KEY_PASSWORD` (PKCS12).

## Testen im Emulator

- Postfach ohne Einrichtungsseite: nur im Debug-Build (Feature `dev-account`) liest die App einmal
  `files/dev-account.json` (`{"url", "user", "password"}`, JMAP-Session-URL) und löscht sie danach.

      STALWART_CONTAINER=uwumail-stalwart-android STALWART_PORT=18080 bash dev/stalwart.sh
      adb reverse tcp:18080 tcp:18080
      echo '{"url":"http://127.0.0.1:18080/jmap/session","user":"mini@uwumail.test","password":"…"}' \
        | adb shell "run-as app.uwumail.dev sh -c 'mkdir -p files && cat > files/dev-account.json'"

  Klartext-HTTP nur über `adb reverse` auf 127.0.0.1, nicht über 10.0.2.2.
- Geprüft (API 37, arm64): Start mit leerem Datenordner, Postfach per Datei, neue Mail im Hintergrund
  → Benachrichtigung mit „Als gelesen markieren“/„Archivieren“, Tippen öffnet sie; nach Neustart läuft
  der Service ohne Öffnen der App und meldet neue Mail; Zurück-Taste; Release-APK (R8) startet,
  Update-Prüfung läuft. Kaltstart Release 0,9 s bis Fenster, `ready` nach 15–80 ms.

## Offen

- Einstellungen der Tauri-App (Benachrichtigungstexte, Ruhezeiten, Instant-Push, Update-Kanal)
  setzt erst die Einstellungsseite über `setPrefs`/`updates::set_*`; bis dahin gelten die Vorgaben.
- Composer-, Freigabe- und News-Starts aus Benachrichtigungen bzw. mailto/Teilen.
- CI-Job für das native APK/AAB (Paket CI/Release).
