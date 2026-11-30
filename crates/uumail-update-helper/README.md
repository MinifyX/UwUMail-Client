# UUMail self-update helper

UUMail is installed system-wide from a .deb. A normal user may not run `dpkg -i`,
but the desktop app must install signed updates without asking for a password on
every release. This helper is the narrow bridge: it is packaged root-owned with the
.deb, and a polkit rule allows an active console user to run it with no prompt.

It is **not** a general "run dpkg" permission:

* it takes exactly one file, which must be under `/var/tmp/uumail-update-<uid>/`;
* the file must match `UUMail-<version>-linux-<arch>.deb`;
* the signature must verify against UUMail's public minisign key compiled in here;
* the trusted comment must name that exact file and a newer version than installed;
* only then does it call `/usr/bin/dpkg -i <file>`.

Anything else exits non-zero without touching the package database.

The app writes updates to its own 0700 folder under `$XDG_STATE_HOME` or
`~/.local/state`; `prepare-update-dir` returns the folder to use. The helper also
accepts the `~/.local/share/app.uumail.desktop/updates` folder used by older builds.

Build with the desktop workspace (`cargo build -p uumail-update-helper --release`).
