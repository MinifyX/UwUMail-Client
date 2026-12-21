//! Texts of new-mail notifications. Sender names and subjects are written by whoever sent the
//! mail, and a notification shows them outside the app, where nothing isolates them: direction
//! marks could turn them around, invisible characters hide a part, line breaks push text out of
//! view (webmail security review, push notifications; W-21 in the reader).

/// The longest sender name a notification shows.
pub const MAX_NAME: usize = 80;
/// The longest line of text (subject or snippet) a notification shows.
pub const MAX_LINE: usize = 200;

fn is_noncharacter(c: char) -> bool {
    let c = c as u32;
    (0xFDD0..=0xFDEF).contains(&c) || c & 0xFFFE == 0xFFFE
}

/// `text` on one line, without direction marks, invisible spaces and control characters, and cut
/// to `max` characters (with "…" when cut). The zero-width joiner stays: emoji need it.
pub fn notification_text(text: &str, max: usize) -> String {
    let mut plain = String::with_capacity(text.len().min(max * 4));
    let mut space = false;
    for c in text.chars() {
        // Noncharacters (U+FFFE, U+FFFF, …) aren't allowed in XML, so a Windows toast with one
        // wouldn't load.
        if is_hidden(c) || is_noncharacter(c) {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            space = !plain.is_empty();
            continue;
        }
        if space {
            plain.push(' ');
            space = false;
        }
        plain.push(c);
    }
    if plain.chars().count() <= max {
        return plain;
    }
    let mut cut: String = plain.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// Direction marks, isolates and invisible spaces.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'
            | '\u{200C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// A sender as a notification names it: the name, else the address.
pub fn notification_sender(name: Option<&str>, email: &str) -> String {
    let name = notification_text(name.unwrap_or_default(), MAX_NAME);
    if name.is_empty() { notification_text(email, MAX_NAME) } else { name }
}

/// How new-mail notifications read on the desktop and on iOS (Android keeps its own copy in
/// Kotlin, which also runs while no window is open). Set by the page from its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyPrefs {
    /// Sender and subject, or only that new mail came (the webmail's "Show sender and subject").
    pub show_content: bool,
    /// The title without content, in the page's language: "New mail".
    pub new_mail: String,
    /// The text without content: "Open UwUMail to read it."
    pub hidden: String,
    /// The title for two or more mails, `{n}` standing for how many: "{n} new mails".
    pub many: String,
    /// Accounts (by id) whose mail doesn't notify.
    pub muted: Vec<String>,
    /// When no mail notifies.
    pub quiet: Option<QuietHours>,
    /// The title of a mail with a sign-in code, `{sender}` standing for who sent it:
    /// "Sign-in code from {sender}".
    pub code_title: String,
    /// The title of a mail with a sign-in link: "Sign-in link from {sender}".
    pub link_title: String,
    /// The button that copies the code: "Copy code".
    pub copy_code: String,
    /// Whether the lock screen shows the code itself (off: only where it is from).
    pub code_on_lock_screen: bool,
    /// Whether parcels notify when they come today, were delivered or wait to be picked up.
    pub shipments: bool,
    /// Their titles: "Your parcel comes today", "Parcel delivered", "Parcel ready for pickup".
    pub out_for_delivery: String,
    pub delivered: String,
    pub ready_for_pickup: String,
    /// Whether new news items notify (on unless switched off), and the titles for that: with the
    /// source's name (`{n}`, `{title}`) and without (`{n}`).
    pub news: bool,
    pub news_title: String,
    pub news_count: String,
    /// The title of an AI assistant's approval request: "An AI assistant asks for your approval".
    pub approval_title: String,
    /// Its text without content: "Open UwUMail to see what it wants to do."
    pub approval_hidden: String,
    /// Its buttons where the system has them: "Look" and "Reject".
    pub approval_look: String,
    pub approval_reject: String,
    /// The title of a Space task's reminder: "Reminder".
    pub reminder_title: String,
    /// The evening review of Space: its title, and its text with `{done}` and `{left}`.
    pub review_title: String,
    pub review_body: String,
    /// December's offer of a year review: its title, and its text with `{year}`.
    pub year_review_title: String,
    pub year_review_body: String,
}

/// The longest list of muted accounts the prefs keep.
pub const MAX_MUTED: usize = 256;
/// The longest account id the muted list keeps.
pub const MAX_MUTED_ID: usize = 128;

/// Times of the week without notifications: from `from` to `to` (minutes after midnight, local
/// time) on the listed days. A span past midnight belongs to the day it starts on; `from == to`
/// means the whole day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuietHours {
    pub from: u16,
    pub to: u16,
    /// Bit `d` set: day `d` (0 = Sunday) is quiet.
    pub days: u8,
}

impl QuietHours {
    /// From the settings' form: "HH:MM" times and days 0–6 (0 = Sunday). `None` for anything else.
    pub fn parse(from: &str, to: &str, days: &[u64]) -> Option<Self> {
        let mut mask = 0u8;
        for &day in days {
            if day > 6 {
                return None;
            }
            mask |= 1 << day;
        }
        Some(Self { from: parse_time(from)?, to: parse_time(to)?, days: mask })
    }

    /// From the settings' JSON, `{"from":"HH:MM","to":"HH:MM","days":[0-6]}`; `None` for anything
    /// else (other fields, like `enabled`, are the caller's).
    pub fn from_value(value: &serde_json::Value) -> Option<Self> {
        let days: Option<Vec<u64>> = value.get("days")?.as_array()?.iter().map(serde_json::Value::as_u64).collect();
        Self::parse(value.get("from")?.as_str()?, value.get("to")?.as_str()?, &days?)
    }

