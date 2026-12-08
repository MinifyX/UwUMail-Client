# Security review — UwUMail client, approvals for AI assistants, 8 December 2026

A pass over everything on `feat/ai-approvals` since v0.13.0-beta.1
(`git diff v0.13.0-beta.1...feat/ai-approvals`, about 3.1k lines): the approvals AI assistants
connected over MCP wait for (`urn:uwumail:jmap:mcp`, `McpApproval/get` and `/set`, UwUMail-Server
`docs/jmap-mcp.md`) in `crates/uwumail-core/src/jmap_mcp.rs` and `engine/mcp_ops.rs`, the push type
`McpApprovalRequest` (`jmap_push.rs`, `engine/push_ops.rs`) and its notifications (`notify.rs`,
`src-tauri/src/desktop.rs`, `ios.rs`, `crates/uwumail-android/src/host.rs`, the Kotlin
`Notifications.kt`, `NotificationActionReceiver.kt`, `Launch.kt`), the four Tauri commands
`mcp_approvals`, `mcp_approval`, `mcp_decide`, `ai_draft`, the dialog and banner in
`apps/desktop/src/features/approvals/`, the `$aiDraft` note on drafts and the *Not for AI* label
(`$notforai`, `jmap.rs`, `assist_ops.rs` `set_keywords`, `LabelSettings.tsx`).

Done with Claude, like the passes before; not an independent firm. Code review only, nothing was
built or run. It leaves out step-by-step exploits. To report something new see
[SECURITY.md](../SECURITY.md).

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Critical | 0 | 0 | 0 |
| High | 0 | 0 | 0 |
| Medium | 1 | 1 | 0 |
| Low | 1 | 1 | 0 |
| Info | 3 | 3 | 0 |

The attacker in AP-1 is an assistant steered by text it read (prompt injection), which is exactly
what approvals are there to stop; the server's own binding of an approval to the event's ETag
still holds. AP-2 is a privacy promise the app's own assistant doesn't keep under one setup. None
of the findings lets a page, a mail, another app or a push approve anything.

## Findings

| ID | Severity | Area | Location | Cause | Fix | Status |
|---|---|---|---|---|---|---|
| AP-1 | Medium | Approvals | `jmap_mcp.rs` `read_details`; `ApprovalsDialog.tsx` `ApprovalDetails` | A change of an event comes as kind `invite` with `details.changes` (every property with old and new value); the app drops `changes` and shows only title, start, duration and attendees. | Read `changes` with bounds and show each as plain text "old → new"; offer only *Reject* when it can't be read. | fixed (changes read with bounds and shown as text; cut or unreadable: only *Reject*) |
| AP-2 | Low | Not for AI | `engine/assist_ops.rs` (device and foreign paths) | Nothing in the app's own assistant looks at `$notforai`; on a mailbox whose server has MCP but no assistant, its mail goes to this device's providers, automatic labels included. | Leave out mails (and threads) with `$notforai` in every path that sends to a device provider or a foreign server. | fixed (see Fixes for what stays local) |
| AP-3 | Info | Approvals | `jmap_mcp.rs:18` `KINDS` | The spec's kind `vacationOff` is missing: such approvals are dropped, never ring and can't be declined in the app. | Add `vacationOff` with its own view ("switch the vacation reply off"). | fixed |
| AP-4 | Info | Approvals | `jmap_mcp.rs:198` `id`, `read_list`; `lib.rs:1110`, `1120`; `host.rs:304` | Ids take any printable ASCII and duplicates are kept; the commands pass `approval_id` on unchecked. React keys collide on duplicates. | Same as BK-2: JMAP `Id` characters only, first of equal ids, check in the commands. | fixed |
| AP-5 | Info | Approvals | `jmap_mcp.rs:228` `read_items` | Recipients, attendees and attachments are cut at 500 and unreadable entries dropped without a hint, unlike the text (`textCut`). | Count what was cut or dropped and show a warning (or offer only *Reject*). | fixed (warning, only *Reject*) |

### AP-1 — Changes of an event are not shown in its approval

