//! What the reader shows above a mail's body besides the invitation, as the desktop app does:
//! the out-of-office banner (`Engine::vacations`), the parcel chip (`shipments`), "Abmelden" for
//! newsletters (`unsubscribe`), the sign-in codes (`verification_codes_for`) and the dates found in
//! the mail (`mail_dates`, "In Kalender" and "Erinnern"); and what happens to an attachment that is
//! opened or saved: the question before a file that can run programs, the preview for pictures
//! and text (with the picture's text read by `image_text`), everything else to the system.
//!
//! The page (ui/extras.slint) reads the `ReaderExtras` global; [`show`] fills it for the open
//! conversation, [`wire`] answers its callbacks.

use std::cell::RefCell;
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, NaiveDateTime, Utc};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::attachments::{AttachmentFile, is_app_package};
use uwumail_core::calendar::dates;
use uwumail_core::engine::{AccountVacation, unsubscribe_address};
use uwumail_core::jmap_verification::VerificationCode;
use uwumail_core::mail_dates::{DetectedEvent, MailContext, events_in_mail};
use uwumail_core::model::{Message, ThreadDetail, UnsubscribeFallback, UnsubscribeOutcome};
use uwumail_core::shipments::Shipment;

use crate::engine::{Online, local_zone};
use crate::{App, AppWindow, CodeChip, Ctx, DateItem, ReaderExtras};

const WEEKDAYS: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
const MONTHS: [&str; 12] =
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];
const MONTHS_LONG: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
/// At most this much of the mail goes into an event's notes.
const MAX_QUOTE: usize = 400;
/// A text attachment shows its first megabyte.
const MAX_TEXT: u64 = 1 << 20;
/// Out-of-office replies are asked of the servers again after this long.
const VACATIONS_FRESH: Duration = Duration::from_secs(600);

/// The out-of-office replies as last asked, when, and the mailboxes' addresses by account id.
type Vacations = (Instant, Vec<AccountVacation>, Vec<(String, String)>);

/// The open conversation as far as the extras need it, and what a dialog is about.
#[derive(Default)]
struct State {
    ctx: Option<Ctx>,
    thread: Option<String>,
    /// The newest mail that isn't a draft: newsletters and dates are its.
    newest: Option<Message>,
    codes: Vec<VerificationCode>,
    events: Vec<DetectedEvent>,
    tracking: Option<String>,
    /// The unsubscribe question after a refusal asks for the other way.
    other_way: bool,
    /// The file the danger question is about, and what to do with it.
    pending: Option<(String, AttachmentFile)>,
    /// The previewed file and its attachment id.
    preview: Option<(String, AttachmentFile)>,
    vacations: Option<Vacations>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| f(&mut state.borrow_mut()))
}