    /// The settings' JSON form.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::json!({ "from": Self::time(self.from), "to": Self::time(self.to), "days": self.day_list() })
    }

    /// "HH:MM" of `minutes` after midnight.
    pub fn time(minutes: u16) -> String {
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }

    /// The listed days, 0 = Sunday.
    pub fn day_list(&self) -> Vec<u8> {
        (0..7).filter(|day| self.days & (1 << day) != 0).collect()
    }

    /// Whether `minute` (after midnight) of `weekday` (0 = Sunday) is quiet.
    pub fn contains(&self, weekday: u8, minute: u16) -> bool {
        let listed = |day: u8| self.days & (1 << (day % 7)) != 0;
        let yesterday = (weekday + 6) % 7;
        match self.from.cmp(&self.to) {
            std::cmp::Ordering::Equal => listed(weekday),
            std::cmp::Ordering::Less => listed(weekday) && self.from <= minute && minute < self.to,
            std::cmp::Ordering::Greater => {
                (listed(weekday) && minute >= self.from) || (listed(yesterday) && minute < self.to)
            }
        }
    }
}

fn parse_time(text: &str) -> Option<u16> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.len() != 2 || minutes.len() != 2 || !text.bytes().all(|b| b.is_ascii_digit() || b == b':') {
        return None;
    }
    let (hours, minutes) = (hours.parse::<u16>().ok()?, minutes.parse::<u16>().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        Self {
            show_content: true,
            new_mail: "New mail".into(),
            hidden: "Open UwUMail to read it.".into(),
            many: "{n} new mails".into(),
            muted: Vec::new(),
            quiet: None,
            code_title: "Sign-in code from {sender}".into(),
            link_title: "Sign-in link from {sender}".into(),
            copy_code: "Copy code".into(),
            code_on_lock_screen: false,
            shipments: true,
            out_for_delivery: "Your parcel comes today".into(),
            delivered: "Parcel delivered".into(),
            ready_for_pickup: "Parcel ready for pickup".into(),
            news: true,
            news_title: "{n} new articles in {title}".into(),
            news_count: "{n} new articles".into(),
            approval_title: "An AI assistant asks for your approval".into(),
            approval_hidden: "Open UwUMail to see what it wants to do.".into(),
            approval_look: "Look".into(),
            approval_reject: "Reject".into(),
            reminder_title: "Reminder".into(),
            review_title: "What did you get done today?".into(),
            review_body: "{done} done, {left} left".into(),
            year_review_title: "Your year in review?".into(),
            year_review_body: "Space can sum up {year} for you.".into(),
        }
    }
}

impl NotifyPrefs {
    /// Takes the page's texts as plain, short lines; an empty one keeps the default, and so does a
    /// title for many mails that doesn't say how many.
    pub fn new(show_content: bool, new_mail: &str, hidden: &str, many: &str) -> Self {
        let fallback = Self::default();
        let line = |text: &str, fallback: String| {
            let plain = notification_text(text, MAX_LINE);
            if plain.is_empty() { fallback } else { plain }
        };
        let many = Some(line(many, fallback.many.clone())).filter(|many| many.contains("{n}")).unwrap_or(fallback.many);
        Self {
            show_content,
            new_mail: line(new_mail, fallback.new_mail),
            hidden: line(hidden, fallback.hidden),
            many,
            ..fallback
        }
    }

    /// The same texts with muted accounts and quiet hours.
    pub fn with_filter(mut self, muted: Vec<String>, quiet: Option<QuietHours>) -> Self {
        let mut muted = muted;
        // Ids are short; the cap keeps the kept file (notification-prefs.json) well under its limit.
        muted.retain(|id| !id.is_empty() && id.len() <= MAX_MUTED_ID);
        muted.sort();
        muted.dedup();
        muted.truncate(MAX_MUTED);
        self.muted = muted;
        self.quiet = quiet;
        self
    }

    /// The same prefs with the texts for mails with a sign-in code (an empty one or a title without
    /// `{sender}` keeps the default) and whether the lock screen shows the code.
    pub fn with_codes(mut self, code_title: &str, link_title: &str, copy_code: &str, on_lock_screen: bool) -> Self {
        let fallback = Self::default();
        let title = |text: &str, fallback: String| {
            Some(notification_text(text, MAX_LINE)).filter(|title| title.contains("{sender}")).unwrap_or(fallback)
        };
        self.code_title = title(code_title, fallback.code_title);
        self.link_title = title(link_title, fallback.link_title);
        let copy = notification_text(copy_code, MAX_NAME);
        self.copy_code = if copy.is_empty() { fallback.copy_code } else { copy };
        self.code_on_lock_screen = on_lock_screen;
        self
    }

    /// The same prefs with whether parcels notify and the titles for that (an empty one keeps the
    /// default).
    pub fn with_shipments(mut self, on: bool, out_for_delivery: &str, delivered: &str, ready_for_pickup: &str) -> Self {
        let fallback = Self::default();
        let line = |text: &str, fallback: String| {
            let plain = notification_text(text, MAX_LINE);
            if plain.is_empty() { fallback } else { plain }
        };
        self.shipments = on;
        self.out_for_delivery = line(out_for_delivery, fallback.out_for_delivery);
        self.delivered = line(delivered, fallback.delivered);
        self.ready_for_pickup = line(ready_for_pickup, fallback.ready_for_pickup);
        self
    }

