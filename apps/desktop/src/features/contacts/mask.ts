/**
 * Masking for what a contact card shows: phone numbers, e-mail addresses and dates of birth are
 * personal data, so the card shows them partly hidden and reveals one only when it is clicked.
 * The rules are fixed here (never per language) so every platform shows the same thing:
 *
 *   mobile (13612345678)  → 136******58      three in front, two behind
 *   landline (58123412)   → 58****12         two in front, two behind
 *   e-mail (a@example.com)→ a*****@*****.com five stars around the @, always
 *   birthday (1990-05-01) → ****-**-**       nothing shown
 */

/** The digits of a number, for deciding which rule fits. */
const digitsOf = (value: string): string => value.replace(/\D/g, "");

const stars = (count: number) => "*".repeat(Math.max(0, count));

/** A phone number with its middle hidden. */
export function maskPhone(number: string): string {
  const digits = digitsOf(number);
  // A mainland mobile number: 1 followed by ten digits.
  if (/^1\d{10}$/.test(digits)) {
    return `${digits.slice(0, 3)}${stars(6)}${digits.slice(-2)}`;
  }
  // A landline, usually eight digits.
  if (digits.length === 8) {
    return `${digits.slice(0, 2)}${stars(4)}${digits.slice(-2)}`;
  }
  // Anything else (a foreign number, an extension): the same idea, as far as it fits.
  if (digits.length > 4) {
    return `${digits.slice(0, 2)}${stars(digits.length - 4)}${digits.slice(-2)}`;
  }
  return digits.length > 0 ? stars(digits.length) : "";
}

/** An e-mail address with five stars on either side of the @, whatever its length. */
export function maskEmail(address: string): string {
  const at = address.lastIndexOf("@");
  if (at <= 0 || at === address.length - 1) {
    return address.length > 0 ? stars(5) : "";
  }
  const local = address.slice(0, at);
  const domain = address.slice(at + 1);
  const dot = domain.lastIndexOf(".");
  const tail = dot > 0 ? `.${domain.slice(dot + 1)}` : "";
  return `${local.slice(0, 1)}${stars(5)}@${stars(5)}${tail}`;
}

/** A birthday or anniversary: hidden completely. */
export const MASKED_DATE = "****-**-**";
