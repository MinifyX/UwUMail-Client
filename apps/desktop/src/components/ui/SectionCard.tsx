import { Icon, type IconProps } from "@uwusuite/design";
import clsx from "clsx";
import { useId, type ReactNode } from "react";

/** A card on an overview page (Kontakte "Heute", Space "Heute"): icon, title, count, one action. */
export function SectionCard({
  icon,
  title,
  count,
  action,
  busy,
  className,
  children,
}: {
  icon: IconProps["icon"];
  title: string;
  count?: number;
  action?: ReactNode;
  busy?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section
      aria-labelledby={id}
      aria-busy={busy || undefined}
      className={clsx("flex flex-col gap-2 rounded-[22px] border border-hairline bg-surface p-4 sm:p-5", className)}
    >
      <header className="flex items-center gap-2">
        <Icon icon={icon} className="shrink-0 text-accent-ink" />
        <h2 id={id} className="text-heading min-w-0 truncate font-extrabold">
          {title}
        </h2>
        {!!count && <span className="text-meta font-semibold text-muted tabular-nums">{count}</span>}
        <div className="ml-auto flex shrink-0 items-center gap-1">{action}</div>
      </header>
      {children}
    </section>
  );
}
