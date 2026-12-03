import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import deNeutral from "./locales/de/neutral.json";
import dePlayful from "./locales/de/playful.json";
import enNeutral from "./locales/en/neutral.json";
import enPlayful from "./locales/en/playful.json";
import zhCNNeutral from "./locales/zh-CN/neutral.json";
import zhCNPlayful from "./locales/zh-CN/playful.json";
import zhTWNeutral from "./locales/zh-TW/neutral.json";
import zhTWPlayful from "./locales/zh-TW/playful.json";

type Tree = { [key: string]: string | Tree };

function keys(tree: Tree, prefix = ""): string[] {
  return Object.entries(tree).flatMap(([key, value]) =>
    typeof value === "string" ? [`${prefix}${key}`] : keys(value, `${prefix}${key}.`),
  );
}

describe("locales", () => {
  it("all locales have the same neutral keys", () => {
    const expected = keys(enNeutral).sort();
    for (const locale of [deNeutral, zhCNNeutral, zhTWNeutral]) {
      expect(keys(locale).sort()).toEqual(expected);
    }
  });

  // i18next checks the playful namespace in every language before falling back
  // to neutral, so a playful key missing in one language would show the other
  // language's text.
  it("all locales have the same playful keys", () => {
    const expected = keys(enPlayful).sort();
    for (const locale of [dePlayful, zhCNPlayful, zhTWPlayful]) {
      expect(keys(locale).sort()).toEqual(expected);
    }
  });

  it("every playful key overrides an existing neutral key", () => {
    const neutral = new Set(keys(enNeutral));
    expect(keys(enPlayful).filter((key) => !neutral.has(key))).toEqual([]);
  });
});

// A key the code asks for but no locale has shows up in the interface as
// "settings.siaouAnimationsDesc" — this happened once after a rename.
describe("keys the code asks for", () => {
  function sources(dir: string): string[] {
    return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) return sources(path);
      if (!/\.tsx?$/.test(entry.name) || /\.test\./.test(entry.name)) return [];
      return [readFileSync(path, "utf8")];
    });
  }

  it("all exist in the neutral texts", () => {
    const known = new Set(keys(enNeutral));
    const has = (key: string) => known.has(key) || known.has(`${key}_one`) || known.has(`${key}_other`);
    // Only keys under a section the locales know: anything else is not a text key.
    const sections = new Set([...known].map((key) => key.split(".")[0]));
    const asked = new Set<string>();
    for (const source of sources(join(import.meta.dirname, ".."))) {
      for (const match of source.matchAll(/(?<![A-Za-z0-9_$])t\(\s*"([A-Za-z0-9_.]+)"/g)) {
        const key = match[1]!;
        if (sections.has(key.split(".")[0])) asked.add(key);
      }
    }
    expect([...asked].filter((key) => !has(key))).toEqual([]);
  });
});

describe("the system's language", () => {
  it("is the first of the preferred languages the app speaks", async () => {
    const { systemLanguage } = await import("./index");
    expect(systemLanguage(["fr-FR", "de-CH", "en"])).toBe("de");
    expect(systemLanguage(["en-GB", "de"])).toBe("en");
    expect(systemLanguage(["ja", "zh_Hans"])).toBe("zh-CN");
    expect(systemLanguage(["zh-TW"])).toBe("zh-TW");
    expect(systemLanguage(["zh-CN"])).toBe("zh-CN");
    expect(systemLanguage([])).toBe("en");
  });
});
