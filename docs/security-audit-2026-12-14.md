# Security review — UwUMail client, receipts ("Belege"), 14 December 2026

Branch `feat/belege` against `origin/main`
(`git diff origin/main...HEAD -- . ':!Cargo.lock' ':!pnpm-lock.yaml' ':!crates/uwumail-labels'`, head `3aa54c9`,
about 5,200 added lines in 43 files, of which about 2,200 are `.eml` fixtures):

- `crates/uwumail-core`: `jmap_receipts.rs` (new, `urn:uwumail:jmap:receipts`), `engine/receipt_ops.rs` (new),
  the session parse in `jmap.rs`, `Shipment.receipts` in `jmap_shipments.rs`/`shipments.rs`, the `receipts:changed`
  event.
- `apps/desktop/src-tauri`: six new commands in `account.rs` (`receipt_accounts`, `receipts`, `update_receipt`,
  `delete_receipt`, `save_receipt_document`, `export_receipts`), registered in `lib.rs`.
- `apps/desktop/src`: `features/receipts/**` (list, trash, export, delete dialog, the card above a mail),
  `lib/receipts.ts`, the backend glue (`tauri.ts`, `demo*.ts`), shell and parcel changes. The components
  (`ReceiptCard`, `formatDay`, `formatAmount`) come from `@uwusuite/design` 1.25.0 and were read there.
- Not reviewed again: `crates/uwumail-labels`, a byte-identical copy of UwUMail-Server v0.52.0, already covered by
  that repo's `docs/security-audit-0.52.0.md`. The untracked test `tests/integration/uwumail_server_receipts.rs`
  in the worktree is not part of the branch yet.

Done with Claude, like the passes before; not an independent firm. It was a code review, nothing was changed. The
server side was checked against UwUMail-Server `docs/jmap-receipts.md` (branch `feat/belege`). This report leaves
out step-by-step exploits. To report something new, see [SECURITY.md](../SECURITY.md).

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Low | 2 | 2 (BL-1, BL-2) | 0 |
| Info | 4 | 2 (BL-3, BL-6) | 2 (BL-4, BL-5) |

Nothing here blocks a beta. BL-1, BL-2, BL-3 and BL-6 were fixed before 0.13.0-beta.10 (`jmap_receipts.rs` `is_day`, `time_or_day`, `document`, `EXPORT_LIMIT`; `receipt_ops.rs` `receipts`).

## Findings