- **Severity**: Medium — CVSS 3.1 `AV:N/AC:H/PR:N/UI:R/S:U/C:L/I:L/A:N` (4.2)
- **Component**: `crates/uwumail-core/src/jmap_mcp.rs`, `apps/desktop/src/features/approvals/ApprovalsDialog.tsx`
- **Impact**: An assistant that changes an event the person organizes (`update_event` on the server)
  asks with kind `invite`; on *Approve* the server sends the change to every attendee in the person's
  name. The server lists in `details.changes` every JSCalendar property that changes, with old and
  new value — for example the whole new description, a new location, a moved calendar. The app
  shows none of it, and the server's `summary` doesn't name the change either. An assistant steered
  by a mail (prompt injection) can put a phishing link or private text it read elsewhere into the
  description of a meeting; the person sees an approval that looks like a plain invitation with the
  same title, time and attendees, and approves something they never saw. The approval is "exactly
  what will happen" (spec) only for the fields the app shows.
- **Evidence** (code review):
  - `jmap_mcp.rs:287-295`: the `invite | respond | cancel` arm reads `title`, `start`, `duration`,
    `attendees`, `participation`, `note`; `changes` is not read and `Details` (`jmap_mcp.rs:76-113`)
    has no field for it.
  - `ApprovalsDialog.tsx:204-228`: the view shows event, when, answer, attendees and note only.
  - Server side (read only): UwUMail-Server `crates/uwumail-mcp/src/tools/calendar.rs:1327` uses
    `kind: "invite"` for a change, `:1216-1218` puts `changes` into `details`; `docs/jmap-mcp.md`
    describes `"changes": [{ "property", "old", "new" }]`. The server's own question on the MCP side
    names the changes (MCP-4, `calendar.rs:1172-1187`); the app's doesn't.
- **Recommended fix**: Add `changes: Vec<EventChange { property, old, new }>` to `Details`, read
  with the same bounds (property a short `line`, old and new values as `block` text; non-string
  JSON values as compact JSON, cut). In the view, show a "Changes" row whenever `changes` is not
  empty, each as plain text "property: old → new" (React text, `whitespace-pre-wrap`), and title the
  approval as a change rather than an invitation. When `details.changes` is present but not an
  array of readable entries, show a warning and offer only *Reject*.
- **Regression test**: in `jmap_mcp.rs` tests, an `invite` approval with
  `changes: [{ property: "description", old: null, new: "<a href=…>pay here</a>" }]` reads into
  `details.changes` with the markup kept as text; in `ApprovalsDialog.test.tsx`, the detail of such
  an approval shows the new description literally and adds no element.

### AP-2 — "Not for AI" isn't kept by the app's own assistant on device and foreign paths

- **Severity**: Low — CVSS 3.1 `AV:N/AC:H/PR:N/UI:R/S:U/C:L/I:N/A:N` (3.1)
- **Component**: `crates/uwumail-core/src/engine/assist_ops.rs`
- **Impact**: The label's text in the app says AI assistants can't read or change mails with it
  (`labels.notForAI.description`), and the spec says the mail "and every mail in its thread, is
  hidden from every AI assistant". The server keeps that for its own assistant and MCP. The app's
  assistant, though, works on this device's providers (or lends the mail to another UwUMail server
  as foreign mail) for every mailbox whose server has no `urn:uwumail:jmap:assist` — which includes
  a UwUMail mailbox whose server offers MCP but not the assistant. There, mails with `$notforai`
  (set in the webmail, by a Sieve rule `addflag "$notforai"` on delivery, or in the app) go to a
  cloud provider: on request (summary, spam check, events, reply context) and automatically
  (auto-labels for new inbox mail, given the person switched auto-labels on and consented to the
  provider).
- **Evidence** (code review):
  - `assist_ops.rs:172-181` `assist_target`: a JMAP account without assist options is
    `Target::Device`; `:185-193` `ai_target` makes it `Foreign` when a server is chosen.
  - `assist_ops.rs:2016-2023` `auto_label` runs for every account whose target is `Device` and then
    `label_message` (`:1729`) with the model target; no keyword check.
  - Device or foreign branches of summarize (`:998`), compose (`:848`), spam check (`:1057`),
    events (`:1208`), estimate (`:1296`) and labels (`:1882`, `:2118`) take the mail's text as
    stored.
  - `grep NOT_FOR_AI` finds it only in `jmap.rs` (keeping the keyword) and `set_keywords` (allowing
    it); no assist path reads it.
