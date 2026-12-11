// Fictional sample mail for `pnpm dev` and screenshots. No real people.

import type { Account, Address, Attachment, Folder, FolderRole, Message } from "./types";
import { demoBanner } from "./demo-pictures";
import { posterMail, posterText, readingMail, saleMail } from "./demo-dates";

type Lang = "de" | "en";
type Localized = Record<Lang, string>;

interface SampleMessage {
  from: Address;
  to?: Address[];
  cc?: Address[];
  bcc?: Address[];
  replyTo?: Address[];
  minutesAgo: number;
  /** Text, or built from the moment the demo starts (for dates that must lie ahead). */
  body: Localized | ((lang: Lang, now: number) => string);
  /** What reading the mail's picture gives, see DemoBackend.imageText. */
  imageText?: (lang: Lang, now: number) => string;
  html?: boolean;
  seen?: boolean;
  flagged?: boolean;
  answered?: boolean;
  remote?: boolean;
  attachments?: Omit<Attachment, "id">[];
  folder?: FolderRole;
  /** A custom folder key from CUSTOM_FOLDERS instead of a role folder. */
  customFolder?: string;
  /** Own keywords on the server, e.g. `erledigt` or `zugewiesen:<name>` (lib/assignment.ts). */
  keywords?: string[];
}

interface SampleThread {
  account: "private" | "studio" | "team" | "support";
  subject: Localized;
  messages: SampleMessage[];
}

export const ME_PRIVATE: Address = { name: "Mini", email: "mini@uwumail.example" };
export const ME_STUDIO: Address = { name: "Mini", email: "mini@pixelstudio.example" };
/** The studio's shared mailbox, opened with Mini's Microsoft sign-in. */
export const ME_TEAM: Address = { name: "Pixel Studio Team", email: "team@pixelstudio.example" };
/** The support mailbox Mini's UwUMail server shares with her login. */
export const ME_SUPPORT: Address = { name: "UwUMail Support", email: "support@uwumail.example" };

const leni: Address = { name: "Leni Wanders", email: "leni@wanders.example" };
const noah: Address = { name: "Noah Zockt", email: "noah@zockt.example" };
const mia: Address = { name: "Mia Mood", email: "mia@mood.example" };
const finn: Address = { name: "Finn Creates", email: "finn@creates.example" };
const bakery: Address = { name: "Kaffee & Kuchen", email: "hallo@kaffeekuchen.example" };
const shop: Address = { name: "Pixel Parts Shop", email: "orders@pixelparts.example" };
const bank: Address = { name: "Sparschwein Bank", email: "service@sparschwein.example" };
const client: Address = { name: "Emma Vogt", email: "emma.vogt@brightlabs.example" };
const linkLab: Address = { name: "Link-Labor", email: "labor@linklabor.example" };

/** A Teams meeting link inside a Microsoft Safe Link, as Exchange Online sends it. */
const TEAMS_JOIN = `https://eur01.safelinks.protection.outlook.com/?url=${encodeURIComponent(
  "https://teams.microsoft.com/l/meetup-join/19%3ameeting_UwUDemo%40thread.v2/0?context=%7b%7d",
)}&data=05%7C02%7Cdemo&reserved=0`;

function teamsInvite(lang: Lang) {
  const de = lang === "de";
  return `<div style="font-family:Segoe UI,sans-serif;font-size:14px">
<p>${de ? "Hallo Mini,<br><br>lass uns am Donnerstag um 10 Uhr kurz das Projekt starten." : "Hi Mini,<br><br>let's kick off the project on Thursday at 10."}</p>
<p>${de ? "Viele Grüße<br>Emma" : "Best<br>Emma"}</p>
<hr style="border:0;border-top:1px solid #ddd">
<p style="font-size:20px;font-weight:600">Microsoft Teams ${de ? "Besprechung" : "meeting"}</p>
<p><a href="${TEAMS_JOIN}">${de ? "Jetzt an der Besprechung teilnehmen" : "Join the meeting now"}</a></p>
</div>`;
}

