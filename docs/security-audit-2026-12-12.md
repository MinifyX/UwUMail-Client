# Security review — UwUMail client 0.13.0-beta.9, 12 December 2026

Everything between `v0.13.0-beta.8` and `origin/main` `f7d280f`
(`git diff v0.13.0-beta.8..f7d280f -- . ':!pnpm-lock.yaml' ':!Cargo.lock'`, about 470 added lines in 27 files):

- #80: guessed codes the server marks `autofill` (`jmap_verification.rs`, `VerificationCodeBar.tsx`).
- #82: the "Open link – host" button and the `foreign` flag.
- #81: offline backoff (`engine.rs` `sync_loop`/`retry_delay`, `lib/reconnect.ts`).
- #83: the iOS avatar button.
- #84: the mobile folder tree (`MobileMailboxes.tsx`).
- #85: drag and drop into folders and labels (`threadDrag.ts`, `ThreadRow.tsx`, `ThreadList.tsx`, `MailboxNav.tsx`,
  `LabelNav.tsx`, `state/ui.ts`, `state/undo.ts`). It also sets `dragDropEnabled: false` in `tauri.conf.json` and
  `tauri.macos.conf.json`. The drop logic lives in `@uwusuite/design` 1.25.0 `src/lib/dragDrop.ts`.

Done with Claude, like the passes before; not an independent firm. It was a code review. The server side was
checked against UwUMail-Server `docs/verification-codes.md` (v0.48.0, v0.49.0). The B9-1 fix has a unit test. This
report leaves out step-by-step exploits. To report something new, see [SECURITY.md](../SECURITY.md).

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Medium | 1 | 1 | 0 |
| Low | 2 | 0 | 2 |
| Info | 3 | 0 | 3 |

## Findings

| ID | Severity | Location | Cause | Fix | Status |
|---|---|---|---|---|---|
| B9-1 | Medium | `tauri*.conf.json` `dragDropEnabled: false`, app shell | Tauri's native drop handling is off because HTML5 drag and drop on Windows needs that. As a result, files and links dropped from the OS reach the webview. If no element takes the drop, the webview loads it as the top-level page: a foreign page or local file replaces the app, and the link check is skipped. No IPC is exposed, because no capability lists remote URLs. | `lib/noForeignDrops.ts`: document listeners on `dragover` and `drop` cancel any drop that no target took. Text dropped into a field still works. A Rust navigation guard (`on_navigation`, app origin only) is still open as an extra layer. | fixed |
| B9-2 | Low | `engine.rs` `sync_loop` | `failures` is reset whenever the account was `Idle` when an error arrived. A half-broken server (sign-in and first sync work, then it fails) therefore gets a fresh sign-in and full sync about every 10 s instead of a backoff to 5 min. The rate stays bounded and no timers leak. | Reset only after the account has stayed `Idle` for about 2 min. | open |
| B9-3 | Low | `jmap_verification.rs` `parse_at`, `VerificationCodeBar.tsx` | The client now trusts the server's `autofill` for guesses. Servers older than 0.48.0 also set it after a DMARC pass on SPF alone. Opening a link still goes through `requestOpenLink`, `https` only, on the origin or below it. | Server 0.48.0 or later is needed for the stricter rule (production runs 0.49.0). Option: read a server version or capability and keep the old rule below it. | open |
| B9-4 | Info | `MailboxNav.tsx` `onDrop`, `state/ui.ts` `hideThreads` | A dropped conversation that stays in the list (unified view, a move that changed nothing) stays hidden until restart. | Show hidden ids again once the move has settled. | open |
| B9-5 | Info | `codes.banner.linkGuessed` | The banner says "You open links yourself", but the same hint now shows an open button. | Reword it. | open |
| B9-6 | Info | `notify.rs` `code_notification` | The notification for a `foreign` link carries no "Other domain" warning. | Skip it for `foreign` links or add the warning. | open |

## What held up

- **Link opening**:
  - Both buttons go through `requestOpenLink` with the same checks and confirm setting as the reader.
  - The Rust `link()` check is unchanged: `https` only, no user info, host on the origin or below it, length cap, URL re-serialised.
- **Host label**:
  - The host comes from `URL.hostname`, so IDNs show as punycode.
  - Long hosts are cut from the front.
  - Text is rendered without an HTML sink.
- **Drag and drop data**:
  - Rows come from the design module's own drag state, never from `DataTransfer`, so a foreign drag of the same type moves nothing.
  - Drops are refused on:
    - folders that can't hold mail
    - read-only shared mailboxes
    - the source folder
    - other accounts
  - The drop filters again to the target's account.
  - Undo and failure bring hidden rows back.
- **Reconnect**: listeners are removed on unmount. Retries are triggered by the user (`online`, window shown) and happen only while an account is offline.
- **Rust**: no panics in the new code, and `retry_delay` is capped.
- **#83, #84**: layout only, with no new data flow.
