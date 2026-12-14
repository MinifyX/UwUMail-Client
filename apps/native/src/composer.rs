//! The composer: fills `Compose` (ui/composer.slint) and the editor (editor.rs), and turns what
//! they hold into an `OutgoingMessage` for the core. Everything that decides something (who a reply
//! goes to, the quote, where a signature goes, recipients typed as text, the "send later" times)
//! is `uwumail_core::compose`; this module only moves values between it and the window.
//!
//! The draft saves itself two seconds after the last change, on Ctrl+S and when the composer
//! closes. Saving, sending and scheduling go to the engine (engine.rs, through outbox.rs) when the
//! app has one, else to the demo store (demo.rs).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Local, TimeZone};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::compose::{self, LaterPreset, Mode, QuoteTexts, SignatureUse};
use uwumail_core::model::{Address, Message, OutgoingMessage, Signature};

use crate::editor::{Editor, Event};
use crate::engine::Online;
use crate::outbox::{Job, Kind, Lane};
use crate::{AppWindow, Compose, MenuEntry, State, demo};

const AUTOSAVE: Duration = Duration::from_secs(2);

thread_local! {
    /// The window's composer, for results that come back from the engine's runtime.
    static CURRENT: RefCell<Weak<Inner>> = const { RefCell::new(Weak::new()) };
}

#[derive(Clone)]
pub struct Composer(Rc<Inner>);

struct Inner {
    ui: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    editor: RefCell<Option<Editor>>,
    open: RefCell<Open>,
    autosave: slint::Timer,
    /// Where drafts and mail go; the demo store when `None`.
    online: Option<Arc<Online>>,
    /// Counts the drafts opened, so results of a closed one are not shown on the next.
    drafts: Cell<u64>,
}

/// The draft being written.
#[derive(Default)]
struct Open {
    mode: Option<Mode>,
    /// Per entry of `Compose.senders`: the account id and its address.
    senders: Vec<(String, String)>,
    /// The signatures of the chosen sender, in the order of `Compose.signatures` (after "none").
    signatures: Vec<Signature>,
    /// Unix milliseconds per entry of `Compose.later`.
    later: Vec<i64>,
    html: String,
    in_reply_to: Option<String>,
    /// The draft's key in the demo store (with the engine, its lane keeps it).
    draft_key: Option<String>,
    /// What was saved last, so an unchanged draft is not saved again.
    saved: Option<String>,
    /// The account it was last saved in.
    saved_in: Option<String>,
    /// Which draft this is (see `Inner::drafts`); 0 when none is open.
    number: u64,
    /// The engine's steps for this draft, in order.
    lane: Option<Lane>,
}

