# Space redesign: "Heute" overview

Status: spec, 23.12.2026. Decided by Lorin (direction "Heute-Übersicht"). Two engineers build it
independently: **Client** (`apps/desktop/src/features/space`, phone + desktop) and **Webmail**
(`src/features/space`). Behaviour, copy and states must match; only the shells differ.

Depends on UwUSuite-Design 2.10.0 (PR #55 "Tab-Startseiten"), which the Client must bump to
(today it is on 2.7.0). Design decides the phone tab head: avatar left, round `NavButton`s right
(search first), large title, and the sub-area `Segmented` **fixed at the bottom, directly above
the tab bar** (thumb reach, safe area, hidden while the keyboard is open, 44 pt targets, body-size
labels). Use the slot Design ships for that bar (expected: a `Screen` prop for a bottom bar).
Never hand-build the bar or the head in the app. If 2.10.0 lacks the bottom slot, stop and ask the
main session; Design changes first.

## 1. Problems this fixes

- Space opens on a big textarea + "Speichern" + a whole-page sleeping Nyu ("Alles einsortiert").
- Ten areas in a flat list (pill + sheet on the phone); unclear where Eingang/Aufgaben/Notizen/Journal live.
- Capture feels like a form.

## 2. Information architecture

Four top areas, same order everywhere:

| Area | DE / EN | What it shows |
|---|---|---|
| `home` (new, default) | Heute / Today | Capture bar, cards: Heute fällig, Eingang, Journal, Demnächst; on the phone also the "Mehr" list |
| `tasks` | Aufgaben / Tasks | The task lists as a grouped list: Eingang, Für heute, Bald, Geplant, Irgendwann (each opens the existing bucket list) |
| `notes` | Notizen / Notes | Existing notes pane (search, pinned first, editor) |
| `journal` | Journal / Journal | Existing journal pane (day nav, editor, mood, prompt, photos, links) |

Where the rest goes:

- **Eingang** (captured notes + bucket `inbox` tasks): a card on Heute (preview), its full page is
  the first row of Aufgaben ("Eingang", count = captures + inbox tasks). Same page as today's
  `InboxPane`/`TasksView bucket="inbox"` minus the big capture form (the capture bar replaces it).
- **Planer**, **Jahresrückblick** (`review`/`yearReview`), **Sortiert** (`processed`): phone: a
  "Mehr" `GroupedList` at the bottom of Heute, each row pushes its page. Desktop/webmail: sidebar
  group "Mehr". Pages unchanged inside.
- **Tagesrückblick** (evening `ReviewDialog`): opened from the Heute fällig card's action
  "Tagesrückblick" and from push/notification as today. Row in "Mehr" too.
- **Settings, shortcut, widgets, share sheet, Siri/App Shortcuts, tray, global capture shortcut,
  reminders, deep links** (`openSpaceTask`, `openSpaceReview`, `openSpaceYearReview`,
  `setCaptureOpen(true, text)`, webmail `?task=`, `openSpaceItem`, `openYearReview`): keep working;
  they keep opening dialogs over whatever area is open. `openYearReview` sets area `review` /
  view `yearReview` as today; `openJournal` sets `journal`.

Bucket `today` is renamed in the UI to **"Für heute" / "For today"** so it never clashes with the
Heute overview (`space.area.today` / webmail `space.view.today`). Its tasks keep their meaning.

### State model

Client `useSpaceUi.area` gets `"home"` and becomes the default (was `"inbox"`). `SpaceArea` =
`"home" | "inbox" | "today" | "soon" | "planned" | "someday" | "planner" | "journal" | "review" |
"notes" | "processed"`. A helper maps any area to its top area for the segment/sidebar highlight:

```ts
export const TOP_AREAS = ["home", "tasks", "notes", "journal"] as const;
export type SpaceTop = (typeof TOP_AREAS)[number];
export const topOf = (area: SpaceArea): SpaceTop | null =>
  area === "home" || area === "notes" || area === "journal" ? area
  : (TASK_BUCKETS as string[]).includes(area) || area === "inbox" ? "tasks"
  : null; // planner, review, processed: "Mehr", no segment lit on desktop; phone shows them as pushed pages over Heute
```

Phone only needs one more piece of state: `tasksList: SpaceBucket | null` (which bucket page is
pushed over Aufgaben) and `more: "planner" | "review" | "processed" | null` (pushed over Heute).
Desktop ignores both and uses `area` directly. Webmail mirrors this with `view` (add `"home"`,
default `"home"`, was `"today"`) and the same `topOf`.

## 3. Layouts

### Phone (Client, iOS and Android, via Design `Screen`)

```
[avatar]                     (search) (+)
Space                          ← large title, collapses on scroll
┌ ✎ Was ist dir eingefallen?   🎤 ┐   ← capture bar (Heute + Eingang page only)
┌ Heute fällig            3 ───┐
│ ☐ Steuer abgeben   überfällig│
│ ☐ Ole anrufen          14:00 │
│ Tagesrückblick  ·  Alle (5) ›│
└──────────────────────────────┘
┌ Eingang                 2 ───┐ …
┌ Journal ─────────────────────┐ …
┌ Demnächst ───────────────────┐ …
Mehr: Planer › / Tagesrückblick › / Jahresrückblick › / Sortiert ›
 ─────────────────────────────────
 [ Heute | Aufgaben | Notizen | Journal ]   ← Segmented, fixed above the tab bar
 [ Mail  Kalender  Kontakte  …  Space ]
```

- Head: `Screen largeTitle title={t("nav.section.space")}` ("Space"), `leading` = the shared
  account avatar button from the tab-header PR, `trailing` = search `NavButton` then "+"
  `NavButton` (label "Schnell notieren", opens `CaptureDialog` as a sheet). Android: no "+"
  NavButton, a `Fab` "Schnell notieren" instead (Design rule). `onRefresh` invalidates
  `queryKeys.space`.
- Space accounts (>1): the account sheet behind the avatar gets a "Space-Postfach" choice
  (replaces the sidebar `Select`). Same `useSpaceUi.setAccount`.
- The large title stays "Space" for all four segments (it is the tab name). Pushed pages
  (bucket list, Eingang, Planer, Jahresrückblick, Sortiert, a note) use `Screen` with `title` (small)
  and `onBack`; the bottom Segmented hides on pushed pages.
- Search (trailing NavButton): Design's search field; results in two `ListSection`s
  "Aufgaben" (open tasks whose title or notes contain the text, client-side) and "Notizen"
  (`useSpaceNotes(accountId, "note", text)`). Tap opens the task dialog / the note.
- Lists in Aufgaben and Mehr are `GroupedList` → `ListSection` → `ListRow` with `icon` +
  `iconTone`, count as `trailing`, `chevron` — exactly like "Postfächer". No small plain rows.

Aufgaben rows (icon, iconTone): Eingang `ICONS.inbox` pink · Für heute `ICONS.time` warning ·
Bald `ICONS.agenda` pink · Geplant `ICONS.calendar` success · Irgendwann `ICONS.bookmark` neutral.
Count = `tasksOf(tasks, bucket).length` (Eingang + inbox notes). A second section below: "Erledigt"
is **not** added (out of scope).

Mehr rows: Planer `ICONS.overview` pink · Tagesrückblick `ICONS.review` warning (opens
`ReviewDialog`, no push) · Jahresrückblick `ICONS.history` success · Sortiert `ICONS.ai` neutral.

### Desktop app (Client) and Webmail ≥ 900 px

Sidebar (Client 220 px, webmail 240 px, existing container and row styling):

```
[Space-Postfach ▾]         (only with >1 Space account; client)
[+ Schnell notieren]       (existing primary button, opens CaptureDialog)
 ☀ Heute
 AUFGABEN                  (SidebarHeading)
 ⌂ Eingang          2
 ⏱ Für heute        3
 ▦ Bald             1
 ▣ Geplant          4
 ⚑ Irgendwann
 ✎ Notizen
 ▤ Journal
 MEHR                      (SidebarHeading)
 ▥ Planer
 ⟲ Rückblick / Jahresrückblick
 ✦ Sortiert
```

Content of Heute: page title "Heute" + date line as subtitle ("Mittwoch, 23. Dezember"), capture
bar full width, then cards in a CSS grid: one column below 760 px content width, two columns
above (`grid-template-columns: repeat(auto-fit, minmax(340px, 1fr))`, gap 12). Order: Heute fällig,
Eingang, Journal, Demnächst. Max content width 960 px, centred. The Tagesrückblick IconButton moves
from the `today` bucket header to the Heute fällig card action (keep it in the bucket header too).

### Webmail below 900 px

- `useIsPhone()`: no drawer any more. Page head = title of the top area, the four-way `Segmented`
  fixed at the bottom of the Space section (`className="w-full"`, padding `16px` +
  `env(safe-area-inset-bottom)`, hidden while an input inside Space is focused on a phone,
  i.e. while the virtual keyboard is up). Aufgaben and Mehr as on the Client phone (`GroupedList`
  from Design; webmail must import `@uwusuite/design/mobile.css` for it if it does not yet). Remove `Drawer` and the `space.menu` button.
- Narrow desktop window (not phone, < 900 px): the `Segmented` sits under the page title instead
  of the bottom; "Mehr" is the list at the end of Heute like on the phone.

## 4. The capture bar

One component per repo, `SpaceCaptureBar`, built from the Kontakte bar (`prm2/TodayPage.tsx`
`CaptureBar` look: rounded-full, hairline, surface, pencil icon `ICONS.edit` in `text-accent-ink`).
Replaces `CaptureForm` on pages; `CaptureDialog` (global shortcut, tray, share, widget, "+") keeps
its `Dialog`/sheet but renders `SpaceCaptureBar` inside (autofocus, closes on saved).

| State | Look | Behaviour |
|---|---|---|
| idle | one line, placeholder "Was ist dir eingefallen?" / "What's on your mind?", mic button (only where dictation exists: Client native mobile) | |
| typing | send button appears (round 36 px `IconButton` `ICONS.send`, primary, label "Speichern"/"Save"); mic stays | Enter saves. Shift+Enter (desktop/webmail) inserts a line break. On phones the keyboard's return key sends (`enterKeyHint="send"`); line breaks come from pasted/dictated text |
| multi-line | the field is a `textarea` with `field-sizing: content` (fallback: grow via `scrollHeight` on input, since WebKitGTK/WKWebView lack it), max 6 lines then scrolls; corners go from full to `rounded-[22px]` | `maxLength` = `MAX_TEXT` (client) / `support.maxTextChars` (webmail) |
| dictating | mic `aria-pressed`, `bg-accent text-on-accent`, placeholder "Ich höre zu …" / "Listening …", send disabled | Existing `useDictation` (move it from `CaptureDialog.tsx` into the bar unchanged). Text is appended, never sent automatically |
| saving | send button `busy`, field read-only | `captureText()` (client) / `actions.capture()` (webmail). Offline (client): stored in pending as today, toast "Gespeichert, geht raus, sobald der Server erreichbar ist" |
| saved | field clears, keeps focus; toast "Im Eingang gespeichert" (existing) | New note appears at the top of the Eingang card with "Die KI sortiert …" if `space.ai` is on |
| AI result | toast "Daraus wurde: Aufgabe …, Termin" with **Rückgängig** (existing `announceSorted` / webmail `SortWatcher`), 10 s | Undo = `SpaceNote/undo`; the note returns to Eingang. No change to the logic |
| error | toast with `spaceErrorText`; the text stays in the field | |

No "Strg/⌘ + Enter speichert" hint, no "Speichern" text button. The hint becomes the send button's
`title` on desktop: "Enter speichert, Umschalt+Enter neue Zeile".

## 5. Cards

All cards: the Kontakte `Card` look (`rounded-[22px] border border-hairline bg-surface p-4`, header
= icon in `text-accent-ink`, `text-heading` title, count, one action on the right). Client: move
`Card` out of `features/contacts/prm2/TodayPage.tsx` into `components/ui/SectionCard.tsx` and use
it in both places. Webmail: same markup in `features/space/HomeCard.tsx`. Rows inside cards reuse
the existing row components (`TaskRow`, `InboxNote`/`CapturedNote`) unchanged, without the outer
border on the last row.

Shared states per card:

- **loading** (first load only): `Skeleton` with 3 rows, after `useDelayedVisible`; keep old data
  while refetching.
- **error** (load failed and no data, `retryOf` / `isError && !data`): text + "Erneut versuchen"
  button (`LoadFailed` in the client; webmail: its `space.loadFailed` text plus a `Button` "Erneut versuchen" calling `refetch`). **No Nyu** (Design: never for real
  errors). Only that card fails, the others render.
- **empty**: one row: `NyuScene` at `h-16 w-auto` (`aria-hidden`) + one line of text. Never
  `EmptyState` full size, never a whole empty page.
- **content**: as below, at most N rows, then "Alle (n) ›" as the card action.

| Card | Content | Row action | Card action | Empty (scene, DE / EN) |
|---|---|---|---|---|
| **Heute fällig** `ICONS.time` | open tasks with bucket `today` or a due day ≤ today (overdue first, red "überfällig"/date as in `TaskRow`), plus open tasks whose `alert` is today (time shown); dedupe; max 6 | checkbox ticks off inline (`actions.complete`, undo toast), tap opens the task dialog | "Tagesrückblick" (opens `ReviewDialog`), "Alle (n)" → Für heute list | `done`: "Heute ist nichts mehr offen" / "Nothing left for today" (existing `space.empty.today`) |
| **Eingang** `ICONS.inbox` | captured notes (newest first) then inbox tasks; max 3; each note row shows "Die KI sortiert …" while sorting, the `sortError` line otherwise, and the "Einsortieren" menu (existing) | as today | "Alle mit KI sortieren" when ≥ 2 unsorted and AI on (existing), "Alle (n)" → Eingang page | `inbox`: "Alles einsortiert" / "All sorted" |
| **Journal** `ICONS.notebook` | today's entry: mood emoji + first 3 lines (or "Privat" when `private`); without entry: the day's prompt (`PromptCard`, if the prompt setting is on) + the 5 mood buttons (`MoodPicker`); picking a mood creates today's entry with that mood | tap text → Journal area on today | "Schreiben" / "Write" → Journal area on today | no entry and prompts off: `pick`: "Wie war dein Tag?" / "How was your day?" (existing placeholder) |
| **Demnächst** `ICONS.agenda` | next 7 days (tomorrow on): calendar events (`useOccurrences` / webmail events) and tasks with a due day, grouped by day label ("Do, 24. Dez."), max 6 | task tap → dialog; event tap → Kalender | "Planer" → planner | hidden when empty (no Nyu) |

Counts in the card header: Heute fällig = rows in the card's full set; Eingang = notes + inbox tasks.

## 6. Copy (new keys)

Client `space.*` in `de/neutral.json` + `en/neutral.json`; Webmail `space.*` in all six locales
(de, en, fr, ja, nl, zh; the locale test wants them all; fr/ja/nl/zh translate the English).

| Key | DE | EN |
|---|---|---|
| `space.area.home` / webmail `space.view.home` | Heute | Today |
| `space.area.today` / `space.view.today` (changed) | Für heute | For today |
| `space.top.tasks` | Aufgaben | Tasks |
| `space.top.more` | Mehr | More |
| `space.home.due` | Heute fällig | Due today |
| `space.home.overdue` | überfällig | overdue |
| `space.home.inbox` | Eingang | Inbox |
| `space.home.journal` | Journal | Journal |
| `space.home.upcoming` | Demnächst | Coming up |
| `space.home.all` | Alle ({{count}}) | All ({{count}}) |
| `space.home.write` | Schreiben | Write |
| `space.home.openPlanner` | Planer | Planner |
| `space.home.dayReview` | Tagesrückblick | Day review |
| `space.capture.send` | Speichern | Save |
| `space.capture.sendHint` | Enter speichert, Umschalt+Enter neue Zeile | Enter saves, Shift+Enter new line |
| `space.capture.listening` | Ich höre zu … | Listening … |
| `space.search.placeholder` | In Space suchen | Search Space |
| `space.search.empty` | Nichts gefunden | Nothing found |
| `space.account` (exists, reuse in account sheet) | | |

Remove after the change: `space.capture.hint` (client), `space.captureHint` (webmail),
`space.menu` (webmail). Keep `space.capture.placeholder` = "Was ist dir eingefallen?".

## 7. Client: file-by-file

| File | Change |
|---|---|
| `apps/desktop/package.json`, `apps/setup/package.json`, `pnpm-lock.yaml` | Design tarball → 2.10.0 (shared with the tab-header PR; whoever lands first bumps, the other rebases) |
| `features/space/space.ts` | `SpaceArea` + `"home"`; `AREAS` → `TOP_AREAS`, `TASK_AREAS = ["inbox", ...TASK_BUCKETS]`, `MORE_AREAS = ["planner", "review", "processed"]`; `topOf()`; `dueToday(tasks, today)` (bucket `today` ∪ due ≤ today ∪ alert today, overdue first, deduped) and `upcoming(tasks, today, days = 7)`; tests in `space.test.ts` |
| `features/space/useSpace.ts` | `area` default `"home"`; add `tasksList`, `more` (phone stack) with setters; `setArea` clears them; `openSpaceTask`/`openSpaceReview`/`openSpaceYearReview` unchanged |
| `features/space/SpaceCaptureBar.tsx` (new) | §4; takes `accountId`, `autoFocus?`, `onDone?`; contains `useDictation` (moved) |
| `features/space/CaptureDialog.tsx` | `CaptureDialog` renders `SpaceCaptureBar`; delete `CaptureForm` and its hint; phone: Design `Sheet` (medium detent, not dismissible while text is in it) instead of `Dialog` |
| `features/space/SpaceHome.tsx` (new) | Heute: capture bar, the four cards (§5), phone-only "Mehr" `GroupedList`; desktop grid |
| `components/ui/SectionCard.tsx` (new) | `Card` moved out of `contacts/prm2/TodayPage.tsx` (rename to `SectionCard`, update TodayPage import) |
| `features/space/SpaceView.tsx` | `DesktopSpace`: sidebar per §3 (Heute row, `SidebarHeading` "Aufgaben"/"Mehr"); `AreaPane` gets `case "home"`. `PhoneSpace` rewritten: `Screen` with avatar/search/"+", bottom `Segmented` (Heute/Aufgaben/Notizen/Journal ↔ `topOf(area)`), Aufgaben `GroupedList`, pushed bucket/Eingang/Mehr pages via `tasksList`/`more`. Delete `PickerButton`/`PickerSheet` use, `PaneHeader` `leading` prop on phone. `InboxPane`: drop `CaptureForm`, put `SpaceCaptureBar` at the top; empty state small Nyu row. `TaskPane`: empty state small Nyu row; title "Für heute" via the renamed key |
| `features/space/SpaceNotes.tsx`, `SpacePlanner.tsx`, `SpaceYearReview.tsx` | phone: render inside the page `Screen` (no own header, title from the shell); desktop unchanged. Empty states → small Nyu row |
| `features/space/SpaceJournalExtras.tsx` | export `MoodPicker`/`PromptCard` unchanged (used by the Journal card) |
| `features/mobile/MobileShell.tsx` | nothing Space-specific beyond what the tab-header PR does (`<LazySpace />` stays) |
| `features/mobile/PickerSheet.tsx` | delete if Space was its last user (check `grep -rn PickerSheet`) |
| `i18n/locales/{de,en}/neutral.json` | §6 |
| `features/space/SpaceView.test.tsx`, `phone.test.tsx` | update: opens on Heute; capture bar saves on Enter; segment switch; Aufgaben row opens a bucket; Heute fällig tick-off + undo; Eingang card sorting line; card error shows retry without Nyu; journal card mood creates entry |

## 8. Webmail: file-by-file

| File | Change |
|---|---|
| `package.json`, `pnpm-lock.yaml` | Design tarball 2.7.0 → 2.10.0 |
| `src/features/space/state.ts` | `SpaceView` + `"home"`, default `"home"`; `TOP_VIEWS`, `topOf()`, `MORE_VIEWS = ["planner", "yearReview", "processed"]`; drop `captureOpen` only if nothing else opens it (keep: "+" and shortcut use it) |
| `src/features/space/CaptureBar.tsx` (new) | §4 without dictation |
| `src/features/space/Capture.tsx` | dialog renders `CaptureBar` (no footer buttons, no hint paragraph) |
| `src/features/space/Home.tsx` + `HomeCard.tsx` (new) | Heute: same cards and logic as the client (`dueToday`/`upcoming` in `home.ts`, ported 1:1 with tests) |
| `src/features/space/SpaceShell.tsx` | sidebar per §3 (Heute, headings); phone: bottom `Segmented`, no `Drawer`, no menu button; < 900 px non-phone: `Segmented` under the title; `Content` routes `home` |
| `src/features/space/Tasks.tsx` | `CapturedNotes` without its own capture field, `CaptureBar` at the top of the inbox view; small Nyu empty rows; export `TaskRow`/`CapturedNote` for the cards |
| `src/features/space/Journal.tsx` | export `MoodPicker` and the prompt for the Journal card |
| `src/features/space/Planner.tsx` | export the events query (`WithEvents`) for Demnächst |
| `src/i18n/locales/*/neutral.json` | §6, six locales |
| `src/features/space/SpaceFlows.test.tsx` | same cases as the client tests |

## 9. Must keep working (checklist for review)

AI sorting single + "Alle mit KI sortieren", sorting indicator, sort errors, toast with undo,
Sortiert page with undo + result chips + suggested contact links + event suggestions; manual
"Einsortieren" menu; task dialog (due, alert/reminders, subtasks, notes, links, repeat); reminders
toast/push → task; evening review push → `ReviewDialog`; year review offer + pane; journal
(day nav, private, mood, prompt, photos, links, drafts); notes (search, tags, pinned, links);
planner week nav; "In Space" on contacts/mails; offline captures + flush; Android/iOS share,
widgets, shortcuts → capture; global shortcut + tray; dictation; multiple Space accounts.

## 10. Screenshots (acceptance)

iPhone 15 viewport, demo mode, light + dark, deviceScaleFactor 2: Heute (with content), Heute
(all cards empty), Heute with capture bar multi-line, Aufgaben list, Für heute list, Journal,
Mehr → Planer. Desktop 1440 × 900: Heute two-column, Eingang. Webmail: same set at 390 px and
1440 px.

Out of scope: an "Erledigt" list, drag and drop between buckets, new server API.
