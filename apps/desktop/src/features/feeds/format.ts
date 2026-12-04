/** "4h", "3d" — the narrow relative time the article lists show next to a title. */
export function ago(publishedAt: number, language: string): string {
  const seconds = Math.round(publishedAt - Date.now() / 1000);
  const minutes = Math.round(seconds / 60);
  const hours = Math.round(minutes / 60);
  const days = Math.round(hours / 24);
  const months = Math.round(days / 30);
  try {
    const format = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "narrow" });
    if (Math.abs(minutes) < 60) return format.format(minutes, "minute");
    if (Math.abs(hours) < 24) return format.format(hours, "hour");
    if (Math.abs(days) < 31) return format.format(days, "day");
    return format.format(months, "month");
  } catch {
    return new Date(publishedAt * 1000).toLocaleDateString(language, { day: "numeric", month: "short" });
  }
}

/** "3 Dec 22:28" — when the article came out, in the language of the app. */
export function published(publishedAt: number, language: string): string {
  const date = new Date(publishedAt * 1000);
  return `${date.toLocaleDateString(language, { day: "numeric", month: "short" })} ${date.toLocaleTimeString(language, {
    hour: "2-digit",
    minute: "2-digit",
  })}`;
}
