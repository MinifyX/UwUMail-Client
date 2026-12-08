import clsx from "clsx";
import { Icon, ICONS } from "@uwusuite/design";
import { useT } from "@/i18n";

/**
 * The bookmark toggle of an article.
 *
 * Not the design system's IconButton: it always puts its own `text-muted` on the button, which
 * wins over a colour class handed in, so a bookmarked article stayed grey. A plain button with an
 * inline colour and a filled star cannot be overridden, and reads at a glance.
 */
export function StarButton({
  starred,
  onToggle,
  size = "sm",
  className,
}: {
  starred: boolean;
  onToggle: () => void;
  size?: "sm" | "md";
  className?: string;
}) {
  const { t } = useT();
  return (
    <button
      type="button"
      onClick={onToggle}
      aria-pressed={starred}
      aria-label={starred ? t("feeds.unstar") : t("feeds.star")}
      title={starred ? t("feeds.unstar") : t("feeds.star")}
      style={starred ? { color: "var(--uwu-account-amber)" } : undefined}
      className={clsx(
        "inline-flex shrink-0 items-center justify-center rounded-full transition-colors duration-150",
        size === "md" ? "size-9" : "size-8",
        starred ? "" : "text-muted hover:bg-pink-tint/60 hover:text-ink",
        className,
      )}
    >
      <Icon icon={ICONS.favorite} size={size === "md" ? "md" : "sm"} className={starred ? "fill-current" : undefined} />
    </button>
  );
}
