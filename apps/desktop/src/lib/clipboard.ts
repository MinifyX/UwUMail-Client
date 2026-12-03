/**
 * Putting text on the clipboard, everywhere the app runs.
 *
 * `navigator.clipboard` is the modern way, but a web view on Android needs a permission the app
 * does not ask for: there it is missing or rejects, and every copy button silently did nothing.
 * So this falls back to selecting a temporary field and `execCommand("copy")`, which the same web
 * view does follow.
 */
export async function copyText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Refused (a missing permission, or no focus): the old way below still works.
    }
  }
  copyWithField(text);
}

/** The clipboard of the days before `navigator.clipboard`: a selected field and the copy command. */
function copyWithField(text: string): void {
  const field = document.createElement("textarea");
  field.value = text;
  // Off screen but still selectable, and without the on-screen keyboard of a phone.
  field.setAttribute("readonly", "");
  field.setAttribute("aria-hidden", "true");
  field.style.position = "fixed";
  field.style.top = "-1000px";
  field.style.opacity = "0";
  document.body.append(field);
  try {
    field.select();
    field.setSelectionRange(0, text.length);
    if (!document.execCommand("copy")) throw new Error("copy refused");
  } finally {
    field.remove();
  }
}
