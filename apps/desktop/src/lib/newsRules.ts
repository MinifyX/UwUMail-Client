import type { NewsItem, NewsRules } from "@/backend/types";

/** Lower case without accents, as the server compares words. */
const fold = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/**
 * Whether an item passes a collection's words, as the server's `news::filter` does. Here the
 * content is only the summary, so the collection editor's preview may find a little less.
 */
export function matchesRules(item: Pick<NewsItem, "title" | "summary">, rules: NewsRules): boolean {
  const text = fold(rules.searchIn === "title" ? item.title : `${item.title} ${item.summary}`);
  const has = (word: string) => text.includes(fold(word.trim()));
  const words = (list: string[]) => list.filter((word) => word.trim());
  if (words(rules.exclude).some(has)) return false;
  if (!words(rules.all).every(has)) return false;
  const any = words(rules.any);
  return any.length === 0 || any.some(has);
}