    /// The same prefs with whether news notifies and its titles (one without `{n}`, or a titled
    /// one without `{title}`, keeps the default).
    pub fn with_news(mut self, on: bool, title: &str, count: &str) -> Self {
        let fallback = Self::default();
        let line = |text: &str, needs: &[&str], fallback: String| {
            Some(notification_text(text, MAX_LINE)).filter(|t| needs.iter().all(|n| t.contains(n))).unwrap_or(fallback)
        };
        self.news = on;
        self.news_title = line(title, &["{n}", "{title}"], fallback.news_title);
        self.news_count = line(count, &["{n}"], fallback.news_count);
        self
    }

    /// The same prefs with the title of Space reminders (an empty one keeps the default).
    pub fn with_reminders(mut self, title: &str) -> Self {
        let plain = notification_text(title, MAX_LINE);
        self.reminder_title = if plain.is_empty() { Self::default().reminder_title } else { plain };
        self
    }

    /// The same prefs with the texts of the evening review (an empty title, or a text without
    /// `{done}` and `{left}`, keeps the default).
    pub fn with_review(mut self, title: &str, body: &str) -> Self {
        let fallback = Self::default();
        let title = notification_text(title, MAX_LINE);
        self.review_title = if title.is_empty() { fallback.review_title } else { title };
        self.review_body = Some(notification_text(body, MAX_LINE))
            .filter(|text| text.contains("{done}") && text.contains("{left}"))
            .unwrap_or(fallback.review_body);
        self
    }

    /// The same prefs with the texts of December's year review offer (an empty title, or a text
    /// without `{year}`, keeps the default).
    pub fn with_year_review(mut self, title: &str, body: &str) -> Self {
        let fallback = Self::default();
        let title = notification_text(title, MAX_LINE);
        self.year_review_title = if title.is_empty() { fallback.year_review_title } else { title };
        self.year_review_body = Some(notification_text(body, MAX_LINE))
            .filter(|text| text.contains("{year}"))
            .unwrap_or(fallback.year_review_body);
        self
    }

    /// The same prefs with the texts of approval requests of AI assistants (an empty one keeps the
    /// default).
    pub fn with_approvals(mut self, title: &str, hidden: &str, look: &str, reject: &str) -> Self {
        let fallback = Self::default();
        let line = |text: &str, max: usize, fallback: String| {
            let plain = notification_text(text, max);
            if plain.is_empty() { fallback } else { plain }
        };
        self.approval_title = line(title, MAX_LINE, fallback.approval_title);
        self.approval_hidden = line(hidden, MAX_LINE, fallback.approval_hidden);
        self.approval_look = line(look, MAX_NAME, fallback.approval_look);
        self.approval_reject = line(reject, MAX_NAME, fallback.approval_reject);
        self
    }

    /// Whether it is quiet now (quiet hours), whatever the account.
    pub fn quiet_now(&self) -> bool {
        self.quiet.is_some() && !self.rings_now("")
    }

    /// Whether new mail of `account_id` notifies at `minute` (after midnight) of `weekday`
    /// (0 = Sunday).
    pub fn rings(&self, account_id: &str, weekday: u8, minute: u16) -> bool {
        !self.muted.iter().any(|id| id == account_id)
            && !self.quiet.is_some_and(|quiet| quiet.contains(weekday, minute))
    }

    /// Whether new mail of `account_id` notifies now, in local time.
    pub fn rings_now(&self, account_id: &str) -> bool {
        use chrono::{Datelike, Timelike};
        let now = chrono::Local::now();
        let weekday = now.weekday().num_days_from_sunday() as u8;
        let minute = (now.hour() * 60 + now.minute()) as u16;
        self.rings(account_id, weekday, minute)
    }
}

/// One new mail as a notification needs it.
pub struct NotifiedMail<'a> {
    pub name: Option<&'a str>,
    pub email: &'a str,
    pub subject: &'a str,
    pub snippet: &'a str,
}

/// A mail as a notification names it: who sent it and what about, both plain and short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailLine {
    pub sender: String,
    pub text: String,
}

impl MailLine {
    pub fn new(mail: &NotifiedMail<'_>) -> Self {
        let text = if mail.subject.trim().is_empty() { mail.snippet } else { mail.subject };
        Self { sender: notification_sender(mail.name, mail.email), text: notification_text(text, MAX_LINE) }
    }
}

/// How many mails a notification about several names, newest first; the rest it only counts.
pub const SHOWN_MAILS: usize = 2;