- **Recommended fix**: One helper `hidden_from_ai(&Message) -> bool` (keyword `$notforai`, or any
  message of its thread with it) and use it in every path that sends mail text to a device provider
  or a foreign server: skip such mails in `auto_label` and `label_with_ai`, leave them out of thread
  prompts (summary, reply context), and refuse a direct request with a clear error code
  (`notForAi`) that the page shows as a fixed text. Server targets stay as they are (the server
  enforces it).
- **Regression test**: an engine test with a JMAP account without assist options, a device
  provider stub that records prompts, and an inbox mail with `$notforai`: `auto_label` and
  `assist_summarize` (mail and thread) send nothing of it to the provider; the same mail without the
  keyword is sent.

### AP-3 — Approvals of kind `vacationOff` are dropped

- **Severity**: Info — no CVSS (no attacker gain; nothing runs without a yes)
- **Component**: `crates/uwumail-core/src/jmap_mcp.rs`, `engine/push_ops.rs`
- **Impact**: The spec and the server (`uwumail-jmap/src/mcp.rs:130`,
  `uwumail-mcp/src/tools/rules.rs:1416`) know the kind `vacationOff`. `read_approval` returns `None`
  for it, so the approval is missing from the list and the banner, a push for it is read again,
  found "gone" and doesn't ring (`mcp_ops.rs:184-190`), and the person can't decline it in the app.
  It waits until it expires; the person can only see it in the webmail or portal.
- **Evidence**: `jmap_mcp.rs:18` (`KINDS` without `vacationOff`), `:316` (`one_of(kind, KINDS)?`);
  `push_ops.rs:207` empties an unknown pushed kind.
- **Recommended fix**: Add `vacationOff` to `KINDS`, read its (empty or `isEnabled: false`) details,
  give it an icon and a view ("switch the vacation reply off") and the i18n keys.
- **Regression test**: `read_approval` of a `vacationOff` approval is `Some`; the dialog test shows
  it among the waiting ones.

### AP-4 — Approval ids not held to JMAP `Id` characters, duplicates kept

- **Severity**: Info — no CVSS (needs a hostile or buggy server)
- **Component**: `jmap_mcp.rs`, `src-tauri/src/lib.rs`, `crates/uwumail-android/src/host.rs`,
  `ApprovalsDialog.tsx`
- **Impact**: Same class as BK-2. `id` (`jmap_mcp.rs:198-201`) takes any printable ASCII up to 255
  (spaces excluded, but `/`, `~`, `"` and others in), and `read_list` (`:334-345`), `read_items`
  keep duplicates. The page uses them as React keys (`${accountId}/${id}`, `email.id`, `entry.id`,
  and `person.email` at `ApprovalsDialog.tsx:97`); equal keys can make React drop or repeat rows on
  update, so a list of mails to delete or of recipients can show differently from the server's.
  `mcp_approval` and `mcp_decide` (`lib.rs:1110`, `:1120`) and the Android `approvalAction`
  (`host.rs:304-321`) pass `approval_id` on without a check (JSON-encoded, and the JSON pointer in
  `decide` is escaped, so no injection).
- **Recommended fix**: `id` takes only `[A-Za-z0-9_-]{1,255}` (RFC 8620 §1.2); `read_list` and
  `read_items` keep the first of equal ids; the commands and `approvalAction` refuse other ids with
  `Error::invalid`; key people by index and email.
- **Regression test**: `read_list` with two approvals of the same id and one with `id: "q/1"` keeps
  one; `mcp_decide` with `approval_id: ""` is `invalid_input` without a request.

### AP-5 — Long lists are cut without a hint

- **Severity**: Info — no CVSS (the server's default `smtp.max_recipients` is 100)
- **Component**: `jmap_mcp.rs`
- **Impact**: `read_items` (`jmap_mcp.rs:228-230`) keeps at most 500 recipients, attendees,
  attachments or entries and silently drops entries it can't read (for example a recipient whose
  address is not a string or is empty after cleaning). The text has `textCut`; the lists have no
  such flag, so on a server set to more than 500 recipients, or with an entry the app can't read,
  the person approves a mail to more people than shown.