/** Every kind of link the reader treats differently: plain, disguised, wrapped, tracked, insecure, lookalike, mail. */
function linkLabMail(lang: Lang) {
  const de = lang === "de";
  const item = (label: string, href: string, text: string) =>
    `<li style="margin:0 0 10px">${label}: <a href="${href}">${text}</a></li>`;
  return `<div style="font-family:sans-serif;max-width:560px">
<h2 style="margin:0 0 12px">${de ? "Fahr mit der Maus über die Links" : "Hover over the links"}</h2>
<ul style="padding-left:18px">
${item(de ? "Normal" : "Plain", "https://www.pixelparts.example/sets/bubblegum", de ? "Zum Shop" : "To the shop")}
${item(de ? "Getarnt" : "Disguised", "https://sparschwein-sicherheit.example.net/login", "www.sparschwein.example")}
${item(de ? "Link-Scanner" : "Link scanner", "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwanders.example%2Fclip%3Fv%3D2&data=05%7C01&reserved=0", de ? "Lenis Clip" : "Leni's clip")}
${item(de ? "Doppelt verpackt" : "Wrapped twice", "https://www.google.com/url?q=https://urldefense.com/v3/__https://mood.example/playlist__;!!AbC!xyz$&sa=D", "Playlist")}
${item(de ? "Klick-Tracking" : "Click tracking", "https://pixelparts.us1.list-manage.com/track/click?u=abc123&id=def456", de ? "Angebot ansehen" : "See the deal")}
${item(de ? "Unverschlüsselt" : "Not encrypted", "http://kaffeekuchen.example/karte", de ? "Speisekarte" : "Menu")}
${item(de ? "Doppelgänger" : "Lookalike", "https://xn--pypal-4ve.example/konto", de ? "Konto prüfen" : "Check account")}
${item("Mail", "mailto:hallo@kaffeekuchen.example?cc=team@kaffeekuchen.example&subject=Tisch%20reservieren", de ? "Tisch reservieren" : "Book a table")}
</ul></div>`;
}
const lukas: Address = { name: "Lukas Editz", email: "lukas@pixelstudio.example" };

const p = (de: string, en: string): Localized => ({ de, en });

/**
 * A typical table-based newsletter: <style> first, fixed 600px layout and a
 * body stretched to 100% height. These are the cases that break naive readers.
 */
function newsletter(lang: Lang): string {
  const sets = [
    "Bubblegum",
    "Matcha",
    "Midnight",
    "Sakura",
    "Lavender",
    "Peach",
    "Ocean",
    "Forest",
    "Cloud",
    "Ember",
    "Mint",
    "Honey",
  ];
  const rows = sets
    .map(
      (name, index) =>
        `<tr><td class="card"><h3>${index + 1}. ${name}</h3><p>${
          lang === "de"
            ? "PBT-Doubleshot, 142 Tasten, passt auf die meisten Tastaturen."
            : "PBT double-shot, 142 keys, fits most keyboards."
        }</p><a class="cta" href="https://pixelparts.example/sets/${name.toLowerCase()}">${lang === "de" ? "Ansehen" : "View"}</a></td></tr>`,
    )
    .join("");
  return `<style>
html, body { height: 100%; }
body { font-family: Georgia, serif; }
#wrapper { background: #f4efe9; padding: 24px 0; }
#wrapper > table { margin: 0 auto; background: #ffffff; border-radius: 12px; }
td.card { padding: 20px 28px; border-bottom: 1px solid #eee4d8; }
td.card h3 { margin: 0 0 6px; color: #3b2f2a; font-size: 18px; }
.cta { display: inline-block; margin-top: 8px; padding: 8px 14px; background: #3b2f2a; color: #ffffff !important; border-radius: 6px; text-decoration: none; }
</style>
<div id="wrapper"><table width="600" cellpadding="0" cellspacing="0" role="presentation">
<tr><td style="padding:28px;text-align:center"><h1 style="margin:0;color:#3b2f2a">${
    lang === "de" ? "Hallo Herbst!" : "Hello autumn!"
  }</h1><p style="color:#7a6a5f">${lang === "de" ? "Zwölf neue Sets sind da." : "Twelve new sets just landed."}</p></td></tr>
${rows}
<tr><td style="padding:20px;text-align:center;font-size:12px;color:#9a8a7f">Pixel Parts · <a href="https://pixelparts.example/unsubscribe">${
    lang === "de" ? "Abmelden" : "Unsubscribe"
  }</a></td></tr>
</table></div>`;
}

/** A colorful promo made of big colored blocks: automatic dark mode should leave it light. */
function promo(lang: Lang): string {
  const de = lang === "de";
  return `<table width="100%" cellpadding="0" cellspacing="0" role="presentation" style="font-family:Arial,sans-serif">
<tr><td bgcolor="#f08a24" style="padding:48px 32px;text-align:center;color:#ffffff">
<h1 style="margin:0;font-size:34px">${de ? "2 für 1 auf alle Zimtschnecken" : "2 for 1 on all cinnamon rolls"}</h1>
<p style="margin:12px 0 0;font-size:18px">${de ? "Nur dieses Wochenende" : "This weekend only"}</p></td></tr>
<tr><td bgcolor="#2f7d4a" style="padding:36px 32px;color:#ffffff">
<h2 style="margin:0 0 8px">${de ? "Neu: Kürbis-Chai" : "New: pumpkin chai"}</h2>
<p style="margin:0">${de ? "Mit Hafermilch, Zimt und einer Prise Muskat." : "With oat milk, cinnamon and a pinch of nutmeg."}</p></td></tr>
<tr><td bgcolor="#fde7ef" style="padding:28px 32px;color:#8d0f43">
<p style="margin:0">${de ? "Zeig diese Mail an der Kasse. Gilt bis Sonntag, 18 Uhr." : "Show this mail at the counter. Valid until Sunday, 6 pm."}</p></td></tr>
<tr><td bgcolor="#3b2f2a" style="padding:20px 32px;color:#f4efe9;font-size:12px;text-align:center">Kaffee &amp; Kuchen · Lindenstraße 12</td></tr>
</table>`;
}

