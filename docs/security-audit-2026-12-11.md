# Security review — UwUMail client, report overview (DMARC/TLS-RPT/ARF), 11 December 2026

A pass over everything on `feat/business-reports` (commit `e1ba162`) since its base `f3a3b0f`
(`git diff $(git merge-base origin/main HEAD)..HEAD`, about 3.7k lines): reading report mails from
strangers in `crates/uwumail-core/src/reports.rs` (detection, zip/gzip unpacking, DMARC XML via
quick-xml, TLS-RPT JSON, ARF), the store side `store/reports.rs` and the `hidden_clause` in
`store.rs` (lists, folder counts, unread, mark read), `engine/report_ops.rs` (downloads,
parallelism, error cache), the Tauri commands `report_accounts`, `set_reports_separate`,
`report_overview` and the UI in `apps/desktop/src/features/reports/`.

Done with Claude, like the passes before; not an independent firm. Code review plus targeted tests
(`cargo test -p uwumail-core --lib report`, memory measured on the test binary). It leaves out
step-by-step exploits. To report something new see [SECURITY.md](../SECURITY.md).

Note on the diff base: `origin/main` has moved on since the branch started, so
`git diff origin/main..HEAD` also shows main's newer iOS notification tap (`ios_notifications.rs`)
as deleted. That is not part of this branch; merge or rebase onto main before the release so it
isn't dropped.

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Critical | 0 | 0 | 0 |
| High | 0 | 0 | 0 |
| Medium | 1 | 1 | 0 |
| Low | 2 | 1 | 1 |
| Info | 3 | 0 | 3 |

Reports are unauthenticated by nature: anyone can send a mail that looks like one, so made-up
numbers in the overview are expected. The findings are about a stranger's mail costing memory or
outweighing real reports, not about the numbers being trustworthy.

## Findings

| ID | Severity | Area | Location | Cause | Fix | Status |
|---|---|---|---|---|---|---|
| BR-1 | Medium | Parser | `reports.rs` `Feedback.record`, `AuthResults.dkim`, `TlsJson.policies`, `TlsPolicyJson.failure_details` | The lists are deserialized whole and only then cut with `take(MAX_RECORDS)`; an 8 MiB unpacked report of tiny entries becomes ~200 MB of structs, four reads in parallel. | Cap while reading: keep the first N items, skip the rest with `IgnoredAny`. | fixed |
| BR-2 | Low | Overview | `reports.rs` `DomainAcc::add_dmarc` | The policy shown came from the report with the latest claimed `begin`; one report with a far-future begin kept its policy over every real report, and its day landed in the far future. | Policy from the newest mail; `begin` clamped to the mail's date. | fixed |
| BR-3 | Low | Engine/Store | `engine/report_ops.rs` `report_overview`, `store/reports.rs` `report_rows` | Every call loads all report rows of up to 400 days and deserializes all their stored JSON (up to 5000 records each); `m.date >= ?` has no index of its own, so it scans all messages. Memory and time grow with how many big reports strangers send. | Cap the rows (newest N) or a total record budget per overview; or keep per-day aggregates instead of the whole JSON. | fixed: newest 5000 report mails per overview (`MAX_REPORT_ROWS`); per-day aggregates stay a later option |
| BR-4 | Info | Lists | `reports.rs` `kind_of`, `SQL_MATCH`; `store/reports.rs` `hidden_clause`; `report_ops.rs` `without_reports` | Detection uses only subject and attachment names, which the sender picks: in a mailbox that collects reports, any mail can move itself out of the inbox and its notification. | Accepted (opt-in, "Open as mailbox" shows them); optionally require a report MIME type or a real report file once read. | open |
| BR-5 | Info | UI | `reports.rs` `aggregate` (`ip`), `ReportsView.tsx` `copyIp` | `source_ip` is any text up to 255 characters; *Copy IP* copies it as is. | Keep `ip` only when it parses as `IpAddr`. | fixed: `ip_address` keeps only what parses as `IpAddr` |
| BR-6 | Info | Parser | `reports.rs` `unzip` | Offsets from the zip (`u32`) are added with plain `+`; fine on the 64-bit targets built today, would overflow on 32-bit. | `checked_add` if a 32-bit target is ever added. | open |

### BR-1 — Report lists held whole before being cut

- **Severity**: Medium — CVSS 3.1 `AV:N/AC:L/PR:N/UI:R/S:U/C:N/I:N/A:L` (4.3)
- **Component**: `crates/uwumail-core/src/reports.rs`
- **Impact**: A mail from anyone that looks like a report is read when the overview opens. The
  unpack budget (8 MiB) bounds the bytes, but not the number of list entries: a DMARC report of
  empty `<record/>` elements or a TLS report of empty `{}` entries yields about a million entries,
  each a struct of several `String`s, before `take(MAX_RECORDS)` runs. Measured: ~200 MB peak for
  one such report; four are read in parallel (`PARALLEL`), so close to 1 GB on a phone.
