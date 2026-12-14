# Slint 1.19.1 mit Android-Accessibility (UwUMail-Patch)

Dieser Branch enthält nur die Rust-Crates von Slint 1.19.1 (internal/, api/rs/, helper_crates/),
ergänzt um die noch offene Upstream-Serie für Android-Accessibility über AccessKit
(slint-ui/slint #15055, #15056, #15057, #14977, #15058, #14976, #15059), auf 1.19.1 zurückportiert.

Der UwUMail-Client bindet ihn per `[patch.crates-io]` ein. Sobald Slint die Serie veröffentlicht,
fällt der Patch weg.

Herkunft: Tag v1.19.1 von github.com/slint-ui/slint, plus die Commits aus der Serie
(cherry-pick -x, siehe UPSTREAM-COMMITS.txt). Lizenz unverändert, siehe LICENSE.md und LICENSES/.

`patches/` enthält die einzelnen Commits als `git format-patch` gegen v1.19.1. Für eine neue
Slint-Version: `git am patches/*.patch` auf dem neuen Tag, Konflikte lösen, Branch neu bauen.
