# Security review — UwUMail client 0.13.0-beta.22 (Space, reader bars, "Als Paket erkennen"), 23 December 2026

Branch `feat/reader-bars` (main + PR #168) against the last tag
(`git diff v0.13.0-beta.21..HEAD -- . ':!Cargo.lock' ':!pnpm-lock.yaml'`, head `65589e3b`, about 4,400 added lines in
71 files):

- `crates/uwumail-core`: `jmap_shipments_manual.rs` (new: `Shipment/fromEmail`, `Shipment/learned`),
  `engine/shipment_ops.rs` (`recognize_shipment`, `undo_recognize_shipment`, `learned_shipment_senders`,
  `remote_email_id`, `create_shipment` with a mail), `jmap_shipments.rs` (`create` with `emailId`), the session flag
  `shipment_recognize` in `jmap.rs`.
- `apps/desktop/src-tauri`: three new commands in `account.rs` (`recognize_shipment`, `undo_recognize_shipment`,
  `shipment_learned`) and `message_id` on `create_shipment`; `PrivacyInfo.xcprivacy` (push token declared).
- `apps/desktop/src`: the mail frame (`MessageBody.tsx` `buildDocument` CSS, `mailZoom.ts` fit/zoom and pannable
  state), `readerMenu.tsx` and `ReaderMenuSheet.tsx` (the "…" menu), `shipments/RecognizeParcel.tsx`,
  `AddShipment.tsx`, Space redesign (`features/space/**`), tab headers (`TabScreen.tsx`), mobile reader/shell, News.
- `ammonia` 4.2.5 → 4.2.7 (patch release, sanitizer used unchanged).
- The server side was checked against UwUMail-Server branch `release/0.62.0` (`methods/shipment.rs`,
  `store/src/shipments.rs`, `labels/src/shipment.rs`); its findings are reported with that release, the ones that
  reach the client are noted here.

Done with Claude, like the passes before; not an independent firm. It was a code review, nothing was changed. This
report leaves out step-by-step exploits. To report something new, see [SECURITY.md](../SECURITY.md).

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Low | 2 | 0 | 2 (RB-1, RB-2) |
| Info | 2 | 0 | 2 (RB-3, RB-4) |

No high or medium findings in the client. Nothing here blocks a beta. The one medium finding of this feature sits in
the server (a taught sender's mail skips the impostor/fee guards, see RB-1) and is to be fixed there.

## Findings

| ID | Severity | Location | Cause | Fix | Status |
|---|---|---|---|---|---|
| RB-1 | Low | `shipments/RecognizeParcel.tsx` `RecognizeParcelDialogs` (`useState(true)` for `learn`); `readerMenu.tsx` group `parcel` | "Künftige Mails von diesem Absender auch erkennen" is on by default and the entry is offered for every mail that is not one's own, also in Junk and for mail whose sender is not authenticated. On the server a taught sender's authenticated mail is read with `shipment_asked`, which forces confidence 0.8 and so skips the guards against carrier impostors and parcel-fee mail (server finding, `uwumail-labels/src/shipment.rs` `if asked { confidence = confidence.max(0.8) }`). A sender taught by one hurried click (a shared shop platform address, a newsletter) can then make cards and move its mail into the tracking mailbox. | Server first: keep `no_card` for the learned path (only an explicit click may override it). Client: default the toggle to off, or hide it (and the menu entry) for mail in Junk or without an authenticated sender. | fixed: the toggle starts off for mail in Junk (store `learn`, `ask(message, !inJunk)`); server part fixed in 0.62.0 |
| RB-2 | Low | `RecognizeParcel.tsx` `recognizeParcel` (`forgetSender = found.learnedSender !== null`); server `record_shipment_asked` | The server reports `learnedSender` whenever `learnSender` was set, also when the sender was already taught by an earlier mail (`INSERT OR IGNORE`). "Rückgängig" then sends `forgetSender: true` and removes a teaching the person made earlier. | Server: report `learnedSender` only when the row was new (`changes() == 1`). Client needs no change then. | open |
| RB-3 | Info | server `undo_shipment_asked` | Undo deletes every `source = 'client'` event of that mail, which also covers a parcel added by hand with this mail (`Shipment/set` with `emailId`, the "Sendung hinzufügen" path after a recognize without number) or an earlier recognize; such a parcel can disappear on undo. "Kein Paket" entries lifted by the recognize are not put back. No access beyond one's own account. | Server: mark recognize events with their own source (or remember the lifted rows and created ids) and undo only those. | open |
| RB-4 | Info | `MessageBody.tsx` `buildDocument`, `mailZoom.ts` `fitAndZoom` | Checked, no issue: the new frame CSS is constant (only the boolean `edgeToEdge` chooses between two padding values), no mail value is interpolated; the sandbox (`MAIL_FRAME_SANDBOX`) is unchanged; `pannable` is a boolean that only sets `overflow-x`/`touch-action` on the root and a `data-` attribute outside the frame. A sender's layout can at most make the mail pannable. | none | — |

## What held up

- **Account binding**: `remote_email_id` maps a local message id to the server id only when the stored location
  belongs to the same account, so the page cannot make one mailbox's server act on another mailbox's mail.
  `shipments_source` returns `Off` for shared mailboxes, so recognize/learned are never sent for them; the server
  refuses `Shipment/fromEmail` and `Shipment/learned` in shared accounts anyway (not in its sharing allowlist) and
  checks `emailId` ownership on `Shipment/set` create.
- **Server answers** (`jmap_shipments_manual::read`): the shipment goes through the existing `parse`; carrier,
  merchant and learned sender are cut by characters with control characters removed; wrong types yield "nothing
  found" instead of a panic. `call(..).remove(0)` is safe because `call` returns exactly one answer per method or an
  error.
- **Commands**: ids go through `valid_id` (non-empty, at most 255 bytes, no control characters); `remove` is capped
  at 500; capability flag `fromEmail` must be `true` before any call is sent.
- **Rendering**: suggestion, sender and parcel names reach the UI as React text / i18next interpolation, no HTML
  sink; the Space home row colour is a single `backgroundColor` style property from the calendar.
- **ammonia 4.2.7**: patch release, the configuration in `uwumail-core` is unchanged.
