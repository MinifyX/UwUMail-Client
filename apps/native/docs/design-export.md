# Vorschlag: Slint-Export und SVG-Icons in UwUSuite Design

Status: Vorschlag. Im Design-Repo ist nichts geändert. Grundlage: UwUSuite Design v2.1.0,
`scripts/tokens-export.mjs` und `src/icons/Icon.tsx`.

Der native Client (Slint) braucht heute zwei Dinge, die er sich selbst baut:

1. `ui/tokens.slint`, erzeugt von `apps/native/scripts/tokens-slint.mjs`. Das Skript importiert
   `themes()` und `dtcg()` aus dem Design-Repo und schreibt die vier Themes als `global Tokens`.
2. `ui/icons/*.svg`, 22 Lucide-Icons, von Hand als SVG abgelegt (Strich 1.8, Häkchen 2.4).

Beides gehört ins Design-Paket, damit Slint dieselben Werte bekommt wie Swift, Kotlin und DTCG.

## 1. `slint()` in tokens-export.mjs

Neben `swift(all)` und `kotlin(all)` ein drittes Ziel, das `dist/tokens/tokens.slint` schreibt:

```js
export function slint(all) { /* … */ }

export function exportTokens(tokensCssPath) {
  const all = themes(readFileSync(tokensCssPath, "utf8"));
  const files = {
    "UwUTokens.swift": swift(all),
    "UwUTokens.kt": kotlin(all),
    "tokens.slint": slint(all),
  };
  // …
}
```

Form der Ausgabe (so, wie `apps/native/ui/tokens.slint` sie heute schon nutzt):

```slint
// UwUSuite design tokens. Generated from tokens.css by @uwusuite/design; do not edit.
export global Tokens {
    // 0 light, 1 dark, 2 high-light, 3 high-dark
    in-out property <int> theme: 0;
    out property <color> canvas: theme == 1 ? #141016 : theme == 2 ? #ffffff : theme == 3 ? #000000 : #f8f4f6;
    out property <length> space-2: 8px;
    out property <duration> motion-fast: 120ms;
}
```

Regeln, damit der Export zu Slint passt:

- **Namen**: `--uwu-text-muted` wird zu `text-muted`. Slint erlaubt Bindestriche, deshalb keine
  camelCase-Umwandlung wie bei Swift. Namen mit führender Ziffer bekommen ein `_`.
- **Farben**: `#rrggbb` bzw. `#rrggbbaa` direkt, wie bei `dtcg()`.
- **Werte, die in allen Themes gleich sind**, als einfache Konstante. Nur Werte, die sich
  unterscheiden, als `theme == n ? … :`-Kette. Das hält die Datei klein und die Bindungen billig.
- **Längen** in `px`, **Dauern** in `ms`, **Gewichte** als `int`.
- **Übersprungen** wie heute: `--uwu-pt-*`, `--uwu-type-optical*`, `--uwu-type-scale*`.

### Was zusätzlich in den Export gehört

Der Client hat diese Werte heute in `ui/components/theme.slint` von Hand nachgebaut. Sie stehen
in DESIGN.md, aber nicht als Token in `tokens.css`:

| Heute in theme.slint | Vorschlag für tokens.css |
| --- | --- |
| `Focus.ring` (Akzent, im Hochkontrast Schwarz/Weiß), `Focus.width` 3px | `--uwu-focus-color`, `--uwu-focus-width`, `--uwu-focus-offset` als eigene Token (heute nur in `--uwu-focus` als Box-Shadow zusammengesetzt) |
| `Metrics.target` 32/44 px | `--uwu-target-min` und `--uwu-target-touch` |
| `Ease.out/pop` | `--uwu-ease-out/-pop/-spring` gibt es schon; `slint()` sollte sie als `easing`-Werte ausgeben (`cubic-bezier(…)` ist in Slint gültige Syntax); in `tokens.slint` fehlen sie heute |
| `Shade.float/primary/knob` | Schatten als zerlegte Token (`x`, `y`, `blur`, `color`), weil Slint `drop-shadow-*` einzeln setzt und keinen CSS-`box-shadow`-String lesen kann |
| `Type` Größen pro Plattform | `--uwu-type-*` existieren, die Plattformstufen (Desktop/iOS/Android) fehlen als Token |

Slint-Besonderheit: Globals, die nach Rust exportiert werden, dürfen keine `easing`-Properties
haben. Kurven deshalb in ein eigenes, nicht exportiertes `global Ease` legen (so macht es der
Client jetzt).

### Migration

1. Design-Repo bekommt `slint()` und einen Test, der `tokens.slint` gegen die vier Themes prüft
   (wie die Swift/Kotlin-Tests).
2. Der Client liest `node_modules/@uwusuite/design/dist/tokens/tokens.slint` oder kopiert sie per
   Skript nach `apps/native/ui/tokens.slint`.
3. `apps/native/scripts/tokens-slint.mjs` fällt weg.

## 2. SVG-Icons

Heute: React-Komponenten aus `lucide-react`, Größe und Strich laut `ICON_SIZES` in `Icon.tsx`
(xs 14/2, sm 16/1.8, md 18/1.8, lg 20/1.8, xl 24/1.6). Native Clients haben keinen Zugriff darauf.

Vorschlag: `pnpm build` schreibt `dist/icons/<name>.svg` für jedes Icon aus `vocabulary.ts`.

- **Quelle**: die Lucide-Pfade aus `lucide` (nicht `lucide-react`), gefiltert auf das Vokabular,
  damit nur Icons ausgeliefert werden, die die Suite auch benutzt.
- **Name**: der Vokabular-Schlüssel (`archive`, `reply`, `ai`, …), nicht der Lucide-Name. So kann
  das Design-Repo ein Icon tauschen, ohne dass Clients etwas ändern.
- **Format**: `viewBox="0 0 24 24"`, `fill="none"`, `stroke="currentColor"`, `stroke-linecap` und
  `stroke-linejoin="round"`. Slint färbt über `colorize`, die Strichfarbe ist also egal.
- **Strichstärke**: Slint skaliert den Strich mit. Ein 24er-Icon, das auf 16 px gezeichnet wird,
  hat bei `stroke-width` 1.8 effektiv 1.2 px. Deshalb eine Datei pro Stufe, mit vorgerechnetem
  Strich: `stroke-width = stroke * 24 / px`, also z. B. `dist/icons/sm/reply.svg` mit
  `stroke-width="2.7"`. Alternativ nur die meistgenutzte Stufe (`sm`) ausliefern.
- **Lizenz**: `dist/icons/LICENSE-lucide.txt` (ISC) mitliefern.
- **Index**: `dist/icons/icons.json` mit Name → Datei, damit ein Generator ein `global Icons` für
  Slint (wie in `theme.slint`) oder ein Asset-Catalog für iOS bauen kann.

## Was der Client danach noch selbst macht

- Plattformerkennung (`Metrics.touch`, `Type` je OS) und das Umschalten auf Hochkontrast bzw.
  reduzierte Bewegung aus den Systemeinstellungen (`src/look.rs`).
- Die Abbildung der Themes 0–3 auf `Palette.color-scheme`.