- **Recommended fix**: Count cut and dropped entries per list (`listsCut: bool` or per-list
  counts) and show a warning in the detail; for a `send` with dropped recipients, offer only
  *Reject*.
- **Regression test**: `read_details("send", …)` with 501 recipients and one `{ "email": 5 }`
  reports the cut; the dialog shows the warning.

## Fixes

All on `feat/ai-approvals`, before the tag; each with tests.

- **AP-1**: `Details` has `changes` (`EventChange { property, old, new }`) and `changesCut`.
  `read_changes` reads `details.changes` with bounds: at most 200 changes, the property a one-line
  text (500 characters), old and new values as multi-line text (100k characters), anything but a
  string as compact JSON, `null` as none. `changesCut` is set when `changes` is there but not a
  list (`null` counts as none), an entry has no readable property, there are more than 200, or a
  value or property was cut. The dialog shows a *Changes* row whenever there are changes, each as
  React text "property: old → new" (`PlainText`, `whitespace-pre-wrap`), names such an approval
  "Change an event" when the server's sentence is missing, and with `changesCut` shows a warning
  and offers only *Reject*. Tests: `reads_the_changes_of_an_event_as_text`,
  `says_when_the_changes_cant_be_read_in_full` (`jmap_mcp.rs`); "shows every change of an event as
  plain text" (markup stays text, no element) and "offers only reject when the changes of an event
  can't all be shown" (`ApprovalsDialog.test.tsx`). The demo has such an approval (`q15`). Android
  shows the same page, so it has no view of its own to change.
- **AP-2**: `Store::not_for_ai` says whether a mail or any mail of its conversation (same account
  and thread) has `$notforai`. For every target but the mailbox's own UwUMail server (which keeps
  the label itself): summary (mail and conversation), spam check, events, "label again" and their
  estimates are refused with the assist error `notForAi` before consent is asked and before
  anything is sent (estimates give no tooltip); the page shows it as a fixed text
  (`assist.error.notForAi`, code `invalid_input`). Auto-labels and "label now" leave such mail
  alone (no label by rules, detectors or a model); a draft replying to it is written without it as
  context; a label put on such mail by hand doesn't become an example for the model, and examples
  of mail that got the label later are left out of the prompt (`label_shots`). IMAP mail now keeps
  `$notforai` (any case) among its keywords, so the label set in the app or by a Sieve rule survives
  the next sync and counts there too. Tests: `mail_not_for_ai_never_reaches_this_devices_provider`
  (a recording provider stub; mail and conversation refused, nothing of it sent, the same request
  about other mail sent), `labels_and_not_for_ai_are_own_keywords` (`imap.rs`), "assist errors say
  when a mail is not for AI" (`logic.test.ts`). Left as is, on purpose: "label now" for several
  mails skips such a mail silently instead of failing the whole batch; labels without a model still
  learn the sender and token hashes from a label put on by hand (that stays on this device and
  reaches no model); the demo backend doesn't model the keyword.
- **AP-3**: `vacationOff` is in `KINDS`, read like `vacation` (the reply as it is now), with the
  vacation icon, the kind text and a view that says the vacation reply will be switched off. A
  pushed `vacationOff` request now rings on every platform (the notification uses the server's
  sentence or the hidden text, as for the other kinds). Tests: `reads_a_vacation_off_approval`,
  the push in `approvals_are_listed_rung_for_once_and_decided` (integration), "shows switching the
  vacation reply off" (dialog).
- **AP-4**: `jmap_mcp::is_id` takes only `[A-Za-z0-9_-]{1,255}`; `id` uses it (no trimming), so
  approvals, connections, listed mails and entries with other ids are left out. `read_list` keeps
  the first of equal approval ids, and the lists of mails and entries the first of equal ids.
  `check_id` refuses other ids with `invalid_input` in `jmap_mcp::get`/`decide`,
  `Engine::mcp_approval`/`mcp_decide`, the Tauri commands `mcp_approval`/`mcp_decide` and Android's
  `approvalAction`, before any request; a pushed `McpApprovalRequest` with such an id is ignored.
  People are keyed by index and address. Tests: `ids_are_jmap_ids_and_the_first_of_equal_ones_counts`,
  `an_id_that_cant_be_one_is_refused_before_any_request` (`mcp_ops.rs`),
  `rejecting_an_approval_needs_an_id_that_can_be_one` (`uwumail-android` `host.rs`), the pushed
  `q/9` in the integration test.