/// `mails` (oldest first) as a notification about them alone: how many, and the newest lines.
pub fn lines(mails: &[NotifiedMail<'_>]) -> (usize, Vec<MailLine>) {
    (mails.len(), mails.iter().rev().take(SHOWN_MAILS).map(MailLine::new).collect())
}

/// The mails notified since UwUMail was last looked at, per account. The desktop shows them as one
/// notification per account that every new mail replaces, so mail that came while the computer
/// was locked doesn't come back as a pile of notifications at once.
#[derive(Debug, Default)]
pub struct Unseen {
    accounts: std::collections::HashMap<String, (usize, Vec<MailLine>)>,
}

impl Unseen {
    /// Counts `mails` (oldest first) in for `account`: how many are unseen now, newest lines first.
    pub fn add(&mut self, account: &str, mails: &[NotifiedMail<'_>]) -> (usize, Vec<MailLine>) {
        let (count, newest) = self.accounts.entry(account.to_string()).or_default();
        *count += mails.len();
        let (_, mut added) = lines(mails);
        added.append(newest);
        added.truncate(SHOWN_MAILS);
        *newest = added;
        (*count, newest.clone())
    }

    /// UwUMail was looked at: the next mail starts a new notification.
    pub fn clear(&mut self) {
        self.accounts.clear();
    }
}

/// Title and text of the notification for `count` new mails, of which `newest` names the newest
/// (see [`SHOWN_MAILS`]); `None` for none. Several mails take one line each in the text.
pub fn mail_notification(prefs: &NotifyPrefs, count: usize, newest: &[MailLine]) -> Option<(String, String)> {
    match (count, newest) {
        (0, _) | (_, []) => None,
        (1, _) if !prefs.show_content => Some((prefs.new_mail.clone(), prefs.hidden.clone())),
        (1, [one, ..]) => Some((one.sender.clone(), one.text.clone())),
        _ => {
            let title = prefs.many.replace("{n}", &count.to_string());
            if !prefs.show_content {
                return Some((title, prefs.hidden.clone()));
            }
            let mut body: Vec<String> =
                newest.iter().take(SHOWN_MAILS).map(|mail| format!("{}: {}", mail.sender, mail.text)).collect();
            let rest = count.saturating_sub(body.len());
            if rest > 0
                && let Some(last) = body.last_mut()
            {
                last.push_str(&format!(" · +{rest}"));
            }
            Some((title, body.join("\n")))
        }
    }
}

/// Title and text of the notification for a parcel's new status; `None` when parcels or the
/// account keep quiet. The name comes from mail, so it is made plain and short.
pub fn shipment_notification(
    prefs: &NotifyPrefs,
    notice: &crate::shipments::ShipmentNotice,
) -> Option<(String, String)> {
    if !prefs.shipments || !prefs.rings_now(&notice.account_id) {
        return None;
    }
    let title = match notice.status.as_str() {
        "outForDelivery" => &prefs.out_for_delivery,
        "delivered" => &prefs.delivered,
        "readyForPickup" => &prefs.ready_for_pickup,
        _ => return None,
    };
    let body = if prefs.show_content { notification_text(&notice.name, MAX_LINE) } else { prefs.hidden.clone() };
    Some((title.clone(), body))
}

/// The notification of new news items, as title and text; `None` when news or the account keep
/// quiet. The source's name is the person's or the feed's, so it is made plain and short, and
/// only shown with "Show sender and subject".
pub fn news_notification(prefs: &NotifyPrefs, notice: &crate::jmap_news::NewsNotice) -> Option<(String, String)> {
    if !prefs.news || !prefs.rings_now(&notice.account_id) {
        return None;
    }
    let count = notice.count.to_string();
    let title = match notice.title.as_deref().map(|title| notification_text(title, MAX_NAME)) {
        Some(name) if prefs.show_content && !name.is_empty() => {
            // `{title}` last, so a name that says "{n}" stays a name.
            prefs.news_title.replace("{n}", &count).replace("{title}", &name)
        }
        _ => prefs.news_count.replace("{n}", &count),
    };
    Some((title, String::new()))
}

/// The notification of a Space task's reminder, as title and text. It always rings: the person set
/// the time themselves, so neither a muted mailbox nor quiet hours keep it silent. The task's
/// title only shows with "Show sender and subject".
pub fn reminder_notification(prefs: &NotifyPrefs, reminder: &crate::jmap_space::SpaceReminder) -> (String, String) {
    let body = match &reminder.title {
        Some(title) if prefs.show_content => notification_text(title, MAX_LINE),
        _ => prefs.hidden.clone(),
    };
    (prefs.reminder_title.clone(), body)
}

/// The notification of the evening review, as title and text; `None` in quiet hours. A muted
/// mailbox doesn't silence it: the person switched it on and set its time themselves.
pub fn review_notification(prefs: &NotifyPrefs, review: &crate::jmap_space::SpaceReview) -> Option<(String, String)> {
    if prefs.quiet_now() {
        return None;
    }
    let body =
        prefs.review_body.replace("{done}", &review.done_count.to_string()).replace("{left}", &review.left.to_string());
    Some((prefs.review_title.clone(), body))
}

/// The notification of December's year review offer, as title and text; `None` in quiet hours. It
/// comes once a year and the person can switch it off (`space.review.december`), so a muted mailbox
/// doesn't silence it either.
pub fn year_review_notification(
    prefs: &NotifyPrefs,
    review: &crate::jmap_space::SpaceYearReview,
) -> Option<(String, String)> {
    if prefs.quiet_now() {
        return None;
    }
    Some((prefs.year_review_title.clone(), prefs.year_review_body.replace("{year}", &review.year.to_string())))
}

/// The notification of an AI assistant's approval request, as title and text; `None` in quiet
/// hours. Muting a mailbox silences its mail, not what its assistant waits for. The summary is
/// the server's sentence ("Claude wants to send a mail to …"), plain and on one line; without
/// "Show sender and subject" only that something waits.
pub fn approval_notification(
    prefs: &NotifyPrefs,
    notice: &crate::jmap_mcp::ApprovalNotice,
) -> Option<(String, String)> {
    if prefs.quiet_now() {
        return None;
    }
    let summary = notification_text(&notice.summary, MAX_LINE);
    let body = if prefs.show_content && !summary.is_empty() { summary } else { prefs.approval_hidden.clone() };
    Some((prefs.approval_title.clone(), body))
}

/// What a mail is for when it carries a sign-in code: a one-time code to type, or a link to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationKind {
    Otp,
    Link,
}

/// The sign-in code of a new mail as the server found it (JMAP `Email/verification`). The app only
/// hands it on; finding codes in mail text is the server's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    pub kind: VerificationKind,
    /// The code itself (one-time codes only).
    pub code: Option<String>,
    /// Where the code is for, e.g. `bank.example`.
    pub origin: String,
    /// When the code stops working (Unix seconds); `None` when the mail doesn't say.
    pub expires_at: Option<i64>,
}