- **Fix**: `capped::<_, _, N>` (`deserialize_with`) keeps the first N items and skips the rest
  with `IgnoredAny` as they are read; used for `record`, `policies`, `failure-details`
  (`MAX_RECORDS`) and the DKIM results of a record (`MAX_NAMES`).
- **Regression test**: `huge_lists_are_not_kept_whole` (a report filled to the unpack limit with
  empty entries reads to exactly `MAX_RECORDS`). Peak memory of that test dropped from ~207 MB to
  ~46 MB (the two 8 MiB inputs themselves included).

### BR-2 — A far-future period outweighs real reports

- **Severity**: Low — CVSS 3.1 `AV:N/AC:L/PR:N/UI:R/S:U/C:N/I:L/A:N` (4.3)
- **Component**: `crates/uwumail-core/src/reports.rs`
- **Impact**: The domain's published policy was taken from the report whose `date_range/begin` was
  largest. A single made-up report with a begin decades ahead kept its policy (e.g. a wrong `p=`)
  in the overview for as long as it was in the window, whatever real reports came later, and put a
  bar on a far-future day.
- **Fix**: the policy comes from the newest mail that has one (reports are sorted newest first);
  `begin` is clamped to the mail's date for the daily bucket.
- **Regression test**: in `sums_reports_per_domain`, a report with `begin` far in the future and an
  older mail date loses its policy to a newer real one, and no day is after 2026.

### BR-3 — The overview grows with every report

- **Severity**: Low — CVSS 3.1 `AV:N/AC:L/PR:N/UI:R/S:U/C:N/I:N/A:L` (4.3)
- **Component**: `crates/uwumail-core/src/engine/report_ops.rs`, `store/reports.rs`
- **Impact**: Each `report_overview` call (also on every poll while `pending > 0`) reads all report
  rows since `days` (up to 400) and parses the stored JSON of each. A stranger who gets many large
  report mails delivered makes every opening of the overview slow and memory-heavy; reading is
  bounded per mail, not in total. `report_rows` filters on `m.date` across all messages, which no
  index serves on its own.
- **Recommended fix**: `LIMIT` the rows to the newest few thousand and count the rest as cut, or
  stop adding records once a total budget (e.g. 200k records) is reached; longer term keep
  per-day/per-source sums in `report_data` instead of the whole JSON.

## Fixes

On `feat/business-reports`, uncommitted in the worktree at the time of this review; each with
tests.

- **BR-1**: `capped` in `reports.rs`, applied to the four lists above.
- **BR-2**: `DomainAcc::policy_at` removed; policy from the newest mail; `begin` clamped.

`cargo test -p uwumail-core --lib report` (9 tests), `cargo clippy -p uwumail-core --all-targets
-- -D warnings` and `cargo fmt --all --check` pass.

## What held up

- **Archives**: zip via the central directory with every offset read by `get` (no indexing), at
  most 16 entries, stored and deflate only; gzip and deflate read through `take(budget + 1)`, one
  8 MiB budget per mail across all parts; mails over 4 MiB are neither downloaded (`size`) nor
  parsed. The existing tests cut a zip at every byte and bend 2000 random bytes without a panic.
- **XML/JSON**: quick-xml expands no custom entities; serde_json's depth limit applies; deep
  nesting is covered by a test. Every field is cut to 255 characters (by chars, not bytes).
- **No panics on input**: no `unwrap`/indexing on report data; sums are `saturating_add`; days and
  ISO dates of any `i64` give `None`/a string, never a panic; `kind_of` slices the same lowercased
  string it searched.