/// Runs `work` on the engine and hands its result to `done` on the event loop, while `thread` is
/// still the open conversation. Safe while the page's state is borrowed (unlike `Ctx::remote`).
fn later<T, F>(online: &Arc<Online>, thread: Option<String>, work: F, done: impl FnOnce(&Ctx, &AppWindow, T) + 'static)
where
    T: Send + 'static,
    F: std::future::Future<Output = T> + Send + 'static,
{
    let handle = online.spawn(work);
    let spawned = slint::spawn_local(async move {
        let Ok(value) = handle.await else { return };
        let Some(ctx) = with(|s| s.ctx.clone()) else { return };
        let Some(ui) = ctx.ui() else { return };
        if thread.is_some() && with(|s| s.thread != thread) {
            return;
        }
        done(&ctx, &ui, value);
    });
    if let Err(err) = spawned {
        crate::body::log(&format!("no event loop: {err}"));
    }
}

/// Fills the extras for the open conversation (called whenever the reader shows it).
pub(crate) fn show(ui: &AppWindow, app: &App, detail: &ThreadDetail, in_junk: bool) {
    let data = ui.global::<ReaderExtras>();
    let thread = Some(detail.thread.id.clone());
    let newest = detail.messages.iter().filter(|m| !m.flags.draft).max_by(|a, b| a.date.cmp(&b.date)).cloned();
    if with(|s| s.thread != thread) {
        data.set_dates_open(false);
        data.set_shipment(SharedString::new());
        data.set_shipment_trackable(false);
        with(|s| s.tracking = None);
    }
    data.set_can_unsubscribe(newest.as_ref().is_some_and(|m| m.unsubscribe.is_some()));

    let now = Local::now().naive_local();
    let events = match &newest {
        Some(m) if !in_junk && crate::invitation::newest_carrying(std::slice::from_ref(m)).is_none() => {
            upcoming(found_dates(m), now)
        }
        _ => Vec::new(),
    };
    let (items, summary) = date_items(&events, now);
    data.set_dates(ModelRc::new(VecModel::from(items)));
    data.set_dates_summary(summary.into());

    let ids: Vec<String> = detail.messages.iter().map(|m| m.id.clone()).collect();
    let codes = match &app.online {
        Some(online) => online.engine.verification_codes_for(&ids),
        None => Vec::new(),
    };
    let chips: Vec<CodeChip> = codes.iter().filter_map(|c| code_chip(c, Utc::now())).collect();
    data.set_codes(ModelRc::new(VecModel::from(chips)));
    with(|s| {
        s.thread = thread.clone();
        s.newest = newest;
        s.codes = codes;
        s.events = events;
    });

    let Some(online) = &app.online else { return };
    let engine = online.engine.clone();
    later(online, thread, async move { engine.shipments(false).await }, move |_, ui, found| {
        let shipment = found.ok().and_then(|all| shipment_of(&all, &ids).cloned());
        let data = ui.global::<ReaderExtras>();
        data.set_shipment(shipment.as_ref().map(|s| shipment_label(&s.status)).unwrap_or_default().into());
        let tracking = shipment.and_then(|s| s.tracking_url.or(s.shop_tracking_url));
        data.set_shipment_trackable(tracking.is_some());
        with(|s| s.tracking = tracking);
    });
    show_vacations(ui, online);
}

/// The out-of-office banner: asked of the servers at most every ten minutes.
fn show_vacations(ui: &AppWindow, online: &Arc<Online>) {
    let fresh = with(|s| s.vacations.as_ref().filter(|(at, ..)| at.elapsed() < VACATIONS_FRESH).cloned());
    if let Some((_, vacations, mailboxes)) = fresh {
        let (title, detail) = vacation_banner(&vacations, &mailboxes, Utc::now());
        let data = ui.global::<ReaderExtras>();
        data.set_vacation(title.into());
        data.set_vacation_detail(detail.into());
        return;
    }
    // Asked once at a time: a placeholder until the answer comes.
    with(|s| s.vacations = Some((Instant::now(), Vec::new(), Vec::new())));
    let engine = online.engine.clone();
    later(
        online,
        None,
        async move {
            let mailboxes = engine.list_accounts().unwrap_or_default().into_iter().map(|a| (a.id, a.email)).collect();
            (engine.vacations().await.unwrap_or_default(), mailboxes)
        },
        |_, ui, (vacations, mailboxes): (Vec<AccountVacation>, Vec<(String, String)>)| {
            let (title, detail) = vacation_banner(&vacations, &mailboxes, Utc::now());
            let data = ui.global::<ReaderExtras>();
            data.set_vacation(title.into());
            data.set_vacation_detail(detail.into());
            with(|s| s.vacations = Some((Instant::now(), vacations, mailboxes)));
        },
    );
}

/// Connects the `ReaderExtras` callbacks.
pub(crate) fn wire(ui: &AppWindow, ctx: &Ctx) {
    with(|s| s.ctx = Some(ctx.clone()));
    let data = ui.global::<ReaderExtras>();
    let c = ctx.clone();
    data.on_copied(move |said| c.show_toast(&said, "", false));
    let c = ctx.clone();
    data.on_open_vacation(move || {
        // The settings page (and its out-of-office section) is the settings thread's.
        if let Some(ui) = c.ui() {
            ui.set_section(4);
        }
    });
    let c = ctx.clone();
    data.on_track_shipment(move || {
        if let Some(url) = with(|s| s.tracking.clone()) {
            c.clicked_link(&url);
        }
    });
    let c = ctx.clone();
    data.on_open_code(move |i| {
        let url = with(|s| s.codes.get(i as usize).and_then(|code| code.url.clone()));
        if let Some(url) = url {
            c.clicked_link(&url);
        }
    });
    let c = ctx.clone();
    data.on_add_date(move |i| add_date(&c, i as usize));
    let c = ctx.clone();
    data.on_remind_date(move |i| remind(&c, i as usize));
    let c = ctx.clone();
    data.on_unsubscribe(move || ask_unsubscribe(&c));
    let c = ctx.clone();
    data.on_unsubscribe_answered(move || unsubscribe(&c));
    let c = ctx.clone();
    data.on_danger_answered(move || {
        if let Some((action, file)) = with(|s| s.pending.take()) {
            c.deliver(&action, &file);
        }
    });
    let c = ctx.clone();
    data.on_preview_external(move || {
        if let Some((_, file)) = with(|s| s.preview.clone()) {
            c.deliver("open", &file);
        }
    });
    let c = ctx.clone();
    data.on_preview_save(move || {
        if let Some((_, file)) = with(|s| s.preview.clone()) {
            c.deliver("save", &file);
        }
    });
    let c = ctx.clone();
    data.on_preview_read_text(move || read_picture(&c));

    // For pictures: UWUMAIL_EXTRAS_DIALOG=unsubscribe or =attachment opens that dialog for the open mail, =dates unfolds the dates.
    if let Ok(which) = std::env::var("UWUMAIL_EXTRAS_DIALOG") {
        let c = ctx.clone();
        slint::Timer::single_shot(Duration::from_millis(500), move || match which.as_str() {
            "unsubscribe" => ask_unsubscribe(&c),
            "dates" => {
                if let Some(ui) = c.ui() {
                    ui.global::<ReaderExtras>().set_dates_open(true);
                }
            }
            _ => {
                let first = with(|s| {
                    s.newest.as_ref().and_then(|m| m.attachments.iter().find(|a| !a.inline)).map(|a| a.id.clone())
                });
                if let Some(id) = first {
                    c.attachment("open", &id);
                }
            }
        });
    }
}

// --- Dates ---

/// The dates in a mail's text (quotes, signatures and footers left out).
fn found_dates(message: &Message) -> Vec<DetectedEvent> {
    let html = match (&message.body_html, &message.body_text) {
        (Some(html), _) => html.clone(),
        (None, Some(text)) => uwumail_core::mime::text_to_html(text),
        (None, None) => return Vec::new(),
    };
    let reference = dates::parse_instant(&message.date)
        .and_then(|ms| dates::zoned_wall(ms, &local_zone()))
        .unwrap_or_else(|| dates::format_wall(Local::now().naive_local()));
    events_in_mail(&html, MailContext { subject: &message.subject, reference: &reference, locale: "de-DE" })
}

/// What is still ahead at `now`, as the desktop app's `isUpcoming`.
fn upcoming(events: Vec<DetectedEvent>, now: NaiveDateTime) -> Vec<DetectedEvent> {
    let now = dates::format_wall(now);
    events.into_iter().filter(|e| !e.past && e.end > now).collect()
}

fn day_label(t: NaiveDateTime, weekday: bool, year: bool) -> String {
    let day = format!("{}. {}", t.day(), MONTHS[t.month0() as usize]);
    let day = if weekday { format!("{}, {day}", WEEKDAYS[t.weekday().num_days_from_monday() as usize]) } else { day };
    if year { format!("{day} {}", t.year()) } else { day }
}

/// When an appointment is, short, as `whenLabel` with the German locale: "6.–9. Okt.",
/// "Fr., 18. Dez., 19:30–20:30". The year only when it isn't this one, an end only when known.
fn when_label(event: &DetectedEvent, now: NaiveDateTime) -> String {
    let (Some(start), Some(end)) = (dates::parse_wall(&event.start), dates::parse_wall(&event.end)) else {
        return event.start.clone();
    };
    let year = |t: NaiveDateTime| t.year() != now.year();
    if event.all_day {
        let last = end - chrono::Duration::days(1);
        if last.date() <= start.date() {
            return day_label(start, true, year(start));
        }
        if (start.year(), start.month()) == (last.year(), last.month()) {
            return format!("{}.–{}", start.day(), day_label(last, false, year(last)));
        }
        return format!("{} – {}", day_label(start, false, year(start)), day_label(last, false, year(last)));
    }
    let first = format!("{}, {}", day_label(start, true, year(start)), start.format("%H:%M"));
    match () {
        _ if !event.end_known => first,
        _ if end.date() == start.date() => format!("{first}–{}", end.format("%H:%M")),
        _ => format!("{first} – {}, {}", day_label(end, true, year(end)), end.format("%H:%M")),
    }
}

/// When "Erinnern" brings the mail back, as the desktop app's `reminderPresets`: a day before at
/// 8, else the latest of a week, three days before or the day itself at 8 still ahead.
fn reminder_at(event: &DetectedEvent, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let start = dates::parse_wall(&event.start)?;
    let day = start.date();
    let due = if event.all_day { (day + chrono::Days::new(1)).and_hms_opt(0, 0, 0)? } else { start };
    let presets: Vec<(u64, NaiveDateTime)> = [7, 3, 1, 0]
        .into_iter()
        .filter_map(|days| Some((days, (day - chrono::Days::new(days)).and_hms_opt(8, 0, 0)?)))
        .filter(|(_, at)| *at > now && *at < due)
        .collect();
    presets.iter().find(|(days, _)| *days == 1).or(presets.last()).map(|(_, at)| *at)
}

/// The reminder's time as the toast and the hint say it: "Do., 17. Dez., 08:00".
fn moment(at: NaiveDateTime) -> String {
    format!("{}, {}", day_label(at, true, false), at.format("%H:%M"))
}

/// The other reading of 10/12-like dates: "Oder 12. Oktober 2026?".
fn swapped(event: &DetectedEvent) -> Option<String> {
    let start = dates::parse_wall(&event.start)?;
    let (day, month) = (start.day(), start.month());
    (day <= 12 && day != month).then(|| format!("Oder {month}. {} {}?", MONTHS_LONG[day as usize - 1], start.year()))
}

/// The bar's rows, and "3 Termine erkannt" when there are several (empty for one).
fn date_items(events: &[DetectedEvent], now: NaiveDateTime) -> (Vec<DateItem>, String) {
    let items = events
        .iter()
        .map(|event| {
            let when = when_label(event, now);
            let doubt = [
                event.ambiguous.then(|| swapped(event)).flatten(),
                event.weekday_mismatch.then(|| "Der Wochentag passt nicht zum Datum.".to_string()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            let remind = event.deadline.then(|| reminder_at(event, now)).flatten();
            DateItem {
                when: if event.deadline { format!("Frist {when}") } else { when }.into(),
                title: event.title.clone().into(),
                deadline: event.deadline,
                doubt: doubt.into(),
                remind: remind.is_some(),
                remind_hint: remind
                    .map(|at| format!("Mail bis {} zurückstellen, dann kommt sie ungelesen wieder", moment(at)))
                    .unwrap_or_default()
                    .into(),
            }
        })
        .collect();
    let summary = match events.len() {
        0 | 1 => String::new(),
        n if events.iter().all(|e| e.deadline) => format!("{n} Fristen erkannt"),
        n => format!("{n} Termine erkannt"),
    };
    (items, summary)
}

/// The notes of an event from a mail, as the desktop app's `eventDraft`.
fn event_notes(event: &DetectedEvent, message: &Message) -> String {
    let chars: Vec<char> = event.quote.chars().collect();
    let quote = if chars.len() > MAX_QUOTE {
        format!("{}…", chars[..MAX_QUOTE - 1].iter().collect::<String>().trim_end())
    } else {
        event.quote.clone()
    };
    let sender = match message.from.name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(name) => format!("{name} <{}>", message.from.email),
        None => message.from.email.clone(),
    };
    let subject = if message.subject.is_empty() { "(kein Betreff)" } else { &message.subject };
    [
        event.description.clone().map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        (!quote.is_empty()).then(|| format!("„{quote}“")),
        Some(format!("Aus der Mail „{subject}“ von {sender}")),
        event.url.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// The calendar's editor for a found date, filled in; the person checks it and saves.
fn event_form(event: &DetectedEvent, message: &Message) -> crate::calendar::Form {
    let zone = local_zone();
    // The editor works on this device's clock.
    let local = |wall: &str| match &event.time_zone {
        Some(from) if !event.all_day && *from != zone => {
            dates::convert_wall(wall, from, &zone).unwrap_or_else(|| wall.to_string())
        }
        _ => wall.to_string(),
    };
    let (start, end) = (local(&event.start), local(&event.end));
    let last = if event.all_day { dates::add_days(&dates::date_of(&end), -1) } else { dates::date_of(&end) };
    let mut form = crate::calendar::Form::new_on(&dates::date_of(&start), "", 0, "");
    form.title = event.title.clone();
    form.all_day = event.all_day;
    if !event.all_day {
        form.start_time = dates::clock_of(&start);
        form.end_time = dates::clock_of(&end);
    }
    form.end_date = crate::calendar::short_date(&last.max(dates::date_of(&start)));
    form.location = event.location.clone().unwrap_or_default();
    form.description = event_notes(event, message);
    form
}

fn add_date(ctx: &Ctx, index: usize) {
    let Some(ui) = ctx.ui() else { return };
    let Some(form) = with(|s| Some(event_form(s.events.get(index)?, s.newest.as_ref()?))) else { return };
    ui.set_section(1);
    crate::calendar::open_new(&ui, form);
}

/// "Erinnern": the whole conversation goes away until then and comes back unread.
fn remind(ctx: &Ctx, index: usize) {
    let now = Local::now().naive_local();
    let found = with(|s| Some((s.thread.clone()?, reminder_at(s.events.get(index)?, now)?)));
    let Some((thread, at)) = found else { return };
    let Some(until) = at.and_local_timezone(Local).earliest().map(|t| t.timestamp()) else { return };
    let result = ctx.app.borrow_mut().mailbox.snooze(&[thread], until, &moment(at));
    ctx.finish(result, true);
}

// --- Codes, parcels, out-of-office ---

/// A digits-only code in groups of three for reading ("482 913").
fn group_code(code: &str) -> String {
    if code.len() < 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return code.to_string();
    }
    let mut out = String::new();
    for (i, c) in code.chars().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// A code's chip, `None` once it ran out. A link is only offered when its sender vouched for it.
fn code_chip(code: &VerificationCode, now: DateTime<Utc>) -> Option<CodeChip> {
    let expires = DateTime::parse_from_rfc3339(&code.expires_at).ok()?.with_timezone(&Utc);
    let seconds = (expires - now).num_seconds();
    if seconds <= 0 {
        return None;
    }
    let link = code.kind == "link";
    let opens = (code.source == "header" || code.autofill) && code.url.is_some();
    let host = code.url.as_deref().and_then(uwumail_core::links::target_host).unwrap_or_else(|| code.origin.clone());
    // The end of the host (its registrable domain) stays in sight.
    let host = match host.chars().count() {
        n if n > 40 => format!("…{}", host.chars().skip(n - 39).collect::<String>()),
        _ => host,
    };
    Some(CodeChip {
        shown: if link { "Anmeldelink".into() } else { group_code(code.code.as_deref().unwrap_or_default()).into() },
        code: if link { SharedString::new() } else { code.code.clone().unwrap_or_default().into() },
        origin: code.origin.clone().into(),
        // shortcut: counted when the reader shows the mail, not every second; a live count needs a timer.
        remaining: format!("noch {}:{:02}", seconds / 60, seconds % 60).into(),
        guessed: code.source == "heuristic" && !code.autofill,
        open: if opens {
            format!("Link öffnen – {host}{}", if code.foreign { " (andere Domain)" } else { "" }).into()
        } else {
            SharedString::new()
        },
    })
}

/// The parcel a mail of the conversation belongs to, as `shipmentOfMail`.
fn shipment_of<'a>(shipments: &'a [Shipment], message_ids: &[String]) -> Option<&'a Shipment> {
    shipments.iter().find(|s| !s.hidden && s.email_ids.iter().any(|id| message_ids.contains(id)))
}

fn shipment_label(status: &str) -> String {
    let status = match status {
        "ordered" => "Bestellt",
        "shipped" => "Versendet",
        "inTransit" => "Unterwegs",
        "outForDelivery" => "In Zustellung",
        "delivered" => "Zugestellt",
        "readyForPickup" => "Abholbereit",
        "deliveryFailed" => "Zustellung fehlgeschlagen",
        "returned" => "Zurück an Absender",
        "cancelled" => "Storniert",
        _ => "Unterwegs",
    };
    format!("Paket: {status}")
}

/// The banner's two lines while out-of-office replies answer now; empty when none does.
fn vacation_banner(all: &[AccountVacation], mailboxes: &[(String, String)], now: DateTime<Utc>) -> (String, String) {
    let at = |value: &Option<String>| {
        value.as_deref().and_then(|v| DateTime::parse_from_rfc3339(v).ok()).map(|t| t.with_timezone(&Utc))
    };
    let active: Vec<&AccountVacation> = all
        .iter()
        .filter(|entry| {
            entry.vacation.as_ref().is_some_and(|v| {
                v.enabled && at(&v.to).is_none_or(|to| to > now) && at(&v.from).is_none_or(|from| from <= now)
            })
        })
        .collect();
    let mailbox = |id: &str| mailboxes.iter().find(|(a, _)| a == id).map(|(_, e)| e.clone()).unwrap_or_default();
    match active.as_slice() {
        [] => Default::default(),
        [only] => {
            let to = only.vacation.as_ref().and_then(|v| at(&v.to));
            let detail = match to {
                // The reply answers until the start of the day after its last.
                Some(to) => {
                    let last = (to - chrono::Duration::milliseconds(1)).with_timezone(&Local).naive_local();
                    format!("{} bis {}", mailbox(&only.account_id), day_label(last, false, false))
                }
                None => mailbox(&only.account_id),
            };
            ("Abwesenheitsnotiz ist an".into(), detail)
        }
        many => (
            format!("{} Abwesenheitsnotizen sind an", many.len()),
            many.iter().map(|e| mailbox(&e.account_id)).collect::<Vec<_>>().join(", "),
        ),
    }
}

// --- Unsubscribe ---

fn sender_name(message: &Message) -> String {
    message.from.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| message.from.email.clone())
}

/// The first question: what will happen, and to which address a mail would go.
fn unsubscribe_question(message: &Message) -> Option<(String, String)> {
    let options = message.unsubscribe.as_ref()?;
    let by_mail = options.mailto.as_deref().and_then(unsubscribe_address);
    let mut body = vec![
        if options.one_click {
            "UwUMail bittet den Server des Absenders in einem Schritt, dich aus der Liste zu nehmen. Danach sollten keine Mails mehr von dort kommen."
        } else if by_mail.is_none() {
            "Der Absender hat dafür eine eigene Seite. UwUMail öffnet sie für dich, dort bestätigst du die Abmeldung."
        } else {
            "UwUMail meldet dich direkt beim Absender ab. Danach sollten keine Mails mehr von dort kommen."
        }
        .to_string(),
    ];
    match by_mail {
        Some(address) if options.one_click => {
            body.push(format!("Klappt das nicht direkt, geht eine Mail von dir an {address}."))
        }
        Some(address) => body.push(format!("Dafür geht eine Mail von dir an {address}.")),
        None if options.one_click && options.url.is_some() => {
            body.push("Klappt das so nicht, öffnet sich die Seite des Absenders.".into())
        }
        None => {}
    }
    Some((format!("Von {} abmelden?", sender_name(message)), body.join("\n\n")))
}

/// After a refused one click: why, and the other way if there is one (its button, or none).
fn refusal(reason: &str, fallback: Option<UnsubscribeFallback>, mailto: Option<&str>) -> (String, String) {
    let why = if reason.is_empty() {
        "Der Server des Absenders hat es nicht angenommen.".to_string()
    } else {
        format!("Der Server des Absenders hat es nicht angenommen: {reason}")
    };
    let address = mailto.and_then(unsubscribe_address);
    let (other, action) = match (fallback, address) {
        (Some(UnsubscribeFallback::Mail), Some(address)) => (
            format!("Du kannst dich stattdessen per Mail abmelden. Dafür geht eine Mail von dir an {address}."),
            "Mail senden",
        ),
        (Some(UnsubscribeFallback::Page), _) => {
            ("Du kannst dich stattdessen auf der Seite des Absenders abmelden.".to_string(), "Seite öffnen")
        }
        _ => ("Diese Mail bietet keinen anderen Weg. Versuch es später noch mal.".to_string(), ""),
    };
    (format!("{why}\n\n{other}"), action.to_string())
}

fn ask_unsubscribe(ctx: &Ctx) {
    let Some(ui) = ctx.ui() else { return };
    let Some((title, body)) = with(|s| s.newest.as_ref().and_then(unsubscribe_question)) else { return };
    with(|s| s.other_way = false);
    let data = ui.global::<ReaderExtras>();
    data.set_unsubscribe_title(title.into());
    data.set_unsubscribe_body(body.into());
    data.set_unsubscribe_action("Abmelden".into());
    data.set_unsubscribe_asking(true);
    data.set_unsubscribe_archive(true);
    data.set_dialog(1);
}

fn unsubscribe(ctx: &Ctx) {
    let Some(ui) = ctx.ui() else { return };
    let Some(message) = with(|s| s.newest.clone()) else { return };
    if ctx.app.borrow().online.is_none() {
        return ctx.show_toast("Abmelden geht nur mit einem Postfach auf einem Server.", "", true);
    }
    let one_click = !with(|s| s.other_way);
    // The switch holds for the other way too, as in the desktop app.
    let archive = ui.global::<ReaderExtras>().get_unsubscribe_archive();
    let name = sender_name(&message);
    let (id, from) = (message.id.clone(), message.from.email.clone());
    ctx.remote(
        move |engine| async move {
            let outcome = engine.unsubscribe(&id, one_click).await?;
            let mut archived = 0;
            if archive && !matches!(outcome, UnsubscribeOutcome::OneClickFailed { .. }) {
                let ids = engine.inbox_messages_from(&from)?;
                if !ids.is_empty() {
                    archived = engine.archive(&ids).await?.len();
                }
            }
            uwumail_core::Result::Ok((outcome, archived))
        },
        move |ctx, result: uwumail_core::Result<(UnsubscribeOutcome, usize)>| match result {
            Ok((UnsubscribeOutcome::OneClickFailed { reason, fallback }, _)) => {
                let Some(ui) = ctx.ui() else { return };
                let (body, action) =
                    refusal(&reason, fallback, message.unsubscribe.as_ref().and_then(|u| u.mailto.as_deref()));
                with(|s| s.other_way = true);
                let data = ui.global::<ReaderExtras>();
                data.set_unsubscribe_title("Das hat nicht geklappt".into());
                data.set_unsubscribe_body(body.into());
                data.set_unsubscribe_action(action.into());
                data.set_unsubscribe_asking(false);
                data.set_dialog(1);
            }
            Ok((outcome, archived)) => {
                if let UnsubscribeOutcome::OpenPage { url } = &outcome {
                    // The page comes from the mail like any link in it: the same question.
                    ctx.clicked_link(url);
                } else {
                    ctx.show_toast(&format!("Von {name} abgemeldet"), "", false);
                }
                if archived > 0 {
                    ctx.refresh(false);
                    let said =
                        if archived == 1 { "1 Mail archiviert".into() } else { format!("{archived} Mails archiviert") };
                    ctx.show_toast(&said, "", false);
                }
            }
            Err(err) => ctx.show_toast(&format!("Das Abmelden hat nicht geklappt. {}", err.message), "", true),
        },
    );
}

// --- Attachments ---

#[derive(Debug, PartialEq, Eq)]
enum Preview {
    Picture,
    Text,
    /// Opened by the system (PDF and everything Slint can't show).
    None,
}

fn preview_kind(mime: &str, filename: &str) -> Preview {
    let mime = mime.to_ascii_lowercase();
    let extension = filename.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match mime.as_str() {
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/bmp" => Preview::Picture,
        // HTML is no text to read here: it would only show its tags.
        "text/html" => Preview::None,
        m if m.starts_with("text/") || m == "application/json" => Preview::Text,
        _ if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp") => Preview::Picture,
        _ if matches!(extension.as_str(), "txt" | "csv" | "log" | "md" | "json") => Preview::Text,
        _ => Preview::None,
    }
}

/// The first megabyte of a text file, said so when there is more.
fn text_of(path: &std::path::Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_TEXT + 1).read_to_end(&mut bytes)?;
    let cut = bytes.len() as u64 > MAX_TEXT;
    bytes.truncate(MAX_TEXT as usize);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(if cut { format!("{text}\n\n… Das erste Megabyte wird angezeigt.") } else { text })
}