impl Composer {
    pub fn new(ui: &AppWindow, state: Rc<RefCell<State>>, online: Option<Arc<Online>>) -> Self {
        let composer = Composer(Rc::new(Inner {
            ui: ui.as_weak(),
            state,
            editor: RefCell::new(None),
            open: RefCell::new(Open::default()),
            autosave: slint::Timer::default(),
            online,
            drafts: Cell::new(0),
        }));
        let weak = Rc::downgrade(&composer.0);
        CURRENT.with(|current| *current.borrow_mut() = weak.clone());
        // The editor's events, and its web view, only once the window and a composer exist.
        let on_event = {
            let weak = weak.clone();
            move |event| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).event(event);
                }
            }
        };
        *composer.0.editor.borrow_mut() = Some(Editor::new(ui, on_event));

        let compose = ui.global::<Compose>();
        let with = |f: fn(&Composer)| {
            let weak = weak.clone();
            move || {
                if let Some(inner) = weak.upgrade() {
                    f(&Composer(inner));
                }
            }
        };
        compose.on_send(with(Composer::send));
        compose.on_save(with(|c| c.save(true)));
        compose.on_close(with(Composer::close));
        compose.on_discard(with(Composer::discard));
        compose.on_choose_later(with(Composer::choose_later));
        compose.on_changed(with(Composer::changed));
        compose.on_focus_editor(with(|c| c.editor().focus()));
        compose.on_format({
            let weak = weak.clone();
            move |command| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).editor().format(&command);
                }
            }
        });
        compose.on_sender_picked({
            let weak = weak.clone();
            move |index| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).sender_picked(index as usize);
                }
            }
        });
        compose.on_signature_picked({
            let weak = weak.clone();
            move |index| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).signature_picked(index as usize);
                }
            }
        });
        compose.on_send_later({
            let weak = weak.clone();
            move |index| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).send_later(index as usize);
                }
            }
        });
        ui.on_compose({
            let weak = weak.clone();
            move |mode| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).start(mode);
                }
            }
        });
        composer
    }

    fn ui(&self) -> AppWindow {
        self.0.ui.unwrap()
    }

    /// The account the draft is sent from.
    fn account(&self) -> Option<String> {
        let index = self.ui().global::<Compose>().get_sender() as usize;
        self.0.open.borrow().senders.get(index).map(|(id, _)| id.clone())
    }

    fn editor(&self) -> Editor {
        self.0.editor.borrow().clone().expect("made in new()")
    }

    /// Opens the composer: 0 a new mail, 1 reply, 2 reply all, 3 forward of the open mail.
    fn start(&self, mode: i32) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        if compose.get_open() {
            // One draft at a time: the open one stays (and is saved) before another starts.
            self.save(false);
        }
        let mode = match mode {
            1 => Mode::Reply,
            2 => Mode::ReplyAll,
            3 => Mode::Forward,
            _ => Mode::New,
        };
        let state = self.0.state.borrow();
        let accounts = state.store.accounts().unwrap_or_default();
        let source = if mode == Mode::New { None } else { open_message(&ui, &state) };
        if mode != Mode::New && source.is_none() {
            return;
        }
        // From the account of the mail answered, else of the open folder, else the first.
        let folder_account = state.folders.get(ui.get_current_folder() as usize).cloned().flatten().map(|(a, _)| a);
        let account = source
            .as_ref()
            .map(|m| m.account_id.clone())
            .or(folder_account)
            .unwrap_or_else(|| accounts.first().map(|a| a.id.clone()).unwrap_or_default());
        let senders: Vec<(String, String)> = accounts.iter().map(|a| (a.id.clone(), a.email.clone())).collect();
        let sender = senders.iter().position(|(id, _)| *id == account).unwrap_or(0);
        let mine: Vec<String> = accounts.iter().map(|a| a.email.clone()).collect();
        let draft = match &source {
            Some(message) => compose::answer(mode, message, &mine, &full_date(&message.date), &QuoteTexts::GERMAN),
            None => compose::Draft::default(),
        };
        let signatures = state.store.signatures().unwrap_or_default();
        drop(state);

        let email = senders.get(sender).map(|(_, e)| e.clone()).unwrap_or_default();
        let own: Vec<Signature> = compose::signatures_for(&signatures, &email).into_iter().cloned().collect();
        let kind = if mode == Mode::New { SignatureUse::New } else { SignatureUse::Reply };
        let chosen = compose::default_signature(&own, &email, kind);
        let clean = chosen.map(|s| (s.id.clone(), compose::clean_signature_html(&s.html)));
        let html = compose::signed(&draft.html, mode, clean.as_ref().map(|(id, html)| (id.as_str(), html.as_str())));

        compose.set_heading(
            match mode {
                Mode::New => "Neue Nachricht",
                Mode::Reply => "Antworten",
                Mode::ReplyAll => "Allen antworten",
                Mode::Forward => "Weiterleiten",
            }
            .into(),
        );
        compose.set_senders(entries(accounts.iter().map(|a| {
            compose::format_address(&Address { name: Some(a.display_name.clone()), email: a.email.clone() })
        })));
        compose.set_sender(sender as i32);
        compose.set_to(compose::format_recipients(&draft.to).into());
        compose.set_cc(compose::format_recipients(&draft.cc).into());
        compose.set_bcc(SharedString::default());
        compose.set_copies(!draft.cc.is_empty());
        compose.set_subject(draft.subject.clone().into());
        compose.set_signature(chosen.and_then(|c| own.iter().position(|s| s.id == c.id)).map_or(0, |i| i as i32 + 1));
        compose.set_signatures(signature_entries(&own));
        clear_errors(&compose);
        compose.set_status(SharedString::default());
        compose.set_busy(false);
        compose.set_choosing_later(false);

        *self.0.open.borrow_mut() = Open {
            mode: Some(mode),
            senders,
            signatures: own,
            later: Vec::new(),
            html: html.clone(),
            in_reply_to: draft.in_reply_to,
            draft_key: None,
            saved: None,
            saved_in: None,
            number: self.0.drafts.get() + 1,
            lane: self.0.online.as_ref().map(Lane::open),
        };
        self.0.drafts.set(self.0.drafts.get() + 1);
        let editor = self.editor();
        editor.open(&ui, &html);
        compose.set_open(true);
        // The first thing to fill in: the recipient of a new mail, the text of an answer.
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                ui.invoke_focus_composer(0);
            }
        });
        if mode != Mode::New && !draft.to.is_empty() {
            editor.focus();
        }
    }

    fn event(&self, event: Event) {
        if !self.ui().global::<Compose>().get_open() {
            return;
        }
        match event {
            Event::Html(html) => {
                self.0.open.borrow_mut().html = html;
                self.changed();
            }
            Event::Send => self.send(),
            Event::Save => self.save(true),
            Event::Close => self.close(),
            Event::Tab { back } => {
                self.editor().leave();
                self.ui().invoke_focus_composer(if back { 2 } else { 1 });
            }
        }
    }

    /// Something changed: the draft saves itself once the typing stops.
    fn changed(&self) {
        let weak = Rc::downgrade(&self.0);
        self.0.autosave.start(slint::TimerMode::SingleShot, AUTOSAVE, move || {
            if let Some(inner) = weak.upgrade() {
                Composer(inner).save(false);
            }
        });
    }

    fn sender_picked(&self, index: usize) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        let email = self.0.open.borrow().senders.get(index).map(|(_, e)| e.clone()).unwrap_or_default();
        let all = self.0.state.borrow().store.signatures().unwrap_or_default();
        let own: Vec<Signature> = compose::signatures_for(&all, &email).into_iter().cloned().collect();
        let mode = self.0.open.borrow().mode.unwrap_or(Mode::New);
        let kind = if mode == Mode::New { SignatureUse::New } else { SignatureUse::Reply };
        let chosen = compose::default_signature(&own, &email, kind).map(|s| s.id.clone());
        let position = chosen.as_ref().and_then(|id| own.iter().position(|s| s.id == *id));
        compose.set_signatures(signature_entries(&own));
        compose.set_signature(position.map_or(0, |i| i as i32 + 1));
        self.0.open.borrow_mut().signatures = own;
        self.signature_picked(position.map_or(0, |i| i + 1));
        self.changed();
    }

    /// 0 removes the signature, n puts the sender's n-th one in its place.
    fn signature_picked(&self, index: usize) {
        let open = self.0.open.borrow();
        let before_quote = open.mode.is_some_and(|m| m != Mode::New);
        match index.checked_sub(1).and_then(|i| open.signatures.get(i)) {
            Some(signature) => {
                let clean = compose::clean_signature_html(&signature.html);
                self.editor().signature(Some((&signature.id, &clean)), before_quote);
            }
            None => self.editor().signature(None, before_quote),
        }
    }

    /// The fields and the editor as a message; with `strict`, recipients that are no address are
    /// shown as errors and nothing comes back.
    fn message(&self, strict: bool) -> Option<OutgoingMessage> {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        let parse = |text: SharedString, set: &dyn Fn(SharedString)| match compose::parse_recipients(&text) {
            Ok(list) => {
                set(SharedString::default());
                Some(list)
            }
            Err(bad) => {
                if strict {
                    set(format!("„{bad}“ ist keine E-Mail-Adresse.").into());
                }
                None
            }
        };
        let to = parse(compose.get_to(), &|e| compose.set_to_error(e));
        let cc = parse(compose.get_cc(), &|e| compose.set_cc_error(e));
        let bcc = parse(compose.get_bcc(), &|e| compose.set_bcc_error(e));
        let (Some(to), Some(cc), Some(bcc)) = (to, cc, bcc) else {
            if !strict {
                return None;
            }
            if !compose.get_cc_error().is_empty() || !compose.get_bcc_error().is_empty() {
                compose.set_copies(true);
            }
            return None;
        };
        let account = self.account()?;
        let open = self.0.open.borrow();
        let mut message = compose::outgoing(&account, to, cc, bcc, &compose.get_subject(), &open.html);
        message.in_reply_to = open.in_reply_to.clone();
        Some(message)
    }

    /// Saves the draft if it holds something and changed since the last save. `asked`: the person
    /// pressed Ctrl+S (then the result is said, also when nothing had to be saved).
    fn save(&self, asked: bool) {
        self.0.autosave.stop();
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        // While it goes out, the draft stays as it was.
        if !compose.get_open() || compose.get_busy() {
            return;
        }
        let Some(message) = self.message(asked) else { return };
        if compose::is_empty(&message) {
            return;
        }
        let snapshot = serde_json::to_string(&message).unwrap_or_default();
        if self.0.open.borrow().saved.as_deref() == Some(snapshot.as_str()) {
            if asked {
                compose.set_status(saved_at().into());
            }
            return;
        }
        // Written from another account now: its copy in the one before goes.
        let before = self.0.open.borrow_mut().saved_in.replace(message.account_id.clone());
        if let Some(account_id) = before.filter(|a| *a != message.account_id) {
            self.submit(Job::Delete { account_id }, None);
        }
        self.submit(Job::Save(message), Some(snapshot));
    }

    fn send(&self) {
        let Some(message) = self.ready_to_go() else { return };
        self.going("Wird gesendet …");
        self.submit(Job::Send(message), None);
    }

    fn send_later(&self, index: usize) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        let Some(at) = self.0.open.borrow().later.get(index).copied() else { return };
        compose.set_choosing_later(false);
        let Some(message) = self.ready_to_go() else { return };
        self.going("Wird eingeplant …");
        self.submit(Job::Later(message, at), None);
    }

    /// The message, if it has somebody to go to and isn't on its way already.
    fn ready_to_go(&self) -> Option<OutgoingMessage> {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        if compose.get_busy() {
            return None;
        }
        let message = self.message(true)?;
        if message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty() {
            compose.set_to_error("Wem soll die Mail gehen? Trag mindestens eine Adresse ein.".into());
            ui.invoke_focus_composer(0);
            return None;
        }
        Some(message)
    }

    fn going(&self, status: &str) {
        self.0.autosave.stop();
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        compose.set_busy(true);
        compose.set_status(status.into());
    }

    /// Closes the composer and keeps the draft (an empty one is not kept).
    fn close(&self) {
        if self.ui().global::<Compose>().get_busy() {
            return;
        }
        self.save(false);
        let empty = self.message(false).is_none_or(|m| compose::is_empty(&m));
        let saved_in = self.0.open.borrow().saved_in.clone();
        if let (true, Some(account_id)) = (empty, saved_in) {
            self.submit(Job::Delete { account_id }, None);
        }
        self.finish();
    }

    /// Throws the draft away, also its saved copy.
    fn discard(&self) {
        if self.ui().global::<Compose>().get_busy() {
            return;
        }
        let saved_in = self.0.open.borrow().saved_in.clone();
        if let Some(account_id) = saved_in {
            self.submit(Job::Delete { account_id }, None);
        }
        self.finish();
    }

    /// Hands a step to the engine (its result comes later) or does it in the demo store.
    fn submit(&self, job: Job, snapshot: Option<String>) {
        let open = self.0.open.borrow();
        let number = open.number;
        if let Some(lane) = &open.lane {
            lane.push(
                job,
                Box::new(move |kind, result| {
                    let inner = CURRENT.with(|current| current.borrow().upgrade());
                    if let Some(inner) = inner {
                        Composer(inner).done(number, kind, snapshot, result);
                    }
                }),
            );
            return;
        }
        drop(open);
        let kind = job.kind();
        let result = self.in_demo_store(job).map_err(|e| e.to_string());
        self.done(number, kind, snapshot, result);
    }

    fn in_demo_store(&self, job: Job) -> uwumail_core::Result<()> {
        let state = self.0.state.borrow();
        let key = self.0.open.borrow().draft_key.clone();
        let key = match job {
            Job::Save(mut message) => {
                message.draft_key = key;
                Some(demo::save_draft(&state.store, &message)?.draft_key)
            }
            Job::Delete { account_id } => {
                if let Some(key) = key {
                    demo::delete_draft(&state.store, &account_id, &key)?;
                }
                None
            }
            Job::Send(mut message) => {
                message.draft_key = key;
                demo::send(&state.store, &message)?;
                None
            }
            Job::Later(mut message, at) => {
                message.draft_key = key;
                demo::send_later(&state.store, &message, at)?;
                None
            }
        };
        self.0.open.borrow_mut().draft_key = key;
        Ok(())
    }

    /// A step is done. `number`: the draft it was for; a closed one's results are dropped.
    fn done(&self, number: u64, kind: Kind, snapshot: Option<String>, result: Result<(), String>) {
        if number == 0 || number != self.0.open.borrow().number {
            if let Err(err) = result {
                crate::body::log(&format!("composer: {kind:?} of a closed draft failed: {err}"));
            }
            return;
        }
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        match (kind, result) {
            (Kind::Save, Ok(())) => {
                self.0.open.borrow_mut().saved = snapshot;
                compose.set_status(saved_at().into());
            }
            (Kind::Save, Err(err)) => compose.set_status(format!("Entwurf nicht gespeichert: {err}").into()),
            (Kind::Delete, Ok(())) => {}
            (Kind::Delete, Err(err)) => crate::body::log(&format!("composer: draft not removed: {err}")),
            (Kind::Send | Kind::Later, Ok(())) => {
                compose.set_busy(false);
                self.finish();
            }
            (Kind::Send, Err(err)) => {
                compose.set_busy(false);
                compose.set_status(format!("Nicht gesendet: {err}").into());
            }
            (Kind::Later, Err(err)) => {
                compose.set_busy(false);
                compose.set_status(format!("Nicht eingeplant: {err}").into());
            }
        }
    }

    fn finish(&self) {
        self.0.autosave.stop();
        let ui = self.ui();
        ui.global::<Compose>().set_open(false);
        self.editor().leave();
        *self.0.open.borrow_mut() = Open::default();
        // Drafts and Sent may have changed under the open folder.
        let folder = ui.get_current_folder() as usize;
        crate::show_folder(&ui, &mut self.0.state.borrow_mut(), folder);
        ui.invoke_focus_messages();
    }

    /// Shows the quick times of "send later" (as of now) in place of the editor, or hides them.
    fn choose_later(&self) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        if compose.get_choosing_later() {
            compose.set_choosing_later(false);
            return;
        }
        self.later_times();
        compose.set_choosing_later(true);
    }

    fn later_times(&self) {
        let now = Local::now();
        let presets = compose::later_presets(now.naive_local());
        let (labels, times): (Vec<String>, Vec<i64>) = presets
            .into_iter()
            .filter_map(|(preset, at)| {
                let local = Local.from_local_datetime(&at).earliest()?;
                Some((later_label(preset, &local), local.timestamp_millis()))
            })
            .unzip();
        self.0.open.borrow_mut().later = times;
        self.ui().global::<Compose>().set_later(entries(labels.into_iter()));
    }
}