- **SQL**: `SQL_MATCH` and `hidden_clause` are constants; all values are bound parameters. The
  `LIKE` patterns with several `%` stay linear on hostile input (SQLite stops a `%` scan once the
  rest can't match; checked with 40k-character `!` strings).
- **Error cache**: `report_data` is keyed by the local message id and written only from this
  device's own reading; parse errors stay, download errors are retried after an hour. Rows go with
  the message (`ON DELETE CASCADE`).
- **Tauri commands**: no new capability; `set_reports_separate` checks the account exists, `days`
  is clamped to 1..=400.
- **UI**: every report value (domains, IPs, org names, forensic From and Subject) is React text;
  no `href`, no HTML, no link built from report data. i18n's `escapeValue: false` is safe since
  React escapes. "Open latest" opens a local message id from the store.

---

# Security review — UwUMail client, sender groups, assigning/done and report summary, 11 December 2026

A second pass on the same day, over `feat/business-groups` since `77c6ac2`
(`git diff 77c6ac2..HEAD -- . ':!Cargo.lock' ':!pnpm-lock.yaml'`, about 3.5k lines): the report
summary as a local notification (`show_report_digest` in `src-tauri/src/lib.rs`,
`features/reports/useReportDigest.ts`, `lib/reportDigest.ts`), sender groups
(`store/groups.rs`, `engine/group_ops.rs`, the five commands in `src-tauri/src/account.rs`),
assigning and done as IMAP/JMAP keywords and as Outlook categories over EWS (`categories.rs`,
`engine/assign_ops.rs`, `store/assist.rs` `set_marks`) and the keyword exception for Microsoft
accounts in `imap.rs` `sync_folder`. Neighbouring code read where the new code leans on it
(`vacation.rs` `ews_call`, `shared.rs` `client`, `calendar/xml.rs`, `notify.rs`,
`mail_notifications.rs`, `reports.rs`).

Done with Claude, like the passes before; not an independent firm. Code review plus targeted
tests. It leaves out step-by-step exploits. To report something new see [SECURITY.md](../SECURITY.md).

## Counts

| Severity | Found | Fixed | Open |
|---|---|---|---|
| Critical | 0 | 0 | 0 |
| High | 0 | 0 | 0 |
| Medium | 0 | 0 | 0 |
| Low | 3 | 1 | 2 |
| Info | 3 | 0 | 3 |

## Findings

| ID | Severity | Area | Location | Cause | Fix | Status |
|---|---|---|---|---|---|---|
| BG-1 | Low | Categories | `categories.rs` `keywords_of`, `engine/assign_ops.rs` `read_categories` | Exchange maps the `Keywords` header of incoming mail to its categories (MS-OXCMAIL, `PidNameKeywords`). A sender can deliver mail already marked "Erledigt" (it drops out of the *Open* filter) or "Zugewiesen: <name>", in UwUMail and in Outlook alike. The client can't tell these categories from ones a colleague set. | Tenant side: a transport rule that removes the `Keywords` header from mail from outside the organisation; mention it in the shared-mailbox docs. Client side at most a hint that marks of Microsoft 365 mail come from Outlook. | open |
| BG-2 | Low | Notification | `lib/reportDigest.ts` `digestLines`, `src-tauri/src/lib.rs` `show_report_digest` | The summary puts each report's domain into a system notification. That domain is any text up to 255 characters from a stranger's (unauthenticated) report mail, so the notification could carry their words under UwUMail's name. Markup and control characters were already handled (`notification_text`, `markup_escape`). | Only domains that are host names (A-labels, at least one dot, ≤ 253) make a line; others stay in the overview. | fixed |
| BG-3 | Low | EWS | `engine/assign_ops.rs` `read_categories`, `vacation.rs` `ews_call` (`MAX_ANSWER` 512 KiB) | One FindItem reads up to 500 categorised inbox mails with all their categories. A mail may carry many categories of up to 255 characters, and via BG-1 a stranger can set them; one or two such mails push every answer over 512 KiB, so each round fails and the marks here stay as they were (logged, no loss). | Read in pages (`Offset`, e.g. 100 per call); a page that is too big marks the round incomplete (`complete = false`) instead of failing it; or a higher cap for this call only. | open |
| BG-4 | Info | Categories | `categories.rs` `marks_by_message_id`, `store/assist.rs` `set_marks`, `assign_ops.rs` `write_categories` | Mail is matched by Message-ID, which the sender picks. A second mail with a known Message-ID (anyone in the thread knows it) shares marks with the real one: on reading, the entries collapse in a map (the older one, listed last, wins); on writing, every item with that ID in the folder is updated. | Accept (needs a sender in the thread, changes only marks); optionally prefer the item that matches the local mail's date/size, or skip IDs that occur twice. | open |
| BG-5 | Info | Groups/Store | `store/groups.rs` `rule_match` (used by `hidden_clause`, `view_clause`, `folders`, `list_threads`, `unread_ids`) | The `EXISTS` subquery compares each inbox message against all rules: the `OR` with the domain test keeps `sender_group_rules_by_rule` from being used, and `json_extract` of the sender runs per rule row. With the allowed 50 × 500 rules every list and count does messages × 25 000 comparisons. Only the person sets rules; not measured. | Exact addresses through the index (`r.rule = sender`), domains through the sender's own domain and its parents (`r.rule IN ('@a.b.example', '@b.example', …)`), or a stored lowercase sender column. | open |
| BG-6 | Info | Groups | `store/groups.rs` `hidden_clause`, `engine/group_ops.rs` `without_hidden` | Groups match the `From` address, which a sender can forge: mail that claims a grouped sender leaves the inbox and doesn't notify. Same model as blocked senders. | Accepted (the person chose the sender; the mail is in the group's view and still in the folder lists outside the inbox). | open |

### BG-1 — Senders can preset Outlook categories

