import { useState, type ReactNode } from "react";
import { useT } from "@/i18n";

/**
 * A personal detail of a contact, shown masked until it is clicked: a phone number, an e-mail
 * address or a date of birth (see ./mask.ts). The same component serves the computer and the
 * phone, so both behave alike.
 */
export function Revealed({
  masked,
  plain,
  /** How the plain value reads: a link to write or call, for instance. */
  as,
  className,
  /** Said in the tooltip of the masked button, e.g. "Click to show the number". */
  label,
}: {
  masked: string;
  plain: string;
  as?: (value: string) => ReactNode;
  className?: string;
  label: string;
}) {
  const { t } = useT();
  const [shown, setShown] = useState(false);
  if (!shown) {
    return (
      <button
        type="button"
        onClick={() => setShown(true)}
        title={label}
        aria-label={`${label}: ${masked}`}
        className={`text-left break-all text-muted decoration-dotted underline-offset-2 hover:text-ink hover:underline focus-visible:shadow-focus focus-visible:outline-none ${className ?? ""}`}
      >
        {masked}
      </button>
    );
  }
  return (
    <span className="flex flex-wrap items-baseline gap-x-2">
      <span className={`break-all ${className ?? ""}`}>{as ? as(plain) : plain}</span>
      <button
        type="button"
        onClick={() => setShown(false)}
        className="text-[12px] text-muted hover:text-ink hover:underline focus-visible:shadow-focus focus-visible:outline-none"
      >
        {t("contacts.hide")}
      </button>
    </span>
  );
}