/// The longest code a notification shows and copies.
pub const MAX_CODE: usize = 16;

/// A button on a notification. The ids are what the platform hands back when it is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyAction {
    /// Copies the code to the clipboard, without opening the app.
    CopyCode,
    /// Opens the mail.
    OpenMail,
    /// Android: marks the mail read.
    MarkRead,
    /// Android: archives the mail.
    Archive,
}

impl NotifyAction {
    pub fn id(self) -> &'static str {
        match self {
            Self::CopyCode => "copy-code",
            Self::OpenMail => "open",
            Self::MarkRead => "read",
            Self::Archive => "archive",
        }
    }
}

/// Where a notification shows: the buttons differ per platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyPlatform {
    Desktop,
    Ios,
    Android,
}

/// The notification of a mail with a sign-in code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeNotification {
    pub title: String,
    /// The code and where it is for: "482 913 · bank.example".
    pub body: String,
    /// What the lock screen shows: the body, or only where the code is for.
    pub locked_body: String,
    /// What "Copy code" puts on the clipboard: the code without the space.
    pub copy: Option<String>,
    pub actions: Vec<NotifyAction>,
}

/// A code as a notification may carry it: letters, digits and dashes only, at most [`MAX_CODE`].
fn plain_code(code: &str) -> Option<String> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let fits =
        (4..=MAX_CODE).contains(&code.chars().count()) && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    fits.then_some(code)
}

/// The code grouped for reading: a space after every three characters of a digits-only code.
fn grouped_code(code: &str) -> String {
    if !code.chars().all(|c| c.is_ascii_digit()) || code.len() < 6 {
        return code.to_string();
    }
    let chunks: Vec<&str> = code.as_bytes().chunks(3).map(|chunk| std::str::from_utf8(chunk).unwrap_or("")).collect();
    chunks.join("\u{2002}")
}

/// The notification of one new mail from `sender` (see [`notification_sender`]) with the sign-in
/// code `verification`, at `now` (Unix seconds). `None` where the mail notifies as usual: content
/// hidden, the code already expired, or nothing usable in it.
pub fn code_notification(
    prefs: &NotifyPrefs,
    sender: &str,
    verification: &Verification,
    platform: NotifyPlatform,
    now: i64,
) -> Option<CodeNotification> {
    if !prefs.show_content || verification.expires_at.is_some_and(|at| at <= now) {
        return None;
    }
    let origin = notification_text(&verification.origin, MAX_NAME);
    let sender = notification_text(sender, MAX_NAME);
    if origin.is_empty() {
        return None;
    }
    let sender = if sender.is_empty() { origin.clone() } else { sender };
    let (title, body, copy) = match verification.kind {
        VerificationKind::Otp => {
            let code = plain_code(verification.code.as_deref()?)?;
            let title = prefs.code_title.replace("{sender}", &sender);
            (title, format!("{} · {origin}", grouped_code(&code)), Some(code))
        }
        VerificationKind::Link => (prefs.link_title.replace("{sender}", &sender), origin.clone(), None),
    };
    let locked_body = if prefs.code_on_lock_screen { body.clone() } else { origin };
    let mut actions = Vec::new();
    if copy.is_some() {
        actions.push(NotifyAction::CopyCode);
    }
    match platform {
        NotifyPlatform::Desktop => actions.push(NotifyAction::OpenMail),
        NotifyPlatform::Ios => {}
        NotifyPlatform::Android => actions.extend([NotifyAction::MarkRead, NotifyAction::Archive]),
    }
    Some(CodeNotification { title, body, locked_body, copy, actions })
}