- **Severity**: Low — CVSS 3.1 `AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:L/A:N` (5.3, rated down: marks only, mail stays visible under *All*)
- **Component**: `crates/uwumail-core/src/categories.rs`, `engine/assign_ops.rs`
- **Impact**: In a shared Microsoft 365 mailbox a stranger's mail can arrive as done (hidden by
  the *Open* filter) or assigned to someone, so nobody picks it up. Outlook shows the same, so it
  is not UwUMail's own weakness, but the new feature now relies on these categories.
- **Recommended fix**: strip `Keywords` from inbound external mail with an Exchange transport rule
  and say so in the docs; the client has no way to see who set a category.

### BG-2 — A report's domain as notification text

- **Severity**: Low — CVSS 3.1 `AV:N/AC:L/PR:N/UI:R/S:U/C:N/I:L/A:N` (4.3)
- **Component**: `apps/desktop/src/lib/reportDigest.ts`
- **Impact**: Report detection only looks at subject and attachment names (BR-4), and
  `policy_published/domain` is free text. With the summary switched on, a made-up report put up to
  120 characters of the sender's text per line into a desktop notification that comes from
  UwUMail, outside the report view.
- **Fix**: `digestLines` keeps only domains matching a host-name pattern (labels of letters,
  digits, `-`, `_`, at least one dot, at most 253 characters). Stored reports from before are
  covered too, since the filter runs on the overview.
- **Regression test**: `reportDigest.test.ts` "leaves out domains that aren't host names".

### BG-3 — Big category lists stop the read-back

- **Severity**: Low — CVSS 3.1 `AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:L` (5.3, rated down: only the marks' freshness)
- **Component**: `engine/assign_ops.rs` `read_categories`
- **Impact**: the categories read back every 5 minutes fail for as long as the stuffed mails are
  among the newest 500 categorised inbox mails; Outlook's changes don't arrive meanwhile.
- **Recommended fix**: paged FindItem as above; an oversized page counts as incomplete.

## Fixes

On `feat/business-groups`, uncommitted in the worktree at the time of this review.

- **BG-2**: host-name filter in `apps/desktop/src/lib/reportDigest.ts` with a test.

`pnpm --filter @uwumail/desktop test`, `typecheck`, root `pnpm format:check`, `cargo fmt --all
--check`, `cargo clippy -p uwumail-core --all-targets -- -D warnings` and `cargo test -p
uwumail-core` pass (Rust unchanged by this pass).

## What held up

- **SQL**: `rule_match`, `hidden_clause` and `view_clause` are built from constants; the group id
  of a view is a bound parameter (`?N`), rules and names are bound everywhere. Domain rules
  compare by length with `substr`, not `LIKE`, so `_`/`%` in a domain are no wildcards and
  `evil-example.com` doesn't pass for `@example.com` (tested).
- **Tauri commands**: no new capability. Group names 1–60 characters, icon keys ASCII
  letters/digits/`-` up to 32, rules through the same `sender_entry` as blocked senders (address
  or `@domain` that parses as a host), at most 50 groups and 500 rules each, the group must exist.
  `set_assignee` takes only `zugewiesen:` keywords that pass `is_own_keyword` (≤ 64 bytes, IMAP
  atom characters); the name sent to Outlook goes through `checked_name` (no control characters,
  ≤ 64 characters, ≤ 255 bytes with the prefix).
- **Keyword encoding**: `keyword_of` writes only `a-z0-9.-@_+` and `+hh`, ≤ 64 bytes, the same as
  `lib/assignment.ts`; `name_of` reads `+hh` with `get` (no slicing past the end) and invalid UTF-8
  lossily.
- **EWS requests**: every value from the account, the store or a server answer (address,
  Message-ID, folder name, folder id, item id, change key, category) goes through `xml::escape`;
  the element name an update repeats (`kind`) is kept only when it is ASCII letters in the types
  namespace.
- **EWS answers**: `ews_call` reads at most 512 KiB with 20 s timeouts; `xml::parse` has depth,
  element and text limits; quick-xml expands no custom entities; `ResponseClass="Error"` anywhere
  fails the call. No `unwrap` or indexing on answer data (`assigned_name` uses `get(..)`).
- **Token**: goes only to the built-in `EWS_URL` (the `ews_url` field is changed in tests only),
  over the shared client with redirects off; `X-AnchorMailbox` is the account's own mailbox
  address; personal Microsoft accounts are left out by address and by the token's owner.
- **Notifications**: title cut to 80, body to 5 lines of 120 characters with control and hidden
  characters removed, Pango markup escaped on Linux, XML escaped in Windows toasts, held back in
  quiet hours.
- **IMAP exception**: Microsoft accounts only skip reconciling keywords from the server (Exchange
  keeps none); flags and deletions sync as before.