/// An attachment to open or save: app packages never open, files that can run programs ask
/// first, pictures and text open in the window, the rest goes to the system.
pub(crate) fn attachment(ctx: &Ctx, action: &str, id: &str, file: AttachmentFile) {
    let Some(ui) = ctx.ui() else { return };
    let data = ui.global::<ReaderExtras>();
    if action == "open" && is_app_package(&file.filename) {
        return ctx.show_toast(
            "App-Pakete aus Mails öffnet UwUMail nicht. Speichere die Datei in Downloads, wenn du sie erwartet hast und dem Absender vertraust.",
            "",
            true,
        );
    }
    if file.dangerous {
        data.set_danger_name(uwumail_core::attachments::clean_display_name(&file.filename).into());
        data.set_danger_save(action == "save");
        with(|s| s.pending = Some((action.to_string(), file)));
        data.set_dialog(2);
        return;
    }
    let kind = if action == "open" { preview_kind(&file.mime_type, &file.filename) } else { Preview::None };
    let shown = match kind {
        Preview::Picture => slint::Image::load_from_path(&file.path)
            .map(|picture| {
                data.set_preview_image(picture);
                data.set_preview_text(SharedString::new());
            })
            .is_ok(),
        Preview::Text => text_of(&file.path)
            .map(|text| {
                data.set_preview_image(slint::Image::default());
                data.set_preview_text(text.into());
            })
            .is_ok(),
        Preview::None => false,
    };
    if !shown {
        return ctx.deliver(action, &file);
    }
    data.set_preview_name(uwumail_core::attachments::clean_display_name(&file.filename).into());
    data.set_preview_is_image(kind == Preview::Picture);
    data.set_preview_can_read(kind == Preview::Picture && ctx.app.borrow().online.is_some());
    data.set_preview_read(SharedString::new());
    data.set_preview_reading(false);
    with(|s| s.preview = Some((id.to_string(), file)));
    data.set_dialog(3);
}