export const SAMPLE_THREADS: SampleThread[] = [
  {
    account: "private",
    subject: p("Hast du den neuen Clip gesehen?", "Did you see the new clip?"),
    messages: [
      {
        from: leni,
        minutesAgo: 190,
        seen: true,
        body: p(
          "Hey! Ich hab gestern den Sonnenuntergang an der Küste gefilmt. Magst du mal drüberschauen, bevor ich ihn hochlade?",
          "Hey! I filmed the sunset at the coast yesterday. Want to take a look before I upload it?",
        ),
      },
      {
        from: ME_PRIVATE,
        to: [leni],
        bcc: [noah],
        minutesAgo: 170,
        seen: true,
        folder: "sent",
        body: p("Noch nicht! Worum geht's genau?", "Not yet! What's it about?"),
      },
      {
        from: leni,
        minutesAgo: 12,
        body: p(
          "Ein neuer Chill-Vibe zum Abschalten, 30 Sekunden, ganz ohne Musik. Genau dein Ding, glaube ich 🌅",
          "A new chill vibe to switch off, 30 seconds, no music at all. Exactly your thing, I think 🌅",
        ),
        attachments: [
          { filename: "sonnenuntergang-vorschau.jpg", mimeType: "image/jpeg", size: 482_113, inline: false },
        ],
      },
    ],
  },
  {
    account: "private",
    subject: p("Spieleabend am Freitag?", "Game night on Friday?"),
    messages: [
      {
        from: noah,
        minutesAgo: 41,
        body: p(
          "Wir wollen Freitag ab 19 Uhr zocken. Ich bring Snacks mit, du die Controller? Sag Bescheid, ob du dabei bist!",
          "We're planning to play on Friday from 7pm. I'll bring snacks, you bring the controllers? Let me know if you're in!",
        ),
        attachments: [{ filename: "spieleabend-jingle.wav", mimeType: "audio/wav", size: 53_000, inline: false }],
      },
    ],
  },
  {
    account: "team",
    subject: p("Anfrage: Pixel-Workshop im November", "Enquiry: pixel workshop in November"),
    messages: [
      {
        from: finn,
        minutesAgo: 75,
        // Exchange keeps this as the Outlook category "Zugewiesen: Mini".
        keywords: ["zugewiesen:mini"],
        body: p(
          "Hallo liebes Pixel-Studio-Team,\n\nbietet ihr euren Pixel-Art-Workshop im November noch einmal an? Wir wären zu viert und könnten an einem Samstag.\n\nLiebe Grüße\nFinn",
          "Hi dear Pixel Studio team,\n\nare you running your pixel art workshop again in November? We'd be four people and could make a Saturday.\n\nCheers\nFinn",
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("Feedback zum Logo-Entwurf", "Feedback on the logo draft"),
    messages: [
      {
        from: client,
        minutesAgo: 95,
        flagged: true,
        body: p(
          "Hallo Mini,\n\nwir haben uns die drei Varianten angesehen. Variante B gefällt dem Team am besten, nur das Pink dürfte etwas kräftiger sein. Schaffst du eine Überarbeitung bis Mittwoch?\n\nViele Grüße\nEmma",
          "Hi Mini,\n\nwe looked at the three options. The team likes option B best, the pink could just be a bit bolder. Could you manage a revision by Wednesday?\n\nBest\nEmma",
        ),
        attachments: [
          { filename: "logo-varianten.pdf", mimeType: "application/pdf", size: 1_204_331, inline: false },
          { filename: "notizen.txt", mimeType: "text/plain", size: 2_048, inline: false },
          { filename: "logo-review.ics", mimeType: "text/calendar", size: 612, inline: false },
        ],
      },
    ],
  },
  {
    account: "studio",
    subject: p("Kick-off per Teams am Donnerstag", "Kick-off on Teams on Thursday"),
    messages: [
      {
        from: client,
        minutesAgo: 130,
        html: true,
        // Outlook through Exchange Online: the join link wrapped in a Safe Link, and a winmail.dat
        // the engine couldn't unpack (the reader says so instead of offering an unreadable file).
        body: p(teamsInvite("de"), teamsInvite("en")),
        attachments: [{ filename: "winmail.dat", mimeType: "application/ms-tnef", size: 18_432, inline: false }],
      },
    ],
  },
  {
    account: "private",
    subject: p("Deine Bestellung ist unterwegs 📦", "Your order is on its way 📦"),
    messages: [
      {
        from: shop,
        minutesAgo: 60 * 5,
        html: true,
        remote: true,
        body: p(
          '<div style="font-family:sans-serif;max-width:520px"><img src="https://tracking.pixelparts.example/open.gif" width="1" height="1" alt=""><h2 style="color:#333">Gute Nachrichten!</h2><p>Deine Tastatur-Keycaps <b>„Bubblegum“</b> wurden verschickt und kommen voraussichtlich <b>Donnerstag</b> an.</p><img src="' +
            demoBanner("Bubblegum ist unterwegs", "Danke für deine Bestellung bei Pixel Parts!") +
            '" width="480" alt="Pixel Parts"><p><a href="https://pixelparts.example/track/UWU-2048" style="background:#222;color:#fff;padding:10px 16px;border-radius:8px;text-decoration:none">Sendung verfolgen</a></p><img src="https://cdn.pixelparts.example/keycaps.jpg" width="480" alt="Keycaps"><p style="color:#555">Passt auch dazu:</p><table role="presentation"><tr><td><img src="https://cdn.pixelparts.example/mint.jpg" width="150" alt="Mint"></td><td><img src="https://cdn.pixelparts.example/lilac.jpg" width="150" alt="Flieder"></td><td><img src="https://cdn.pixelparts.example/sunset.jpg" width="150" alt="Sonnenuntergang"></td></tr></table></div>',
          '<div style="font-family:sans-serif;max-width:520px"><img src="https://tracking.pixelparts.example/open.gif" width="1" height="1" alt=""><h2 style="color:#333">Good news!</h2><p>Your <b>"Bubblegum"</b> keycaps have shipped and should arrive on <b>Thursday</b>.</p><img src="' +
            demoBanner("Bubblegum is on its way", "Thanks for ordering from Pixel Parts!") +
            '" width="480" alt="Pixel Parts"><p><a href="https://pixelparts.example/track/UWU-2048" style="background:#222;color:#fff;padding:10px 16px;border-radius:8px;text-decoration:none">Track package</a></p><img src="https://cdn.pixelparts.example/keycaps.jpg" width="480" alt="Keycaps"><p style="color:#555">Goes well with:</p><table role="presentation"><tr><td><img src="https://cdn.pixelparts.example/mint.jpg" width="150" alt="Mint"></td><td><img src="https://cdn.pixelparts.example/lilac.jpg" width="150" alt="Lilac"></td><td><img src="https://cdn.pixelparts.example/sunset.jpg" width="150" alt="Sunset"></td></tr></table></div>',
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("Renderfarm ist wieder online", "Render farm is back online"),
    messages: [
      {
        from: lukas,
        minutesAgo: 60 * 7,
        seen: true,
        body: p(
          "Kurze Info: Die Renderfarm läuft wieder. Die Warteschlange von gestern wird gerade abgearbeitet, dein Projekt ist auf Platz 3.",
          "Quick heads-up: the render farm is running again. Yesterday's queue is being processed, your project is number 3.",
        ),
        attachments: [
          { filename: "render-queue.csv", mimeType: "text/csv", size: 164, inline: false },
          { filename: "lukas-editz.vcf", mimeType: "text/vcard", size: 140, inline: false },
        ],
      },
      {
        from: ME_STUDIO,
        to: [lukas],
        minutesAgo: 60 * 6,
        seen: true,
        folder: "sent",
        body: p("Danke dir! 🙏", "Thank you! 🙏"),
      },
    ],
  },
  {
    account: "private",
    subject: p("Ihre Rechnung Nr. 2026-0914", "Your invoice no. 2026-0914"),
    messages: [
      {
        from: { name: "Buchhaltung", email: "rechnung@zahlung-service.example" },
        minutesAgo: 60 * 9,
        body: p(
          "Sehr geehrter Kunde,\n\nanbei Ihre offene Rechnung. Bitte öffnen Sie den Anhang und begleichen Sie den Betrag innerhalb von 24 Stunden.",
          "Dear customer,\n\nplease find your open invoice attached. Open the attachment and pay within 24 hours.",
        ),
        attachments: [
          { filename: "Rechnung_2026-0914.pdf.exe", mimeType: "application/x-msdownload", size: 4, inline: false },
        ],
      },
    ],
  },
  {
    account: "private",
    subject: p("Neue Herbstkarte ☕", "New autumn menu ☕"),
    messages: [
      {
        from: bakery,
        minutesAgo: 60 * 26,
        seen: true,
        html: true,
        body: p(
          '<div style="font-family:Georgia,serif"><h1 style="color:#8a4b2a">Hallo Herbst!</h1><p>Ab heute gibt es Kürbis-Zimtschnecken und unseren Chai Latte mit Hafermilch.</p><p>Bis bald in der Kuchenecke!</p></div>',
          '<div style="font-family:Georgia,serif"><h1 style="color:#8a4b2a">Hello autumn!</h1><p>Starting today: pumpkin cinnamon rolls and our oat milk chai latte.</p><p>See you soon in the cake corner!</p></div>',
        ),
      },
    ],
  },
  {
    account: "private",
    subject: p("Absturz beim Öffnen von Anhängen", "Crash when opening attachments"),
    messages: [
      {
        from: finn,
        minutesAgo: 60 * 3,
        customFolder: "projects-uwumail-bugs",
        body: p(
          "Wenn ich einen PDF-Anhang doppelt anklicke, passiert gar nichts. Kannst du dir das mal ansehen?",
          "Double-clicking a PDF attachment does nothing at all. Could you take a look?",
        ),
      },
    ],
  },
  {
    account: "private",
    subject: p("Herbst-Aktion: 2 für 1 🎃", "Autumn deal: 2 for 1 🎃"),
    messages: [
      {
        from: bakery,
        minutesAgo: 60 * 29,
        seen: true,
        html: true,
        body: p(promo("de"), promo("en")),
      },
    ],
  },
  {
    account: "private",
    subject: p("Haha nein, war nur Spaß", "Haha no, just kidding"),
    messages: [
      {
        from: mia,
        minutesAgo: 60 * 30,
        seen: true,
        answered: true,
        body: p(
          "Ich zieh natürlich nicht nach Island. Aber ein Urlaub dort wär schon was, oder? 😄",
          "Of course I'm not moving to Iceland. But a holiday there would be something, right? 😄",
        ),
      },
    ],
  },
  {
    account: "private",
    subject: p("Herbst-Newsletter: 12 neue Keycap-Sets", "Autumn newsletter: 12 new keycap sets"),
    messages: [
      {
        from: shop,
        minutesAgo: 60 * 27,
        seen: true,
        html: true,
        body: p(newsletter("de"), newsletter("en")),
      },
    ],
  },
  {
    account: "private",
    subject: p("Dein Kontoauszug für August", "Your statement for August"),
    messages: [
      {
        from: bank,
        minutesAgo: 60 * 48,
        seen: true,
        body: p(
          "Dein Kontoauszug für August steht in deinem Online-Banking bereit. Aus Sicherheitsgründen senden wir keine Links per Mail.",
          "Your August statement is ready in online banking. For your security, we never send links by email.",
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("Schick mir mal den Link", "Send me the link"),
    messages: [
      {
        from: finn,
        minutesAgo: 60 * 72,
        seen: true,
        body: p(
          "Du hattest von diesem Tool für Farbpaletten erzählt. Schick mir mal den Link, ich find ihn nicht mehr.",
          "You mentioned that color palette tool. Send me the link, I can't find it anymore.",
        ),
      },
    ],
  },
  {
    account: "private",
    subject: p("Link-Check: Wohin führen diese Links?", "Link check: where do these links go?"),
    messages: [
      {
        from: linkLab,
        to: [ME_PRIVATE, leni],
        cc: [mia],
        replyTo: [{ name: "Link-Labor Hilfe", email: "hilfe@linklabor.example" }],
        minutesAgo: 45,
        html: true,
        body: p(linkLabMail("de"), linkLabMail("en")),
      },
    ],
  },
  // The support mailbox the UwUMail server shares with Mini: assigned and done marks of the team.
  {
    account: "support",
    subject: p("Passwort vergessen", "Forgot my password"),
    messages: [
      {
        from: noah,
        minutesAgo: 50,
        keywords: ["zugewiesen:mini"],
        body: p(
          "Hallo,\n\nich komme nicht mehr in mein Postfach, das Passwort wird nicht angenommen. Könnt ihr helfen?\n\nNoah",
          "Hi,\n\nI can't get into my mailbox any more, the password isn't accepted. Can you help?\n\nNoah",
        ),
      },
    ],
  },
  {
    account: "support",
    subject: p("Rechnung doppelt abgebucht", "Charged twice"),
    messages: [
      {
        from: mia,
        minutesAgo: 140,
        keywords: ["zugewiesen:leni_wanders"],
        body: p(
          "Hallo Support,\n\ndiesen Monat wurde mein Abo zweimal abgebucht. Bitte erstattet mir eine Zahlung.\n\nDanke, Mia",
          "Hi support,\n\nmy subscription was charged twice this month. Please refund one payment.\n\nThanks, Mia",
        ),
      },
    ],
  },
  {
    account: "support",
    subject: p("Danke für die schnelle Hilfe!", "Thanks for the quick help!"),
    messages: [
      {
        from: finn,
        minutesAgo: 600,
        seen: true,
        keywords: ["erledigt", "zugewiesen:mini"],
        body: p(
          "Hat alles geklappt, meine Mails sind wieder da. Danke euch!\n\nFinn",
          "Everything worked, my mail is back. Thank you!\n\nFinn",
        ),
      },
    ],
  },
  {
    account: "support",
    subject: p("Frage zu eigenen Domains", "Question about custom domains"),
    messages: [
      {
        from: leni,
        minutesAgo: 25,
        body: p(
          "Hi,\n\nkann ich meine eigene Domain mit UwUMail nutzen? Wenn ja, wie richte ich das ein?\n\nLeni",
          "Hi,\n\ncan I use my own domain with UwUMail? If so, how do I set it up?\n\nLeni",
        ),
      },
    ],
  },
];

// Calendar mail (see features/calendar/Invitation): an answer to Mini's own event, and a
// cancellation that only looks like it comes from the organizer.
SAMPLE_THREADS.push(
  {
    account: "private",
    subject: p("Zugesagt: Spieleabend", "Accepted: Game night"),
    messages: [
      {
        from: noah,
        minutesAgo: 25,
        body: p("Bin dabei! 🎮", "Count me in! 🎮"),
        attachments: [{ filename: "game-night-reply.ics", mimeType: "text/calendar", size: 480, inline: false }],
      },
    ],
  },
  {
    account: "studio",
    subject: p("Abgesagt: Logo-Besprechung", "Cancelled: Logo review"),
    messages: [
      {
        // Emma's name, but not her address: the invitation card doesn't believe it.
        from: { name: "Emma Vogt", email: "emma.vogt@brightlabs-events.example" },
        minutesAgo: 15,
        body: p(
          "Hallo Mini,\n\ndie Logo-Besprechung fällt leider aus.\n\nEmma",
          "Hi Mini,\n\nthe logo review is off, sorry.\n\nEmma",
        ),
        attachments: [{ filename: "logo-review-cancel.ics", mimeType: "text/calendar", size: 402, inline: false }],
      },
    ],
  },
);

// Appointments in mail (see features/dates): a sale, an invitation among friends, a poster.
SAMPLE_THREADS.push(
  {
    account: "private",
    subject: p("Pixel Days: bis zu 40 % auf Keycaps ⌨️", "Pixel Days: up to 40% off keycaps ⌨️"),
    messages: [{ from: shop, minutesAgo: 95, html: true, body: saleMail }],
  },
  {
    account: "private",
    subject: p("Lesung mit Leni 📚", "Leni's reading 📚"),
    messages: [{ from: mia, minutesAgo: 130, body: readingMail }],
  },
  {
    account: "private",
    subject: p("Unser Herbstfest 🍂", "Our autumn fair 🍂"),
    messages: [{ from: bakery, minutesAgo: 200, html: true, body: posterMail, imageText: posterText }],
  },
);

// DMARC, TLS and failure reports for the studio's domains (see backend/demo-reports and
// features/reports): enough of them for UwUMail to ask whether they belong in the report overview.
const dmarcGoogle: Address = { name: "Google", email: "noreply-dmarc-support@google.example" };
const dmarcOutlook: Address = { name: "DMARC Aggregate Report", email: "dmarcreport@outlook.example" };
const dmarcYahoo: Address = { name: "Yahoo", email: "dmarc@yahoo.example" };
const reportBody = p(
  "Dies ist ein automatisch erstellter DMARC-Bericht. Die Auswertung steht im Anhang.",
  "This is an automatically generated DMARC report. The results are attached.",
);
SAMPLE_THREADS.push(
  {
    account: "studio",
    subject: p(
      "Report Domain: pixelstudio.example Submitter: google.example Report-ID: 1290457731",
      "Report Domain: pixelstudio.example Submitter: google.example Report-ID: 1290457731",
    ),
    messages: [
      {
        from: dmarcGoogle,
        minutesAgo: 320,
        seen: true,
        body: reportBody,
        attachments: [
          {
            filename: "google.example!pixelstudio.example!1765324800!1765411199.zip",
            mimeType: "application/zip",
            size: 1_824,
            inline: false,
          },
        ],
      },
    ],
  },
  {
    account: "studio",
    subject: p(
      "[Preview] Report Domain: pixelstudio.example Submitter: outlook.example Report-ID: 6b2f0c",
      "[Preview] Report Domain: pixelstudio.example Submitter: outlook.example Report-ID: 6b2f0c",
    ),
    messages: [
      {
        from: dmarcOutlook,
        minutesAgo: 1_510,
        seen: true,
        body: reportBody,
        attachments: [
          {
            filename: "outlook.example!pixelstudio.example!1765238400!1765324800.xml.gz",
            mimeType: "application/gzip",
            size: 2_310,
            inline: false,
          },
        ],
      },
    ],
  },
  {
    account: "studio",
    subject: p(
      "Report Domain: studio-shop.example Submitter: yahoo.example Report-ID: 1765238400.42",
      "Report Domain: studio-shop.example Submitter: yahoo.example Report-ID: 1765238400.42",
    ),
    messages: [
      {
        from: dmarcYahoo,
        minutesAgo: 2_880,
        seen: true,
        body: reportBody,
        attachments: [
          {
            filename: "yahoo.example!studio-shop.example!1765152000!1765238399.xml.gz",
            mimeType: "application/gzip",
            size: 980,
            inline: false,
          },
        ],
      },
    ],
  },
  {
    account: "studio",
    subject: p(
      "Report Domain: pixelstudio.example Submitter: google.example Report-ID: <2026.12.10T00:00:00Z+pixelstudio.example@google.example>",
      "Report Domain: pixelstudio.example Submitter: google.example Report-ID: <2026.12.10T00:00:00Z+pixelstudio.example@google.example>",
    ),
    messages: [
      {
        from: { name: "Google", email: "noreply-smtp-tls-reporting@google.example" },
        minutesAgo: 1_400,
        seen: true,
        body: p("Dies ist ein SMTP-TLS-Bericht (RFC 8460).", "This is an SMTP TLS report (RFC 8460)."),
        attachments: [
          {
            filename: "google.example!pixelstudio.example!1765324800!1765411199!001.json.gz",
            mimeType: "application/tlsrpt+gzip",
            size: 640,
            inline: false,
          },
        ],
      },
    ],
  },
  {
    account: "studio",
    subject: p("DMARC Failure Report for pixelstudio.example", "DMARC Failure Report for pixelstudio.example"),
    messages: [
      {
        from: { name: "DMARC Forensics", email: "dmarc-forensic@mailhost.example" },
        minutesAgo: 700,
        seen: true,
        body: p(
          "Eine Nachricht mit Absender pixelstudio.example hat die DMARC-Prüfung nicht bestanden.",
          "A message from pixelstudio.example failed the DMARC check.",
        ),
        attachments: [{ filename: "report.eml", mimeType: "message/feedback-report", size: 3_120, inline: false }],
      },
    ],
  },
);

// System mail for the demo's sender group "Systems" (see DemoBackend.senderGroupList): it waits
// in the group's view instead of the studio's inbox.
const monitoring: Address = { name: "Monitoring", email: "alerts@monitoring.example" };
const nas: Address = { name: "Studio-NAS", email: "nas@storage.example" };
SAMPLE_THREADS.push(
  {
    account: "studio",
    subject: p("PROBLEM: Webserver antwortet langsam", "PROBLEM: Web server responding slowly"),
    messages: [
      {
        from: monitoring,
        minutesAgo: 40,
        body: p(
          "Trigger: Antwortzeit > 2 s auf web-01\nSchwere: Warnung\nSeit: 10 Minuten",
          "Trigger: response time > 2 s on web-01\nSeverity: warning\nSince: 10 minutes",
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("OK: Webserver antwortet wieder normal", "OK: Web server back to normal"),
    messages: [
      {
        from: monitoring,
        minutesAgo: 22,
        body: p(
          "Trigger aufgelöst: Antwortzeit auf web-01 normal.",
          "Trigger resolved: response time on web-01 is normal.",
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("Datensicherung erfolgreich abgeschlossen", "Backup task completed"),
    messages: [
      {
        from: nas,
        minutesAgo: 380,
        seen: true,
        body: p(
          "Die Sicherungsaufgabe „Projekte“ wurde erfolgreich abgeschlossen (412 GB, 1 h 12 min).",
          'The backup task "Projects" completed successfully (412 GB, 1 h 12 min).',
        ),
      },
    ],
  },
  {
    account: "studio",
    subject: p("Festplatte 3 meldet fehlerhafte Sektoren", "Drive 3 reports bad sectors"),
    messages: [
      {
        from: nas,
        minutesAgo: 1_200,
        body: p(
          "Auf Festplatte 3 wurden 8 fehlerhafte Sektoren gefunden. Bitte den Zustand des Speicherpools prüfen.",
          "Drive 3 found 8 bad sectors. Please check the health of the storage pool.",
        ),
      },
    ],
  },
);

export const DEMO_ACCOUNTS: Account[] = [
  {
    id: "acc-private",
    name: "Privat",
    email: ME_PRIVATE.email,
    displayName: "Mini",
    color: "pink",
    auth: "password",
    status: { state: "idle" },
    protocol: "jmap",
    protocols: ["imap", "jmap"],
  },
  {
    id: "acc-support",
    name: ME_SUPPORT.email,
    email: ME_SUPPORT.email,
    displayName: ME_SUPPORT.name!,
    color: "pink",
    auth: "password",
    status: { state: "idle" },
    protocol: "jmap",
    protocols: ["jmap"],
    parentId: "acc-private",
    serverShared: true,
  },
  {
    id: "acc-studio",
    name: "Studio",
    email: ME_STUDIO.email,
    displayName: "Mini",
    color: "violet",
    auth: "microsoft",
    status: { state: "idle" },
    protocol: "imap",
    protocols: ["imap"],
    sharedSearch: "done",
  },
  {
    id: "acc-studio-team",
    name: ME_TEAM.email,
    email: ME_TEAM.email,
    displayName: ME_TEAM.name!,
    color: "violet",
    auth: "microsoft",
    status: { state: "idle" },
    protocol: "imap",
    protocols: ["imap"],
    parentId: "acc-studio",
  },
];

const FOLDER_NAMES: Record<FolderRole, Localized> = {
  inbox: p("Posteingang", "Inbox"),
  sent: p("Gesendet", "Sent"),
  drafts: p("Entwürfe", "Drafts"),
  archive: p("Archiv", "Archive"),
  trash: p("Papierkorb", "Trash"),
  junk: p("Spam", "Junk"),
};

const ROLES: FolderRole[] = ["inbox", "drafts", "sent", "archive", "junk", "trash"];

/** Custom folders, nested like a real mailbox: [key, parent key, German name, English name]. */
const CUSTOM_FOLDERS: [string, string | null, string, string][] = [
  ["receipts", null, "Rechnungen", "Receipts"],
  ["clients", null, "Kunden", "Clients"],
  ["clients-bright", "clients", "Bright Labs", "Bright Labs"],
  ["clients-bakery", "clients", "Kaffee & Kuchen", "Kaffee & Kuchen"],
  ["projects", null, "Projekte", "Projects"],
  ["projects-uwumail", "projects", "UwUMail", "UwUMail"],
  ["projects-uwumail-bugs", "projects-uwumail", "Bugs", "Bugs"],
  ["projects-uwumail-ideas", "projects-uwumail", "Ideen", "Ideas"],
  // What Exchange lists over IMAP besides mail; the sidebar folds them into "More folders".
  ["calendar", null, "Kalender", "Calendar"],
  ["notes", null, "Notizen", "Notes"],
  ["journal", null, "Journal", "Journal"],
];

/** A mailbox's folders; `custom` adds the nested ones people make themselves. */
export function buildFolders(accountId: string, lang: Lang, custom = true): Folder[] {
  const folders: Folder[] = ROLES.map((role) => ({
    id: `${accountId}:${role}`,
    accountId,
    name: FOLDER_NAMES[role][lang],
    path: role.toUpperCase(),
    role,
    parentId: null,
    selectable: true,
    unread: 0,
    total: 0,
  }));
  for (const [key, parent, de, en] of custom ? CUSTOM_FOLDERS : []) {
    folders.push({
      id: `${accountId}:${key}`,
      accountId,
      name: lang === "de" ? de : en,
      path: key.replace(/-/g, "/"),
      role: null,
      parentId: parent ? `${accountId}:${parent}` : null,
      selectable: true,
      unread: 0,
      total: 0,
    });
  }
  return folders;
}

/** Text in the demo mails' pictures by message id, as a server's or the system's OCR would read it. */
export const DEMO_IMAGE_TEXT = new Map<string, string>();

export function buildMessages(lang: Lang, now = Date.now()): Message[] {
  const messages: Message[] = [];
  let counter = 0;
  SAMPLE_THREADS.forEach((thread, threadIndex) => {
    const accountId = {
      private: "acc-private",
      studio: "acc-studio",
      team: "acc-studio-team",
      support: "acc-support",
    }[thread.account];
    const me = { private: ME_PRIVATE, studio: ME_STUDIO, team: ME_TEAM, support: ME_SUPPORT }[thread.account];
    const threadId = `thr-${threadIndex + 1}`;
    for (const sample of thread.messages) {
      counter += 1;
      const body = typeof sample.body === "function" ? sample.body(lang, now) : sample.body[lang];
      const text = sample.html
        ? body
            .replace(/<style[\s\S]*?<\/style>/gi, " ")
            .replace(/<[^>]+>/g, " ")
            .replace(/\s+/g, " ")
            .trim()
        : body;
      const isReply = messages.some((m) => m.threadId === threadId);
      messages.push({
        id: `msg-${counter}`,
        threadId,
        accountId,
        folderId: `${accountId}:${sample.customFolder ?? sample.folder ?? "inbox"}`,
        from: sample.from,
        to: sample.to ?? [me],
        cc: sample.cc ?? [],
        bcc: sample.bcc ?? [],
        replyTo: sample.replyTo ?? [],
        subject: (isReply ? "Re: " : "") + thread.subject[lang],
        date: new Date(now - sample.minutesAgo * 60_000).toISOString(),
        flags: {
          seen: sample.seen ?? false,
          flagged: sample.flagged ?? false,
          answered: sample.answered ?? false,
          draft: false,
        },
        snippet: text.slice(0, 140),
        bodyHtml: sample.html ? body : null,
        bodyText: sample.html ? text : body,
        hasRemoteContent: sample.remote ?? false,
        attachments: (sample.attachments ?? []).map((a, i) => ({ ...a, id: `att-${counter}-${i}` })),
        ...(sample.keywords ? { keywords: sample.keywords } : {}),
      });
      if (sample.imageText) DEMO_IMAGE_TEXT.set(`msg-${counter}`, sample.imageText(lang, now));
    }
  });
  return messages;
}

export function welcomeMessage(lang: Lang, id: string): Message {
  const from: Address = { name: "UwUMail", email: "hello@uwumail.example" };
  const subject = lang === "de" ? "Willkommen bei UwUMail (◕‿◕✿)" : "Welcome to UwUMail (◕‿◕✿)";
  const text =
    lang === "de"
      ? "Schön, dass du da bist! Das hier ist eine Demo-Mail, sie kam gerade frisch rein. Probier mal die Tastenkürzel aus: c zum Schreiben, / zum Suchen."
      : "So happy you're here! This is a demo message that just arrived. Try the shortcuts: c to compose, / to search.";
  return {
    id,
    threadId: `thr-${id}`,
    accountId: "acc-private",
    folderId: "acc-private:inbox",
    from,
    to: [ME_PRIVATE],
    cc: [],
    replyTo: [],
    subject,
    date: new Date().toISOString(),
    flags: { seen: false, flagged: false, answered: false, draft: false },
    snippet: text.slice(0, 140),
    bodyHtml: null,
    bodyText: text,
    hasRemoteContent: false,
    attachments: [],
  };
}
