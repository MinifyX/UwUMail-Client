# UwUSuite Design in der nativen App

Seit UwUSuite Design 2.5.0 kommen Tokens, Typo und Icons aus dem Design-Repo. Nichts davon wird
hier mehr von Hand kopiert.

## Woher was kommt

| Was | Quelle | In der App |
| --- | --- | --- |
| Farben (4 Themes), Abstände, Radien, Dauern, Zeilenhöhen, Fokusring | `tokens.css` | `Tokens` |
| Kurven `out`, `pop`, `spring` | `tokens.css` | `Ease` |
| Schriftgrößen je Plattform (Desktop, macOS, iOS, Android) samt optischem Faktor | `src/lib/type.ts` | `Type.body`, `Type.role-headline`, … |
| Icon-Vokabular, Strich 1.8 | `src/icons/vocabulary.ts` | `Icons.archive`, `Icons.open-external`, … |

Das Design-Repo erzeugt das mit `pnpm build` in der Crate `crates/uwu-slint`
(`scripts/slint-export.mjs`). Die App bindet sie als Build-Abhängigkeit ein (`Cargo.toml`) und
gibt sie in `build.rs` als Slint-Bibliothek `@uwusuite` an den Compiler:

```slint
import { Tokens, Ease, Type, Icons } from "@uwusuite";
```

`ui/components/theme.slint` reicht die vier weiter. Dort bleibt nur, was die App selbst
entscheidet: `Form`, `Motion` (schaltet bei reduzierter Bewegung alle Dauern auf 0),
`Metrics` (Zielgrößen, Zeilenradien), `Focus` (Alias auf `Tokens.focus`) und `Shade`
(Schatten und Schalterknopf, für die tokens.css keine Slint-tauglichen Token hat).

Icons heißen wie im Vokabular, in kebab-case. Gegenüber den alten Handkopien:
`check` → `done`, `chevron-down` → `expand`, `chevron-left` → `previous`,
`chevron-right` → `next`, `flag` → `favorite`, `open` → `open-external`, `read` → `unread`,
`sent` → `send`, `snooze`/`clock` → `pending`, `pencil` → `edit`, `shield` → `security-check`,
`tag` → `label`, `list` → `bullet-list`. `stop` ist jetzt das Quadrat aus dem Vokabular.

Unterstreichen und nummerierte Liste gibt es im Vokabular noch nicht. Die zwei liegen vorerst als
`EditorIcons` in `theme.slint` (`ui/icons/`) und ziehen beim nächsten Design-Release ins Vokabular um.

## Design-Änderung übernehmen

1. Im Design-Repo ändern und releasen (Tag `vX.Y.Z`).
2. Hier in `Cargo.toml` den Tag von `uwu-slint` anheben, `cargo update -p uwu-slint`.

## Nyu

Die gemalten Posen sind privat (`MinifyX/Nyu`) und kommen nie in dieses Repo. Die App lädt sie zur
Laufzeit aus `UWUMAIL_NYU_DIR`, sonst aus `nyu/` neben dem Programm. Ein Release-Workflow füllt
diesen Ordner mit der Action aus dem Design-Repo und dem Secret `NYU_TOKEN` (fein granular,
nur Lesen auf `MinifyX/Nyu`):

```yaml
- uses: MinifyX/UwUSuite-Design/.github/actions/nyu-assets@v2.5.0
  with:
    token: ${{ secrets.NYU_TOKEN }}
    path: <Ordner neben dem Programm>/nyu
```

Ohne Secret bleibt der Ordner leer und die App zeigt keine Nyu.

## Noch nicht drin

- Akzentfarben außer Pink (die Vorschaufarben stehen in `Tokens.accent-preview-*`).
- Schatten als Token (Slint zeichnet einen `drop-shadow`, tokens.css hat mehrlagige).
- Die Schrift: UwU Sans liegt weiter in `fonts/`.
