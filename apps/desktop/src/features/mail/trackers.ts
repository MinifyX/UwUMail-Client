// Tracking pixels: pictures a sender puts in a mail only to learn when and where it was opened.
// They are never fetched, not by the app, the server or the proxy: the reader swaps them for a
// see-through placeholder of the same size before anything asks for them. The stored mail stays
// as it came. Only `<img>` are checked, never links, so a click through a tracking link still works.
//
// Keep identical with UwUMail-Client/Webmail (apps/desktop/src/features/mail/trackers.ts and
// src/features/mail/trackers.ts). The pattern rules are the server's too (uwumail-smtp trackers.rs).
//
// shortcut: CSS background trackers not stripped, add to proxyCss if seen in real mail

import {
  isRemote,
  isTrackingPixel,
  parseSrcset,
  placeholderFromMail,
  placeholderSource,
  sizeFromMail,
} from "./imageSizes";

/** What the account's UwUMail server says, from its session (`urn:uwumail:jmap:remote`). */
export interface TrackerPolicy {
  /** The server's default. */
  block: boolean;
  /** The admin switched blocking on for everyone; the person's choice no longer counts. */
  enforced: boolean;
  /** The admin's own patterns, on top of `BUILTIN_TRACKERS`. */
  extra: string[];
}

/** The person's choice: follow the server (on without one), or on or off regardless. */
export type BlockTrackers = "server" | "on" | "off";

/**
 * Open pixels of the big mailing services: `host` (and its subdomains) or `host/path-prefix`, `*`
 * for any host. Only the open paths: their click paths are left alone.
 */
export const BUILTIN_TRACKERS: readonly string[] = [
  "*/wf/open", // SendGrid (also Braze on SendGrid)
  "list-manage.com/track/open.php", // Mailchimp
  "mandrillapp.com/track/open.php", // Mandrill
  "awstrack.me/I0/", // Amazon SES
  "*/open.aspx", // Salesforce Marketing Cloud
  "*/e1t/o/", // HubSpot
  "*/e2t/o/",
  "substack.com/o/", // Substack (Mailgun)
  "customeriomail.com/e/o/", // Customer.io
  "*/tr/op/", // Brevo (Sendinblue)
];

/** Whether an address matches one of the patterns (see `BUILTIN_TRACKERS`). */
export function matchesTracker(url: string, patterns: readonly string[]): boolean {
  let parsed: URL;
  try {
    parsed = new URL(url.trim());
  } catch {
    return false;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return false;
  const host = parsed.hostname.toLowerCase().replace(/\.$/, "");
  return patterns.some((pattern) => {
    const slash = pattern.indexOf("/");
    const patternHost = (slash < 0 ? pattern : pattern.slice(0, slash)).toLowerCase();
    const prefix = slash < 0 ? "" : pattern.slice(slash);
    // `*` alone would take every picture; the server never sends it, this keeps it that way.
    if (patternHost === "*" ? prefix.length < 3 : host !== patternHost && !host.endsWith(`.${patternHost}`)) {
      return false;
    }
    return parsed.pathname.startsWith(prefix);
  });
}

/** Whether tracking pixels stay unloaded for a mail of that account. */
export function blocksTrackers(policy: TrackerPolicy | null, choice: BlockTrackers): boolean {
  if (policy?.enforced) return true;
  if (choice === "on") return true;
  if (choice === "off") return false;
  return policy?.block ?? true;
}

const HIDDEN =
  /(?:^|;)\s*(?:display\s*:\s*none|visibility\s*:\s*hidden|opacity\s*:\s*(?:0+(?:\.0*)?|\.0+))\s*(?:!\s*important\s*)?(?:;|$)/i;

function isTracker(image: Element, patterns: readonly string[]): boolean {
  const src = image.getAttribute("src");
  const srcset = image.getAttribute("srcset");
  const urls = [
    ...(isRemote(src) ? [src!] : []),
    ...(srcset ? parseSrcset(srcset).map((candidate) => candidate.url) : []).filter((url) => isRemote(url)),
  ];
  if (urls.length === 0) return false;
  const mail = sizeFromMail({
    width: image.getAttribute("width"),
    height: image.getAttribute("height"),
    style: image.getAttribute("style"),
  });
  // Declared tiny; a picture that says nothing about its size may be anything.
  if ((mail.width !== null || mail.height !== null) && isTrackingPixel(null, mail)) return true;
  const hidden = image.hasAttribute("hidden") || HIDDEN.test(image.getAttribute("style") ?? "");
  // A hidden picture of real size is a responsive variant (one for phones, one for desktops).
  if (hidden && (mail.width ?? 0) <= 2 && (mail.height ?? 0) <= 2) return true;
  return urls.some((url) => matchesTracker(url, patterns));
}

/**
 * The mail's HTML with every tracking pixel swapped for a placeholder of its size, and how many
 * there were. `extra` are the server's patterns. The input itself when there is none. Parsed in a
 * `<template>`, where nothing loads.
 */
export function stripTrackers(html: string, extra: readonly string[]): { html: string; count: number } {
  const template = document.createElement("template");
  template.innerHTML = html;
  const patterns = [...BUILTIN_TRACKERS, ...extra];
  let count = 0;
  for (const image of Array.from(template.content.querySelectorAll("img"))) {
    if (!isTracker(image, patterns)) continue;
    const mail = sizeFromMail({
      width: image.getAttribute("width"),
      height: image.getAttribute("height"),
      style: image.getAttribute("style"),
    });
    image.setAttribute("src", placeholderSource(placeholderFromMail(mail)));
    image.removeAttribute("srcset");
    image.removeAttribute("loading");
    count += 1;
  }
  return count ? { html: template.innerHTML, count } : { html, count };
}
