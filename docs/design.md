# Design

Clean, bright, soft — and unhurried. Big rounded cards, hairline borders, pill
filters, generous whitespace, and a calm deep green as the brand accent.

UUMail is built on the suite's design package
[@uwusuite/design](https://github.com/MinifyX/UwUSuite-Design): tokens and the
Tailwind theme, its sans font and the font picker, the components, the icon
vocabulary (`Icon` + `ICONS`), the title bar, the macOS menu bar and the app
icon tool. Its `docs/` are the rules (colors, type, components, icons, window,
macOS, app icons). This page only covers what is UUMail's own.

## Colors and type

- Colors come from the package's tokens; components never use raw hex values.
  Account colors (for the unified inbox) come from a fixed, contrast-checked
  set: pink, violet, sky, mint, amber, coral.
- UUMail Sans and the font picker come from the package. The choice also applies
  to mails, as a `data:` font inside the mail frame (`lib/mailFonts.ts`): a
  mail without a font gets ours, never the engine's Times. By default serif
  fonts are replaced with ours (Settings → Reading → Sender fonts); fonts that
  may be missing (Calibri, Aptos) fall back to ours. Monospace is never
  touched.
- Counts, dates and times in lists use tabular figures (`tabular-nums`).
- Mail list rows are rounded cards with a little gap and no dividers; hover and
  selection tint the whole card pink.

## Window

| | Windows, Linux | macOS | Android, iOS |
| --- | --- | --- | --- |
| Frame | None (`decorations: false`), the package's `TitleBar` | The system's title bar (`tauri.macos.conf.json`) | – |
| App actions | In the app (sidebar, command palette) | Also in the menu bar | In the app |
| Closing the window | Hides it into the tray with Settings → "Keep running in the background", otherwise quits | Hides it, UUMail stays in the Dock | – |

- **Title bar** (`features/shell/WindowTitleBar.tsx`): the UUMail mark and wordmark,
  a drag region, minimize, maximize and close. A double-click on the empty bar
  maximizes; Tauri's drag script does that, so the React handler is kept away
  (from UUMailNotes). The close button calls `close()`, which reaches Rust's close
  handler (`src-tauri/src/background.rs`) like the system's button: with
  "keep running in the background" on, the window hides and the tray stays.
- **macOS** (`features/shell/useMacShell.ts`, the package's `docs/macos.md`):
  - The menu bar holds the same commands as the keys and the command palette
    (`features/shell/commands.ts`): UUMail → Einstellungen … ⌘, and Nach
    Updates suchen …; Ablage → Neue E-Mail ⌘N, Neuer Termin, Neuer Kontakt;
    Bearbeiten → the system's items, Mails durchsuchen ⌘F, the last action
    undone; Darstellung → Mail ⌘1, Kalender ⌘2, Kontakte ⌘3, layout, theme,
    tone, Befehle … ⌘K; Postfach → Neue E-Mails abrufen ⇧⌘N, the unified
    folders; E-Mail → Antworten ⌘R, Allen antworten ⇧⌘R, Weiterleiten ⇧⌘F,
    archive, delete, move, label, spam, flag, unread; Fenster; Hilfe →
    shortcuts and links. Entries that need an open conversation are greyed out
    without one. German or English, as the app.
  - Every menu shortcut carries ⌘, and the in-app keys are single letters plus
    ⌘K, ⌘, and ⌘A, which do the same from either side. So a key never runs
    twice, and the menu never takes a plain key from a text field. Like the
    keys, the menu does nothing behind the app lock or while a dialog is open
    (except settings and the command palette).
  - ⌘W and the red light hide the window; a click on the Dock icon brings it
    back (`RunEvent::Reopen` in `desktop.rs`).
  - ⌘Q, Dock → Beenden, the menu bar icon's Beenden and logging out first save
    the open draft into the Drafts folder and send waiting settings
    (`lib/quit.ts`), then quit. The `uwu-macos` crate holds the quit meanwhile,
    ten seconds at most; the draft is also kept on the device every half
    second, so nothing typed is lost even then.
  - The menu bar icon is `tray-template.png`, a template macOS tints itself; a
    click opens its menu.
- **Shortcuts in tooltips** go through `withShortcut()` (`shortcutHint` in
  `lib/platform.ts`): `Senden (⌘↩)` on a Mac, `Senden (Strg+Enter)` elsewhere.

## Layouts

| | Simple | Pro |
| --- | --- | --- |
| Columns | List · Reader | Folders · List · Reader |
| Folders | Behind the menu button, pill filters on top | Always visible tree with accounts |
| Rows | Picture (40px), sender, subject, two-line preview | Picture (36px), sender, subject, one-line preview |
| Keyboard | Basics (`c`, `/`, `Esc`) | Everything, plus command palette `Mod+K` |

The first start asks which layout to use; Settings → Appearance switches it.

Both layouts share the same row. Unread mail has a pink dot left of the picture,
bold sender and subject and a pink date. Hovering a row swaps the date for
quick actions (archive, delete, read/unread, flag); they are mouse-only because
the keyboard has `e`, `#`, `u` and `s`. Settings → Appearance → Mail list
switches between **Relaxed** (default, three lines) and **Compact** (28px
picture, subject and preview on one line).
Phones use the same row and density inside their swipe rows; a long press selects
and covers the picture with a pink check.

Sender pictures that don't cover their circle sit padded on white, or on dark
grey when the logo itself is white or very light (`lib/pictureLook.ts`).

## Mail in dark mode

HTML mail is designed for white paper, so dark mode needs care
(`apps/desktop/src/features/mail/darkMode.ts`):

1. **The mail's own dark design wins.** If its CSS uses
   `prefers-color-scheme: dark` or `color-scheme`, UUMail renders that and
   forces the media queries to match, independent of the web engine.
2. **Automatic** (default): after rendering, UUMail measures the mail.
   Mails that are mostly background images (>15 %), images (>45 %) or
   colorful blocks (>30 % or three hue families) stay light as designed.
   Everything else is recolored.
3. **Recoloring** works in OKLCH: light backgrounds become dark, dark text
   becomes light, hues stay (a pink button stays pink), every text keeps
   at least 4.5:1 contrast, and blocks stay distinguishable from their
   background. Images are untouched; transparent PNG/GIF/SVG logos get a
   light backdrop so dark ink stays visible. Content on background images
   or gradients is left alone.
4. **The toggle** "☀ Light / ☾ Dark" in each message header (dark app theme
   only) overrides the result and is remembered per sender address.
   Settings → Reading sets the default (Automatic / Always light / Always
   dark) and resets remembered senders.

Plain-text mail always follows the app theme unless light is chosen. The
mail frame's `color-scheme` must always match its document, otherwise the
engine paints an opaque white canvas behind dark content.

## The UUMail mark

UUMail's own logo is a resting envelope with a small sun: leisure, not urgency.
It is the brand mark everywhere — the app icon, the wordmark, update hints,
empty states, the Windows and Linux taskbar and the macOS menu bar. Sources
live in `brand/` (`uumail-app-icon.svg`, `uumail-symbol.svg`,
`uumail-symbol-mono.svg`, the two taskbar cuts) and the React version is
`components/ui/UUMailMark.tsx` (with `UUMailWordmark` next to the name).

- **Palette.** Deep green `#0E6B54` outlines, mint paper `#D7F0E6`, a warm
  yellow sun `#FFD98A` and a honey line `#F2A93B`. A pale mint tile
  (`#F2FBF7` → `#CFEFE4`) sits behind the app icon. These are fixed artwork,
  not theme tokens, so the mark keeps its identity in dark mode.
- **App icon.** The envelope on the mint tile, with the sun in the upper
  corner. It stays the icon for the website, GitHub, the Windows Store tiles
  and iOS; the macOS Dock gets it set into Apple's icon grid (824 of
  1024 px, superellipse, `icons/macos/icon-1024.png` to look at).
- **Taskbar icon.** On the Windows taskbar, in the tray and in Linux menus
  the envelope stands alone: upright, no tile, with a white die-cut edge so
  it reads on dark and light taskbars (`brand/uumail-taskbar-icon.svg`). Up
  to 24 px, and in the tray, a simplified cut takes over with thicker
  outlines (`uumail-taskbar-icon-small.svg`).
- **Menu bar icon (macOS).** The mono symbol, black on transparent, outlines
  1.5 times as thick, derived by `uwu-icons` from `brand/uumail-symbol-mono.svg`
  (the tool centres the not quite square symbol in a square canvas).
- **Generating the icons.** `pnpm --filter @uumail/desktop icons` runs the
  package's `uwu-icons --tray --mobile` and writes everything into
  `src-tauri/icons`: `icon.ico`, the desktop PNGs, `tray.png`,
  `tray-template.png`, the Store tiles, `icon.icns` and the iOS `AppIcon` set
  (CI copies it over the Xcode template, `.github/workflows/ios.yml`). Android
  keeps its adaptive icon as vector drawables with a monochrome layer for
  themed icons (`gen/android/app/src/main/res/drawable/ic_launcher_*.xml`,
  drawn by hand from the brand SVGs), so the script drops the PNG mipmaps
  `uwu-icons` writes as well.
- **Scenes** (`小悠 (SiaoU)Scene`, 320 × 220): the suite's decorative mascot scenes are
  used for empty and error states (inbox zero, no search results, empty
  folder, nothing selected, no preview, welcome, setup done, message failed
  to load, offline, no account yet). `EmptyState` shows them at 240 px, or
  150 px with `compact` (Pro layout, dialogs). They are decoration, never the
  brand mark.
- **Motion.** The wordmark hops once when new mail arrives (not on every
  sync) and the mark flies off from the "sent" toast. Settings → Appearance →
  Animations (System / On / Off) resolves to
  `<html data-motion="full|reduced">` in `lib/theme.ts`; with `reduced`, all
  app animations collapse to 1 ms and the mark stays still.
- **Name.** The mascot appears by name only in playful tone strings inherited
  from the design package. The brand itself is always just "UUMail".

## Tone of voice

UUMail is **playful by default**: kaomoji, warm little jokes, soft animations.
Settings → Tone → **Neutral** replaces the words, never the layout or colors.

Rules for playful copy:

1. **Information first.** The joke never replaces what happened or what to do.
   "Couldn't send (╥﹏╥) The server said the password is wrong." — not just a
   sad face.
2. **Short.** One kaomoji at most per message, never in buttons that act on
   data (Delete, Send) — those stay plain verbs.
3. **Kind.** Never mock the user; the app laughs at itself.
4. **Always both.** Every string lives in `locales/<lang>/neutral.json`. The
   playful variant goes under the same key in `locales/<lang>/playful.json`
   and is optional — missing keys fall back to neutral. A test makes sure
   German and English define the same keys in both files.

| Situation | Neutral | Playful |
| --- | --- | --- |
| Empty inbox | You're all caught up | Inbox zero! Time for tea (っ˘ω˘ς) |
| Sent | Message sent | Off it goes ✉︎ ~ |
| Offline | You're offline. Showing saved mail | No internet (・_・;) Showing what I saved for you |
| Deleted | Moved to trash | Bye bye (｡•́︿•̀｡) |

German strings follow the same rules and use "du".