- **AP-5**: `Details.listsCut` is set when a list (recipients, attendees, attachments, mails,
  entries) had more than 500 entries, an entry the app couldn't read, or wasn't a list at all; the
  dialog then warns and offers only *Reject*, for every kind. Tests:
  `says_when_a_list_shows_less_than_will_happen`, "offers only reject when a list shows less than
  would happen". The yes is withheld by the page; the engine itself doesn't read the approval again
  before sending a yes.
- **Outcome `scope_removed`** (`failed`): shown as a sentence ("the assistant may no longer do this,
  or it is switched off for this mailbox") instead of the raw code.

## What held up

- **Plain text only**: every text in an approval (summary, connection name, subjects, mail text,
  names, notes, attachment names, entries, outcome) and the `$aiDraft` connection name reach the page
  as React text (`PlainText`, `whitespace-pre-wrap`, `dir="auto"`); no `dangerouslySetInnerHTML`,
  `innerHTML`, markdown or links in the change. i18next runs with `escapeValue: false`, but its
  output is rendered as React text, so `{{name}}` with markup stays text. One-line texts lose control,
  direction and invisible characters in Rust (`notification_text`), multi-line ones control and
  direction characters (`block`); test with `<b>` and U+202E.
- **Only `approved` or `declined`**: `decide_arguments` sends exactly one of the two from a `bool`;
  the status read back is held to the six spec states. Approving needs `enabled` in the session
  (`mcp_ops.rs:98`); declining works while MCP is off, as the spec allows.
- **No approve without a click**: the only `decide.mutate(true)` is the *Send*/*Approve* button's
  `onClick`; the modal dialog's first focusable element is *All approvals*, not that button. Opening
  from a notification or the banner only selects the approval. Android's notification has *Look*
  (opens) and *Reject* only; `approvalAction` refuses any action but `reject` and always calls
  `mcp_decide(…, false)`.
- **Android**: `NotificationActionReceiver` is `exported="false"`; both PendingIntents are explicit
  (component set) and `FLAG_IMMUTABLE`, so no other app can send or fill them. `ACTION_OPEN_APPROVAL`
  on the exported `MainActivity` needs the per-install launch token (`Launch.kt:38-44`), as
  `OPEN_MESSAGE` does; a forged one is ignored, and even a valid one only opens the dialog.
- **Notifications**: title and buttons come from the app's own strings (cleaned, `with_approvals`),
  the body is the server's sentence cleaned to one line, or the hidden text when "Show sender and
  subject" is off; quiet hours silence them on every platform. Linux bodies are markup-escaped,
  Windows toasts XML-escaped; Android shows plain text with a public version that only says
  something waits (`VISIBILITY_PRIVATE`).
- **Tauri commands**: the four new commands are app commands like the others; no new capability,
  plugin or permission, and the capability files are unchanged (the page only listens to events).
  `mcp_approval` and `mcp_decide` need a stored JMAP account whose own session offers MCP
  (`mcp_client`); unknown, IMAP or shared-view accounts are refused before any request.
- **Own account only**: `Session::parse` sets `mcp` only when the capability is in the session and
  in the login's own `accountCapabilities` (test `mcp_follows_the_session_and_the_own_account`);
  `shared_view` clears it. A pushed `McpApprovalRequest` is taken only for the session's own
  `accountId`, read again from the server, and rings once per approval.
- **Push subscription**: approvals are named in `types` only next to the sign-in codes, always to an
  endpoint with keys, so they travel encrypted like the rest.
- **Answers bounded**: 500 approvals, 500 entries per list, 1M characters of text, 500 characters per
  line, 64 per date, on top of the client's answer limit.
- **Nothing stored or logged**: approvals live in the engine's memory (ids only) and the query cache;
  logs name the account id and the error, never approval content. `aiDraft` in a local draft holds
  only the connection name.
- **Not for AI label**: `set_keywords` lets through `$notforai` as the one `$` keyword; `$aidraft`
  stays server-set and only shows on drafts. Demo and test data use `example.*`/`.test` domains.