| ID | Severity | Location | Cause | Fix | Status |
|---|---|---|---|---|---|
| BL-1 | Low | `jmap_receipts.rs` `is_day` and `parse` (`trashed_at`, `purge_after`); `@uwusuite/design` `formatDay`; `ReceiptMailCard.tsx`, `ReceiptsView.tsx`, `useReceipts.ts` `remove` | `is_day` checks only the shape `NNNN-NN-NN`, and `purgeAfter`/`trashedAt` are any text up to 40 characters. `formatDay` hands them to `Intl.DateTimeFormat.format`, which throws a `RangeError` on an invalid date (month 13, any non-date text; WebKit may also refuse days like 31 February that V8 rolls over). The throw happens while rendering. The only error boundary is the one around the whole app, so one bad receipt turns the window into the crash screen, again every time its mail or the receipts page is opened. The server's contract promises real days (it builds them with `NaiveDate::from_ymd_opt`), so it takes a buggy or foreign server. | Check days with `chrono::NaiveDate::parse_from_str(.., "%Y-%m-%d")` in `is_day`; drop `trashedAt`/`purgeAfter` unless they parse as a day or RFC 3339 time. Option: an error boundary around `ReceiptMailCard` so a card can never take the mail view down. | fixed before 0.13.0-beta.10 |
| BL-2 | Low | `receipt_ops.rs` `receipts` | The mailboxes are asked one after another for their login (`receipts_client`, up to `ASK_WAIT` 8 s each) before the lists run in parallel. With several JMAP mailboxes offline, the receipts page and every mail card wait 8 s per mailbox. Bounded, no leak, but it makes an unreachable server stall the mail view's card. | Fetch the logins with `join_all`, as `receipt_accounts` already does. | fixed before 0.13.0-beta.10 |
| BL-3 | Info | `jmap_receipts.rs` `document`; `account.rs` `save_receipt_document` | The command takes any `blobId` of the account from the page and any name; `document` only drops control characters (no `is_hidden`, so bidi marks would pass). The page passes the name from `parse`, which is clean, and the `.pdf` extension is always forced, so nothing that runs can be saved. Only a script in the page could use it, and it could fetch the same blobs through the attachment commands. | Filter the name with `clip` like `export` does. Option: check the bytes start with `%PDF-` before saving. | fixed before 0.13.0-beta.10 |
| BL-4 | Info | `jmap_receipts.rs` `parse`; `lib/receipts.ts` `groupByMonth`; `formatAmount` | `amount` is an `i64` that reaches JavaScript as a number; beyond 2^53 it loses digits, and monthly sums add any size. An unknown currency is shown as `EUR`, so such a receipt counts into the euro total. The server builds both from mail text. | Drop receipts whose `|amount|` is above e.g. 10^12 minor units; keep an unknown currency out of the totals (or skip the receipt) instead of calling it EUR. | open |
| BL-5 | Info | `jmap_receipts.rs` `list` | Paging trusts `position` and `total`. A server that ignores `position` returns the same 500 receipts ten times: the list holds duplicates (React keys clash, sums are counted ten times). Bounded by `MAX_PAGES`. | Skip ids already seen; stop when a page brings nothing new. | open |
| BL-6 | Info | `receipt_ops.rs` `receipt_file`, `jmap.rs` `MAX_BLOB` | An export is read fully into memory up to `MAX_BLOB` (256 MB) before it goes to the cache, while the server caps exports at 100 MB. On a phone that is a lot of memory for one call. Same path as attachments. | Pass a limit of about 110 MB to `download_within` for exports. | fixed before 0.13.0-beta.10 |

## What held up

- **Data from the server** (`jmap_receipts::parse`, `parse_shipment_receipts`):
  - Ids are checked (non-empty, at most 255 bytes, no control characters); receipts without a usable id or day are dropped.
  - `kind` and `currency` are fixed to known values; texts are cut by characters, with control and hidden/bidi characters removed.
  - Mail ids, documents and shipment receipts are capped at 100; document type is always `application/pdf`.
  - Wrong types make serde drop the receipt instead of panicking. The `answers[0]`/`[1]` indexing is safe, because `call` returns exactly one answer per method or an error.
  - Session numbers are limited to 1–100 before the `u32` cast.
- **Files**:
  - Export and PDF names get a forced `.pdf`/`.csv`/`.zip` (`with_extension`), then `safe_filename` in the cache and in the save dialog (no paths, no reserved Windows names, no trailing dots).
  - The cache folder is `receipts-<account>` through `safe_filename`.
  - The file is marked as downloaded (`mark_from_internet`), and the page never picks which file gets copied.
  - Downloads go through `download_url` with percent-encoded fields and the existing same-origin check for credentials.
- **Rendering**: payee, method, transaction id and names are text nodes only. There is no `dangerouslySetInnerHTML`, i18next interpolation ends up as React text, and the design components have no HTML sink. `invoiceHref`/`shipmentHref` are not used, so no server value becomes a link.
- **Shared mailboxes**: `receipts_client` refuses shared accounts (`jmap_share_of`), while the server would show them. The mail card asks only the mailbox that holds the mail, and server email ids are mapped back only within that account (`ids_by_remote`).
- **Commands**: all inputs are checked in Rust: days, kind, format, ids, length of the search text. Patches can only set `business`, `merchantRemembered` and `restore`. No capability lists remote URLs, so only the app's own page can call them.
- **Nothing leaves the device** except to the mailbox's own server.
- **Deleting**: business receipts need two steps and can be restored from the trash; refusals show fixed texts, not the server's description.