/// The mail open in the reader: the newest of its thread, as the reader shows it.
fn open_message(ui: &AppWindow, state: &State) -> Option<Message> {
    let id = state.threads.get(usize::try_from(ui.get_current_thread()).ok()?)?;
    state.store.get_thread(id, false).ok()?.messages.pop()
}

fn entries(labels: impl Iterator<Item = String>) -> ModelRc<MenuEntry> {
    ModelRc::new(VecModel::from(
        labels.map(|label| MenuEntry { label: label.into(), ..Default::default() }).collect::<Vec<_>>(),
    ))
}

fn signature_entries(signatures: &[Signature]) -> ModelRc<MenuEntry> {
    entries(std::iter::once("Keine Signatur".to_string()).chain(signatures.iter().map(|s| s.name.clone())))
}

fn clear_errors(compose: &Compose<'_>) {
    compose.set_to_error(SharedString::default());
    compose.set_cc_error(SharedString::default());
    compose.set_bcc_error(SharedString::default());
}

fn saved_at() -> String {
    format!("Entwurf gespeichert um {}", Local::now().format("%H:%M"))
}

/// `2026-12-03T09:15:00Z` in the device's time: `03.12.2026, 10:15`.
fn full_date(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|date| date.with_timezone(&Local).format("%d.%m.%Y, %H:%M").to_string())
        .unwrap_or_else(|_| iso.to_string())
}

const WEEKDAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];

fn later_label(preset: LaterPreset, at: &chrono::DateTime<Local>) -> String {
    let time = at.format("%-H:%M Uhr");
    match preset {
        LaterPreset::LaterToday => format!("Heute, {time}"),
        LaterPreset::TomorrowMorning | LaterPreset::TomorrowAfternoon => format!("Morgen, {time}"),
        // With its date: on a Monday "Montag" alone could mean today.
        LaterPreset::MondayMorning => {
            format!("{}, {}, {time}", WEEKDAYS[at.weekday().num_days_from_sunday() as usize], at.format("%d.%m."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_labels_read_naturally() {
        let at = |d, h| Local.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        assert_eq!(later_label(LaterPreset::LaterToday, &at(14, 18)), "Heute, 18:00 Uhr");
        assert_eq!(later_label(LaterPreset::TomorrowMorning, &at(15, 8)), "Morgen, 8:00 Uhr");
        assert_eq!(later_label(LaterPreset::MondayMorning, &at(21, 8)), "Montag, 21.12., 8:00 Uhr");
        assert!(full_date("2026-12-03T09:15:00Z").starts_with("03.12.2026, "));
        assert_eq!(full_date("gestern"), "gestern");
    }
}