/// Reads the previewed picture's text (the UwUMail server's OCR), for copying.
fn read_picture(ctx: &Ctx) {
    let Some(ui) = ctx.ui() else { return };
    let Some((id, _)) = with(|s| s.preview.clone()) else { return };
    let Ok((message_id, _)) = uwumail_core::attachments::parse_id(&id) else { return };
    ui.global::<ReaderExtras>().set_preview_reading(true);
    ctx.remote(
        move |engine| async move { engine.image_text(&message_id, false).await },
        move |ctx, result| {
            let Some(ui) = ctx.ui() else { return };
            let data = ui.global::<ReaderExtras>();
            data.set_preview_reading(false);
            if with(|s| s.preview.as_ref().map(|(open, _)| open != &id)).unwrap_or(true) {
                return;
            }
            match result {
                Ok(found) if found.unavailable => {
                    ctx.show_toast("Text in Bildern kann dieses Postfach nicht lesen.", "", true)
                }
                Ok(found) => match picture_text(&found.images, &id) {
                    Some(text) => data.set_preview_read(text.into()),
                    None => ctx.show_toast("In diesem Bild steht kein Text.", "", false),
                },
                Err(err) => ctx.show_toast(&format!("Der Text ließ sich nicht lesen: {}", err.message), "", true),
            }
        },
    );
}