/// Escapes `&`, `<`, `>`, `"` and `'` for notification servers that read the text as markup.
/// Freedesktop servers with `body-markup` / `body-hyperlinks` (GNOME, KDE, dunst, mako, …) would
/// otherwise turn a stranger's subject into formatting or a clickable link that skips the app's
/// link check (security review 0.10 NT-1). Use it on Linux only: Windows and macOS show text
/// literally and would show `&amp;`.
pub fn markup_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_escaped_for_notification_servers() {
        assert_eq!(
            markup_escape("Tom & Jerry <a href=\"https://phish.invalid\">Rechnung</a> it's"),
            "Tom &amp; Jerry &lt;a href=&quot;https://phish.invalid&quot;&gt;Rechnung&lt;/a&gt; it&#39;s"
        );
        assert_eq!(markup_escape("&amp;"), "&amp;amp;", "already escaped text stays literal");
        assert_eq!(markup_escape("Grüße 👩\u{200D}💻"), "Grüße 👩\u{200D}💻");
    }

    #[test]
    fn keeps_names_plain_and_short() {
        assert_eq!(notification_text("  Mini\u{202E}knab  ", MAX_NAME), "Miniknab");
        assert_eq!(notification_text("Bank\u{200B}\u{2066}Support\u{2069}", MAX_NAME), "BankSupport");
        assert_eq!(notification_text("Line one\r\n\tline two\u{2028}three", MAX_LINE), "Line one line two three");
        assert_eq!(notification_text("a\u{0}b", MAX_NAME), "a b");
        // Emoji keep their joiner.
        assert_eq!(notification_text("👩\u{200D}💻 Leni", MAX_NAME), "👩\u{200D}💻 Leni");
        let long = "ä".repeat(MAX_NAME + 5);
        let cut = notification_text(&long, MAX_NAME);
        assert_eq!(cut.chars().count(), MAX_NAME);
        assert!(cut.ends_with('…'));
        assert_eq!(notification_text("\u{202E}\u{200B}", MAX_NAME), "");
    }

    #[test]
    fn approval_requests_ring_with_the_servers_sentence() {
        let notice = crate::jmap_mcp::ApprovalNotice {
            account_id: "a1".into(),
            approval_id: "q17".into(),
            kind: "send".into(),
            summary: "Claude wants to send a mail to sam@example.net:\n Re: Invoice\u{202E}".into(),
        };
        let prefs = NotifyPrefs::default().with_approvals("KI wartet auf dich", "", " Ansehen ", "Ablehnen");
        assert_eq!(prefs.approval_look, "Ansehen");
        assert_eq!(prefs.approval_hidden, NotifyPrefs::default().approval_hidden, "empty keeps the default");
        let (title, body) = approval_notification(&prefs, &notice).unwrap();
        assert_eq!(title, "KI wartet auf dich");
        assert_eq!(body, "Claude wants to send a mail to sam@example.net: Re: Invoice");
        // A muted mailbox still hears its assistant; content stays hidden when asked.
        let muted = NotifyPrefs::new(false, "", "", "").with_filter(vec!["a1".into()], None);
        assert_eq!(approval_notification(&muted, &notice).unwrap().1, muted.approval_hidden);
        // Quiet all day, every day.
        let quiet =
            NotifyPrefs::default().with_filter(Vec::new(), QuietHours::parse("00:00", "00:00", &[0, 1, 2, 3, 4, 5, 6]));
        assert!(approval_notification(&quiet, &notice).is_none());
    }

    #[test]
    fn names_the_sender_by_address_without_a_name() {
        assert_eq!(notification_sender(Some("Leni"), "leni@example.org"), "Leni");
        assert_eq!(notification_sender(Some(" \u{202E} "), "leni@example.org"), "leni@example.org");
        assert_eq!(notification_sender(None, "leni@example.org"), "leni@example.org");
    }

    #[test]
    fn hides_sender_and_subject_when_asked() {
        let mail = NotifiedMail { name: Some("Leni"), email: "leni@example.org", subject: "Hi", snippet: "" };
        let shown = NotifyPrefs::default();
        let (count, newest) = lines(std::slice::from_ref(&mail));
        assert_eq!(mail_notification(&shown, 0, &[]), None);
        assert_eq!(mail_notification(&shown, count, &newest), Some(("Leni".into(), "Hi".into())));
        let hidden = NotifyPrefs::new(false, "Neue Mail", "Öffne UwUMail,\num sie zu lesen.", "{n} neue Mails");
        assert_eq!(
            mail_notification(&hidden, count, &newest),
            Some(("Neue Mail".into(), "Öffne UwUMail, um sie zu lesen.".into()))
        );
        assert_eq!(
            mail_notification(&hidden, 3, &newest),
            Some(("3 neue Mails".into(), "Öffne UwUMail, um sie zu lesen.".into()))
        );
        // Empty texts from the page keep the defaults, and so does a title that doesn't count.
        assert_eq!(
            NotifyPrefs::new(false, " ", "\u{202E}", "Viele Mails"),
            NotifyPrefs { show_content: false, ..NotifyPrefs::default() }
        );
    }

    #[test]
    fn drops_what_xml_doesnt_allow() {
        assert_eq!(notification_text("Re\u{FFFE}chnung\u{FFFF} \u{FDD0}da", 80), "Rechnung da");
    }

    #[test]
    fn an_empty_subject_falls_back_to_the_snippet() {
        let mail = NotifiedMail { name: None, email: "tom@example.org", subject: " ", snippet: "Hallo du" };
        assert_eq!(MailLine::new(&mail), MailLine { sender: "tom@example.org".into(), text: "Hallo du".into() });
    }

    #[test]
    fn mails_until_uwumail_is_looked_at_become_one_notification() {
        let prefs = NotifyPrefs::new(true, "Neue Mail", "Öffne UwUMail.", "{n} neue Mails");
        let mail = |name, subject| NotifiedMail { name: Some(name), email: "x@example.org", subject, snippet: "" };
        let mut unseen = Unseen::default();

        let (count, newest) = unseen.add("a", &[mail("Leni", "Hallo")]);
        assert_eq!(mail_notification(&prefs, count, &newest), Some(("Leni".into(), "Hallo".into())));

        let (count, newest) = unseen.add("a", &[mail("Tom", "Rechnung")]);
        assert_eq!(
            mail_notification(&prefs, count, &newest),
            Some(("2 neue Mails".into(), "Tom: Rechnung\nLeni: Hallo".into()))
        );

        // Several at once, oldest first: the newest two are named, the rest counted.
        let (count, newest) = unseen.add("a", &[mail("Kim", "Termin"), mail("Jo", "Fotos")]);
        assert_eq!(
            mail_notification(&prefs, count, &newest),
            Some(("4 neue Mails".into(), "Jo: Fotos\nKim: Termin · +2".into()))
        );

        // Every account on its own.
        assert_eq!(unseen.add("b", &[mail("Ana", "Hi")]).0, 1);

        unseen.clear();
        let (count, newest) = unseen.add("a", &[mail("Leni", "Noch was")]);
        assert_eq!(mail_notification(&prefs, count, &newest), Some(("Leni".into(), "Noch was".into())));
    }

    #[test]
    fn quiet_hours_parse_only_the_settings_form() {
        let quiet = QuietHours::parse("22:00", "07:30", &[0, 6]).unwrap();
        assert_eq!((quiet.from, quiet.to, quiet.day_list()), (22 * 60, 7 * 60 + 30, vec![0, 6]));
        assert_eq!(QuietHours::time(quiet.to), "07:30");
        for (from, to) in [("24:00", "07:00"), ("7:00", "08:00"), ("07:60", "08:00"), ("+1:00", "08:00"), ("", "08:00")]
        {
            assert!(QuietHours::parse(from, to, &[1]).is_none(), "{from}");
        }
        assert!(QuietHours::parse("07:00", "08:00", &[7]).is_none());
        assert_eq!(QuietHours::from_value(&quiet.to_value()), Some(quiet));
        assert!(QuietHours::from_value(&serde_json::json!({"from": "22:00", "to": "07:00", "days": [-1]})).is_none());
    }

    #[test]
    fn quiet_hours_within_a_day() {
        let quiet = QuietHours::parse("12:00", "13:00", &[1]).unwrap();
        assert!(quiet.contains(1, 12 * 60));
        assert!(quiet.contains(1, 12 * 60 + 59));
        assert!(!quiet.contains(1, 13 * 60));
        assert!(!quiet.contains(1, 11 * 60 + 59));
        assert!(!quiet.contains(2, 12 * 60 + 30));
    }

    #[test]
    fn quiet_hours_past_midnight_belong_to_the_day_they_start() {
        // Friday night until Saturday morning.
        let quiet = QuietHours::parse("22:00", "07:00", &[5]).unwrap();
        assert!(quiet.contains(5, 23 * 60));
        assert!(quiet.contains(6, 6 * 60 + 59));
        assert!(!quiet.contains(6, 7 * 60));
        assert!(!quiet.contains(5, 6 * 60));
        assert!(!quiet.contains(6, 23 * 60));
        // Saturday night runs into Sunday (day 0).
        let quiet = QuietHours::parse("22:00", "07:00", &[6]).unwrap();
        assert!(quiet.contains(0, 60));
        // The same start and end mean the whole day.
        let quiet = QuietHours::parse("00:00", "00:00", &[3]).unwrap();
        assert!(quiet.contains(3, 0) && quiet.contains(3, 24 * 60 - 1) && !quiet.contains(4, 0));
    }

    #[test]
    fn muted_accounts_and_quiet_hours_keep_mail_silent() {
        let quiet = QuietHours::parse("22:00", "07:00", &[0, 1, 2, 3, 4, 5, 6]);
        let prefs = NotifyPrefs::default().with_filter(vec!["b".into(), "a".into(), "a".into(), String::new()], quiet);
        assert_eq!(prefs.muted, ["a", "b"]);
        assert!(!prefs.rings("a", 1, 12 * 60));
        assert!(prefs.rings("c", 1, 12 * 60));
        assert!(!prefs.rings("c", 1, 23 * 60));
        assert!(NotifyPrefs::default().rings("a", 1, 23 * 60));
    }

    #[test]
    fn muted_list_stays_small() {
        let ids = (0..MAX_MUTED * 2).map(|i| format!("{i:0>width$}", width = MAX_MUTED_ID + 1)).collect();
        assert!(NotifyPrefs::default().with_filter(ids, None).muted.is_empty(), "overlong ids are dropped");
        let ids = (0..MAX_MUTED * 2).map(|i| format!("{i:0>width$}", width = MAX_MUTED_ID)).collect();
        let prefs = NotifyPrefs::default().with_filter(ids, None);
        assert_eq!(prefs.muted.len(), MAX_MUTED);
        // The whole list fits the file the desktop app keeps (64 KiB).
        assert!(serde_json::to_vec(&prefs.muted).unwrap().len() < 48 * 1024);
    }

    fn otp(code: &str) -> Verification {
        Verification {
            kind: VerificationKind::Otp,
            code: Some(code.into()),
            origin: "bank.example".into(),
            expires_at: Some(1_000),
        }
    }

    #[test]
    fn a_code_mail_names_the_code_and_where_it_is_for() {
        let prefs = NotifyPrefs::default().with_codes(
            "Anmeldecode von {sender}",
            "Anmeldelink von {sender}",
            "Code kopieren",
            false,
        );
        let note = code_notification(&prefs, "Bank Beispiel", &otp("482913"), NotifyPlatform::Desktop, 900).unwrap();
        assert_eq!(note.title, "Anmeldecode von Bank Beispiel");
        assert_eq!(note.body, "482\u{2002}913 · bank.example");
        assert_eq!(note.copy.as_deref(), Some("482913"));
        assert_eq!(note.actions, [NotifyAction::CopyCode, NotifyAction::OpenMail]);
        assert_eq!(prefs.copy_code, "Code kopieren");
        // The lock screen keeps the code to itself unless asked.
        assert_eq!(note.locked_body, "bank.example");
        let shown = prefs.clone().with_codes("", "", "", true);
        assert_eq!(shown.code_title, NotifyPrefs::default().code_title, "an empty title keeps the default");
        let note = code_notification(&shown, "Bank", &otp("482913"), NotifyPlatform::Ios, 900).unwrap();
        assert_eq!(note.locked_body, note.body);
        assert_eq!(note.actions, [NotifyAction::CopyCode]);
    }

    #[test]
    fn android_can_also_mark_read_and_archive() {
        let prefs = NotifyPrefs::default();
        let note = code_notification(&prefs, "Bank", &otp("A7-K2Q"), NotifyPlatform::Android, 0).unwrap();
        assert_eq!(note.body, "A7-K2Q · bank.example", "only digit codes are grouped");
        let ids: Vec<_> = note.actions.iter().map(|action| action.id()).collect();
        assert_eq!(ids, ["copy-code", "read", "archive"]);
    }

    #[test]
    fn links_have_nothing_to_copy() {
        let link = Verification {
            kind: VerificationKind::Link,
            code: None,
            origin: "forum.example.net".into(),
            expires_at: None,
        };
        let note = code_notification(&NotifyPrefs::default(), "Forum", &link, NotifyPlatform::Desktop, 0).unwrap();
        assert_eq!(note.title, "Sign-in link from Forum");
        assert_eq!(note.copy, None);
        assert_eq!(note.actions, [NotifyAction::OpenMail]);
    }

    #[test]
    fn odd_or_expired_codes_notify_as_usual() {
        let prefs = NotifyPrefs::default();
        let at = |code: &str, now| code_notification(&prefs, "Bank", &otp(code), NotifyPlatform::Desktop, now);
        assert!(at("482913", 1_000).is_none(), "expired");
        assert!(at("12", 0).is_none(), "too short");
        assert!(at(&"1".repeat(MAX_CODE + 1), 0).is_none(), "too long");
        assert!(at("48<b>2", 0).is_none(), "markup");
        assert!(at("48\u{202E}291", 0).is_none(), "direction marks");
        let hidden = NotifyPrefs::new(false, "", "", "");
        assert!(code_notification(&hidden, "Bank", &otp("482913"), NotifyPlatform::Desktop, 0).is_none());
        let titles = NotifyPrefs::default().with_codes("Code!", "Link!", "Copy", false);
        assert_eq!(
            titles.code_title,
            NotifyPrefs::default().code_title,
            "a title without {{sender}} keeps the default"
        );
    }

    #[test]
    fn parcels_notify_with_their_status_unless_switched_off() {
        let news = crate::jmap_news::NewsNotice {
            account_id: "a1".into(),
            source_id: Some("ns1".into()),
            collection_id: None,
            title: Some("Katzen {n}".into()),
            count: 3,
            item_ids: vec!["ni1".into()],
        };
        let prefs = NotifyPrefs::default().with_news(true, "{n} neue Artikel in {title}", "{n} neue Artikel");
        assert_eq!(news_notification(&prefs, &news).unwrap().0, "3 neue Artikel in Katzen {n}");
        let hidden = NotifyPrefs::new(false, "", "", "").with_news(true, "{n} in {title}", "{n} neu");
        assert_eq!(news_notification(&hidden, &news).unwrap().0, "3 neu");
        let untitled = crate::jmap_news::NewsNotice { title: None, ..news.clone() };
        assert_eq!(news_notification(&NotifyPrefs::default(), &untitled).unwrap().0, "3 new articles");
        assert_eq!(
            NotifyPrefs::default().with_news(true, "no count", "").news_title,
            NotifyPrefs::default().news_title
        );
        assert_eq!(news_notification(&prefs.clone().with_news(false, "", ""), &news), None);
        let muted = prefs.clone().with_filter(vec!["a1".into()], None);
        assert_eq!(news_notification(&muted, &news), None);
        let reminder = crate::jmap_space::SpaceReminder {
            account_id: "a1".into(),
            task_id: "st4".into(),
            title: Some("Zahnarzt anrufen".into()),
        };
        let prefs = NotifyPrefs::default().with_reminders("Erinnerung");
        assert_eq!(reminder_notification(&prefs, &reminder), ("Erinnerung".into(), "Zahnarzt anrufen".into()));
        let hidden = NotifyPrefs::new(false, "", "Öffne UwUMail", "").with_reminders("");
        assert_eq!(reminder_notification(&hidden, &reminder), ("Reminder".into(), "Öffne UwUMail".into()));
        let review = crate::jmap_space::SpaceReview {
            account_id: "a1".into(),
            date: "2026-12-21".into(),
            done: vec!["Steuer".into()],
            done_count: 3,
            left: 1,
        };
        let prefs = NotifyPrefs::default().with_review("Geschafft?", "{done} erledigt, {left} offen");
        assert_eq!(review_notification(&prefs, &review), Some(("Geschafft?".into(), "3 erledigt, 1 offen".into())));
        let broken = NotifyPrefs::default().with_review("", "kein Platzhalter");
        assert_eq!(review_notification(&broken, &review).unwrap().1, "3 done, 1 left");
        let year = crate::jmap_space::SpaceYearReview { account_id: "a1".into(), year: 2026 };
        let prefs = NotifyPrefs::default().with_year_review("Dein Jahr im Rückblick?", "Dein {year} zusammenfassen");
        let shown = Some(("Dein Jahr im Rückblick?".into(), "Dein 2026 zusammenfassen".into()));
        assert_eq!(year_review_notification(&prefs, &year), shown);
        let broken = NotifyPrefs::default().with_year_review("", "ohne Jahr");
        assert_eq!(year_review_notification(&broken, &year).unwrap().1, "Space can sum up 2026 for you.");

        let notice = crate::shipments::ShipmentNotice {
            account_id: "a1".into(),
            shipment_id: "s1".into(),
            status: "delivered".into(),
            name: "Schuhe\u{202e}\nneu".into(),
        };
        let prefs = NotifyPrefs::default().with_shipments(true, "", "Paket zugestellt", "");
        assert_eq!(shipment_notification(&prefs, &notice), Some(("Paket zugestellt".into(), "Schuhe neu".into())));
        let hidden = NotifyPrefs::new(false, "", "Öffne UwUMail.", "").with_shipments(true, "", "", "");
        assert_eq!(shipment_notification(&hidden, &notice).unwrap().1, "Öffne UwUMail.");
        let off = prefs.clone().with_shipments(false, "", "", "");
        assert_eq!(shipment_notification(&off, &notice), None);
        let muted = prefs.with_filter(vec!["a1".into()], None);
        assert_eq!(shipment_notification(&muted, &notice), None);
    }
}
