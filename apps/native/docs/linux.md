# Native App unter Linux

Stand Paket 4 (Dezember 2026). Vorbild ist die Tauri-App (`apps/desktop/src-tauri`).

## Im Programm

- **Eine Instanz** (`src/linux.rs`): Die laufende App hält den D-Bus-Namen `app.uwumail.native`. Ein zweiter Start reicht seine Argumente per `Activate` weiter, holt das Fenster nach vorn und beendet sich. Ohne Session-Bus startet jede Instanz für sich.
- **mailto:** Ein `mailto:`-Link beim Start oder aus einem zweiten Start wird mit `uwumail_core::mailto` gelesen. Bis der Composer da ist, zeigt die App nur einen Hinweis (`Ctx::mailto`).
- **Tray** (tray-icon über libayatana-appindicator, zur Laufzeit geladen): „UwUMail öffnen“, „Beenden“ und bei Bedarf „Update auf X installieren“. Mit Tray schließt das Fenster in den Tray; ohne Tray beendet Schließen die App.
- **Benachrichtigungen** (`src/notifications.rs`): wie in der Tauri-App eine pro Konto, die die nächste ersetzt, solange das Fenster nicht im Fokus war. Codes und Pakete haben eigene Plätze. Gesendet wird über eine dauerhafte D-Bus-Verbindung (GNOME räumt sonst alles ab).
- **Fensterklasse**: X11-Klasse und Wayland-App-ID `uwumail-native`, passend zur `.desktop`-Datei und zum Icon.

## Pakete

`apps/native/scripts/linux-packages.sh [Zielordner]` baut ein Release-Binary und daraus mit [nfpm](https://nfpm.goreleaser.com) `.deb`, `.rpm` und das Arch-Paket (`pkg.tar.zst`). `BIN=<pfad>` verpackt ein fertiges Binary. Konfiguration: `linux/nfpm.yaml`, Desktop-Datei: `linux/uwumail-native.desktop`.

Bis die native App die Tauri-App ersetzt, heißt alles `uwumail-native` und lässt sich neben `uwumail` installieren. Beim Umstieg `linux::APP_ID`, `.desktop`, `nfpm.yaml` und die Feed-Schlüssel umbenennen.

Noch offen: AppImage (braucht WebKitGTK im Paket, z. B. über linuxdeploy mit GTK-Plugin) und der Einbau in `release.yml`.

## Updates

`src/updates.rs`: nur eine per dpkg oder rpm installierte App aktualisiert sich (AUR/pacman und eigene Builds nicht). 20 s nach dem Start und alle 6 Stunden liest sie `beta.json` bzw. `stable.json` vom Branch `updates`, lädt das Paket in `~/.cache/uwumail-native/updates` (nur für den Nutzer lesbar), prüft die minisign-Signatur mit dem Updater-Schlüssel aus `tauri.conf.json` und bietet es im Tray an. Installiert wird mit `pkexec dpkg -i` bzw. `pkexec rpm -U --oldpackage`, danach startet die App neu.

Was der Release dafür veröffentlichen muss: im Feed `platforms["native-linux-<x86_64|aarch64>-<deb|rpm>"]` mit `url` (https) und `signature`. Der Trusted Comment der Signatur muss `file:UwUMail-native-<version>-linux-<arch>.<deb|rpm>` enthalten.