/// The text read in one attachment's picture.
fn picture_text(images: &[uwumail_core::model::ImageText], attachment_id: &str) -> Option<String> {
    let source = format!("blob:{attachment_id}");
    images.iter().find(|i| i.source == source).map(|i| i.text.trim().to_string()).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uwumail_core::mail_dates::EventSource;

    fn wall(text: &str) -> NaiveDateTime {
        dates::parse_wall(text).unwrap()
    }

    fn event(start: &str, end: &str, all_day: bool) -> DetectedEvent {
        DetectedEvent {
            key: format!("{start}|{end}"),
            from: 0,
            to: 0,
            text: String::new(),
            start: start.into(),
            end: end.into(),
            all_day,
            end_known: true,
            time_zone: None,
            confidence: 1.0,
            title: "Sommerfest".into(),
            location: Some("Garten".into()),
            quote: "Sommerfest am 18.12. um 19:30".into(),
            past: false,
            ambiguous: false,
            weekday_mismatch: false,
            source: EventSource::Text,
            description: None,
            url: None,
            refined: false,
            deadline: false,
        }
    }

    #[test]
    fn dates_read_like_the_desktop_app() {
        let now = wall("2026-12-14T10:00:00");
        assert_eq!(
            when_label(&event("2026-12-18T19:30:00", "2026-12-18T20:30:00", false), now),
            "Fr., 18. Dez., 19:30–20:30"
        );
        assert_eq!(when_label(&event("2026-10-06T00:00:00", "2026-10-10T00:00:00", true), now), "6.–9. Okt.");
        assert_eq!(when_label(&event("2026-12-18T00:00:00", "2026-12-19T00:00:00", true), now), "Fr., 18. Dez.");
        assert_eq!(
            when_label(&event("2027-01-30T00:00:00", "2027-02-03T00:00:00", true), now),
            "30. Jan. 2027 – 2. Feb. 2027"
        );
    }

    #[test]
    fn found_in_a_mail_and_offered_with_the_right_buttons() {
        let now = wall("2026-12-14T10:00:00");
        let mut message: Message = serde_json::from_value(serde_json::json!({
            "id": "m1", "threadId": "t1", "accountId": "a1", "folderId": "f1",
            "from": { "name": "Verein", "email": "verein@example.org" },
            "to": [], "cc": [], "replyTo": [], "subject": "Einladung zum Sommerfest",
            "date": "2026-12-10T09:00:00Z", "flags": { "seen": true, "flagged": false, "answered": false, "draft": false }, "snippet": "", "hasRemoteContent": false,
            "attachments": [], "bodyText": "Hallo zusammen,\n\nunser Sommerfest ist am Freitag, 18.12.2026 um 19:30 Uhr im Garten.\n\nBitte meldet euch bis zum 16.12.2026 an.",
        }))
        .unwrap();
        let events = upcoming(found_dates(&message), now);
        assert!(events.iter().any(|e| e.start.starts_with("2026-12-18T19:30")), "{events:?}");
        let (items, summary) = date_items(&events, now);
        assert_eq!(items.len(), events.len());
        if events.len() > 1 {
            assert!(summary.ends_with("erkannt"), "{summary}");
        }
        let form = event_form(&events[0], &message);
        assert!(form.description.contains("Aus der Mail „Einladung zum Sommerfest“ von Verein <verein@example.org>"));
        // Nothing to look for in a mail without text.
        message.body_text = None;
        assert!(found_dates(&message).is_empty());
    }

    #[test]
    fn a_deadline_reminds_a_day_before_at_eight() {
        let mut due = event("2026-12-18T00:00:00", "2026-12-19T00:00:00", true);
        due.deadline = true;
        assert_eq!(reminder_at(&due, wall("2026-12-14T10:00:00")), Some(wall("2026-12-17T08:00:00")));
        // A day before is past: the day itself.
        assert_eq!(reminder_at(&due, wall("2026-12-17T09:00:00")), Some(wall("2026-12-18T08:00:00")));
        assert_eq!(reminder_at(&due, wall("2026-12-18T09:00:00")), None);
        let (items, _) = date_items(&[due], wall("2026-12-14T10:00:00"));
        assert_eq!(items[0].when, "Frist Fr., 18. Dez.");
        assert!(items[0].remind);
        assert_eq!(
            items[0].remind_hint,
            "Mail bis Do., 17. Dez., 08:00 zurückstellen, dann kommt sie ungelesen wieder"
        );
        let mut odd = event("2026-10-12T00:00:00", "2026-10-13T00:00:00", true);
        odd.ambiguous = true;
        assert_eq!(swapped(&odd).as_deref(), Some("Oder 10. Dezember 2026?"));
    }

    #[test]
    fn codes_parcels_and_replies() {
        assert_eq!(group_code("482913"), "482 913");
        assert_eq!(group_code("AB12"), "AB12");
        let now = Utc::now();
        let code = VerificationCode {
            id: "m1".into(),
            account_id: "a1".into(),
            email_id: "m1".into(),
            thread_id: "t1".into(),
            kind: "otp",
            code: Some("482913".into()),
            url: None,
            origin: "platform.example".into(),
            sender: "Platform".into(),
            purpose: String::new(),
            source: "heuristic",
            autofill: false,
            foreign: false,
            expires_at: (now + chrono::Duration::seconds(125)).to_rfc3339(),
        };
        let chip = code_chip(&code, now).unwrap();
        assert_eq!((chip.shown.as_str(), chip.code.as_str()), ("482 913", "482913"));
        assert!(chip.guessed && chip.open.is_empty());
        assert_eq!(chip.remaining, "noch 2:05");
        assert!(code_chip(&code, now + chrono::Duration::seconds(200)).is_none());

        let shipments = vec![
            Shipment { id: "s0".into(), hidden: true, email_ids: vec!["m1".into()], ..Default::default() },
            Shipment {
                id: "s1".into(),
                status: "outForDelivery".into(),
                email_ids: vec!["m1".into()],
                ..Default::default()
            },
        ];
        let found = shipment_of(&shipments, &["m1".into()]).unwrap();
        assert_eq!(found.id, "s1");
        assert_eq!(shipment_label(&found.status), "Paket: In Zustellung");

        let reply = |to: Option<&str>| AccountVacation {
            account_id: "a1".into(),
            support: uwumail_core::engine::VacationSupport::Jmap,
            vacation: Some(uwumail_core::vacation::Vacation {
                enabled: true,
                from: None,
                to: to.map(str::to_string),
                subject: None,
                text: "Bin weg".into(),
                external: None,
            }),
            error: None,
        };
        let mailboxes = [("a1".to_string(), "mini@example.com".to_string())];
        assert_eq!(vacation_banner(&[reply(None)], &mailboxes, now).1, "mini@example.com");
        assert_eq!(vacation_banner(&[reply(Some("2000-01-01T00:00:00Z"))], &mailboxes, now), Default::default());
    }

    #[test]
    fn the_unsubscribe_question_says_what_will_happen() {
        let message: Message = serde_json::from_value(serde_json::json!({
            "id": "m1", "threadId": "t1", "accountId": "a1", "folderId": "f1",
            "from": { "name": "Shop", "email": "news@shop.example" },
            "to": [], "cc": [], "replyTo": [], "subject": "Angebote", "date": "2026-12-10T09:00:00Z",
            "flags": { "seen": true, "flagged": false, "answered": false, "draft": false }, "snippet": "", "hasRemoteContent": false, "attachments": [],
            "unsubscribe": { "oneClick": true, "url": "https://shop.example/u", "mailto": "mailto:leave@shop.example" },
        }))
        .unwrap();
        let (title, body) = unsubscribe_question(&message).unwrap();
        assert_eq!(title, "Von Shop abmelden?");
        assert!(body.contains("in einem Schritt"));
        assert!(body.ends_with("Klappt das nicht direkt, geht eine Mail von dir an leave@shop.example."));
        let (body, action) =
            refusal("shop.example: 500", Some(UnsubscribeFallback::Mail), Some("mailto:leave@shop.example"));
        assert!(body.starts_with("Der Server des Absenders hat es nicht angenommen: shop.example: 500"));
        assert_eq!(action, "Mail senden");
        assert_eq!(refusal("", None, None).1, "");
    }

    #[test]
    fn what_opens_in_the_window() {
        assert_eq!(preview_kind("image/png", "a.png"), Preview::Picture);
        assert_eq!(preview_kind("application/octet-stream", "Foto.JPG"), Preview::Picture);
        assert_eq!(preview_kind("text/plain", "notes.txt"), Preview::Text);
        assert_eq!(preview_kind("text/html", "page.html"), Preview::None);
        assert_eq!(preview_kind("application/pdf", "Rechnung.pdf"), Preview::None);
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.txt");
        std::fs::write(&big, "a".repeat(MAX_TEXT as usize + 10)).unwrap();
        assert!(text_of(&big).unwrap().ends_with("Das erste Megabyte wird angezeigt."));
        let images = [uwumail_core::model::ImageText {
            source: "blob:m1:1".into(),
            text: " Sale ends Sunday ".into(),
            width: 1,
            height: 1,
        }];
        assert_eq!(picture_text(&images, "m1:1").as_deref(), Some("Sale ends Sunday"));
        assert_eq!(picture_text(&images, "m1:2"), None);
    }
}
