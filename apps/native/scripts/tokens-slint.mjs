// Generates ui/tokens.slint from UwUSuite Design's tokens.css, with the design repo's own
// resolver (scripts/tokens-export.mjs), so the four themes match the Swift/Kotlin/DTCG export.
//
//   node apps/native/scripts/tokens-slint.mjs <UwUSuite-Design checkout at v2.1.x>
//
// shortcut: lives here for the spike; belongs in the design repo's tokens-export as a `slint()`
// exporter next to swift()/kotlin(), shipped as dist/tokens/tokens.slint.

import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const repo = process.argv[2];
if (!repo) throw new Error("usage: tokens-slint.mjs <UwUSuite-Design checkout>");
const { themes, dtcg } = await import(pathToFileURL(resolve(repo, "scripts/tokens-export.mjs")));
const all = themes(readFileSync(resolve(repo, "src/css/tokens.css"), "utf8"));
const order = ["light", "dark", "high-light", "high-dark"];

const SKIP = /^--uwu-(pt-|type-(optical|scale))/;
const lines = [
  "// UwUSuite design tokens (light, dark, high contrast light/dark), generated from tokens.css",
  "// by apps/native/scripts/tokens-slint.mjs. Do not edit.",
  "export global Tokens {",
  "    // 0 light, 1 dark, 2 high contrast light, 3 high contrast dark",
  "    in-out property <int> theme: 0;",
];
for (const name of Object.keys(all.light)) {
  if (!name.startsWith("--uwu-") || SKIP.test(name)) continue;
  const values = order.map((t) => dtcg(all[t][name] ?? ""));
  if (values.some((v) => !v) || values.some((v) => v.$type !== values[0].$type)) continue;
  const type = { color: "color", dimension: "length" }[values[0].$type];
  if (!type) continue;
  const lit = values.map((v) => (type === "color" ? v.$value : `${v.$value.value}px`));
  const id = name.replace(/^--uwu-/, "");
  const expr = lit.every((v) => v === lit[0])
    ? lit[0]
    : `theme == 1 ? ${lit[1]} : theme == 2 ? ${lit[2]} : theme == 3 ? ${lit[3]} : ${lit[0]}`;
  lines.push(`    out property <${type}> ${id}: ${expr};`);
}
lines.push("}", "");
const out = new URL("../ui/tokens.slint", import.meta.url);
writeFileSync(out, lines.join("\n"));
console.log(`wrote ${out.pathname}: ${lines.length - 7} tokens`);
