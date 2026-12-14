//! The composer: fills `Compose` (ui/composer.slint) and the editor (editor.rs), and turns what
//! they hold into an `OutgoingMessage` for the core. Everything that decides something (who a reply
//! goes to, the quote, where a signature goes, recipients typed as text, the "send later" times)
//! is `uwumail_core::compose`; this module only moves values between it and the window.
//!
//! The draft saves itself two seconds after the last change, on Ctrl+S and when the composer
//! closes. Saving, sending and scheduling go to the engine (engine.rs, through outbox.rs) when the
//! app has one, else to the demo store (demo.rs).
//!
//! Files: picked from the device (desktop), and a forward brings the forwarded mail's files along.
//! Before sending, the attachment reminder asks when the text speaks of a file and none is there.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Local, TimeZone};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::compose::{self, LaterPreset, Mode, QuoteTexts, SignatureUse, reminder};
use uwumail_core::mailto::MailtoDraft;
use uwumail_core::model::{Address, MailboxView, Message, OutgoingAttachment, OutgoingMessage, Signature};

use crate::editor::{Editor, Event};
use crate::engine::Online;
use crate::outbox::{Job, Kind, Lane};
use crate::{App, AppWindow, Compose, FileChip, MenuEntry, demo};

const AUTOSAVE: Duration = Duration::from_secs(2);
/// The setting `compose.attachmentReminder` as the desktop app starts with it; the settings page
/// (phase 4) will hand over the person's choice.
const ATTACHMENT_REMINDER: bool = true;

thread_local! {
    /// The window's composer, for results that come back from the engine's runtime.
    static CURRENT: RefCell<Weak<Inner>> = const { RefCell::new(Weak::new()) };
}

#[derive(Clone)]
pub struct Composer(Rc<Inner>);

struct Inner {
    ui: slint::Weak<AppWindow>,
    app: Rc<RefCell<App>>,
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
    /// The files that go with it, in the order of `Compose.files`.
    files: Vec<OutgoingAttachment>,
    /// The forwarded mail's files are still on their way.
    loading_files: bool,
    /// What the attachment reminder holds back until the person answers it.
    held: Option<Held>,
}

/// A send the attachment reminder asked about.
#[derive(Clone, Copy)]
enum Held {
    Now,
    /// At the n-th quick time of "send later".
    Later(usize),
}

impl Composer {
    pub fn new(ui: &AppWindow, app: Rc<RefCell<App>>, online: Option<Arc<Online>>) -> Self {
        let composer = Composer(Rc::new(Inner {
            ui: ui.as_weak(),
            app,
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
        compose.on_send(with(|c| c.send(false)));
        compose.on_send_anyway(with(Composer::send_anyway));
        compose.on_attach(with(Composer::attach));
        compose.on_remove_file({
            let weak = weak.clone();
            move |index| {
                if let Some(inner) = weak.upgrade() {
                    Composer(inner).remove_file(index as usize);
                }
            }
        });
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
                    Composer(inner).send_later(index as usize, false);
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

    /// Opens the composer for a new mail with what a clicked `mailto:` link fills in.
    pub fn mailto(&self, link: MailtoDraft) {
        self.start_with(0, Some(link));
    }

    /// Opens the composer: 0 a new mail, 1 reply, 2 reply all, 3 forward of the open mail.
    fn start(&self, mode: i32) {
        self.start_with(mode, None);
    }

    fn start_with(&self, mode: i32, link: Option<MailtoDraft>) {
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
        let app = self.0.app.borrow();
        let store = &app.mailbox.store;
        let accounts = store.accounts().unwrap_or_default();
        let source = if mode == Mode::New { None } else { open_message(&app) };
        if mode != Mode::New && source.is_none() {
            return;
        }
        // From the account of the mail answered, else of the open folder, else the first.
        let folder_account = match &app.view {
            MailboxView::Folder { account_id, .. } => Some(account_id.clone()),
            _ => None,
        };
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
            None => link.as_ref().map(mailto_draft).unwrap_or_default(),
        };
        let bcc = link.as_ref().map(|l| compose::format_recipients(&l.bcc)).unwrap_or_default();
        let signatures = store.signatures().unwrap_or_default();
        drop(app);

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
        compose.set_copies(!draft.cc.is_empty() || !bcc.is_empty());
        compose.set_bcc(bcc.into());
        compose.set_subject(draft.subject.clone().into());
        compose.set_signature(chosen.and_then(|c| own.iter().position(|s| s.id == c.id)).map_or(0, |i| i as i32 + 1));
        compose.set_signatures(signature_entries(&own));
        clear_errors(&compose);
        compose.set_status(SharedString::default());
        compose.set_busy(false);
        compose.set_choosing_later(false);
        compose.set_reminding(false);
        compose.set_can_attach(cfg!(not(any(target_os = "android", target_os = "ios"))));
        compose.set_files(ModelRc::default());
        // A forward brings the forwarded mail's files (they can be removed before sending).
        let forwarded =
            source.as_ref().filter(|m| mode == Mode::Forward && !m.attachments.is_empty()).map(|m| m.id.clone());
        compose.set_loading_files(forwarded.is_some());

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
            files: Vec::new(),
            loading_files: forwarded.is_some(),
            held: None,
        };
        self.0.drafts.set(self.0.drafts.get() + 1);
        if let Some(message_id) = forwarded {
            self.forward_files(message_id);
        }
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

    /// Opens a stopped scheduled mail ("Eingeplant" → "Bearbeiten") as a new draft and saves it
    /// at once: the engine gave this copy away, so it is the only one.
    pub fn edit(&self, message: OutgoingMessage) {
        self.start(0);
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        let sender = self.0.open.borrow().senders.iter().position(|(id, _)| *id == message.account_id);
        if let Some(index) = sender {
            compose.set_sender(index as i32);
            let email = self.0.open.borrow().senders[index].1.clone();
            let all = self.0.app.borrow().mailbox.store.signatures().unwrap_or_default();
            let own: Vec<Signature> = compose::signatures_for(&all, &email).into_iter().cloned().collect();
            // Its signature is in the text already; the list offers the sender's others.
            compose.set_signatures(signature_entries(&own));
            compose.set_signature(0);
            self.0.open.borrow_mut().signatures = own;
        }
        compose.set_heading("Eingeplante Mail bearbeiten".into());
        compose.set_to(compose::format_recipients(&message.to).into());
        compose.set_cc(compose::format_recipients(&message.cc).into());
        compose.set_bcc(compose::format_recipients(&message.bcc).into());
        compose.set_copies(!message.cc.is_empty() || !message.bcc.is_empty());
        compose.set_subject(message.subject.clone().into());
        {
            let mut open = self.0.open.borrow_mut();
            open.html = message.html.clone();
            open.in_reply_to = message.in_reply_to;
            open.files = message.attachments;
        }
        self.show_files();
        self.editor().open(&ui, &message.html);
        self.save(false);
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
            Event::Send => self.send(false),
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
        let all = self.0.app.borrow().mailbox.store.signatures().unwrap_or_default();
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
        message.attachments = open.files.clone();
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
        let snapshot = snapshot(&message);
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

    /// `anyway`: the person answered the attachment reminder with "send without".
    fn send(&self, anyway: bool) {
        let Some(message) = self.ready_to_go(Held::Now, anyway) else { return };
        self.going("Wird gesendet …");
        self.submit(Job::Send(message), None);
    }

    fn send_later(&self, index: usize, anyway: bool) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        let Some(at) = self.0.open.borrow().later.get(index).copied() else { return };
        compose.set_choosing_later(false);
        let Some(message) = self.ready_to_go(Held::Later(index), anyway) else { return };
        self.going("Wird eingeplant …");
        self.submit(Job::Later(message, at), None);
    }

    /// The reminder's "send without attachment": does what it held back.
    fn send_anyway(&self) {
        self.ui().global::<Compose>().set_reminding(false);
        // Taken first: the send borrows the draft again.
        let held = self.0.open.borrow_mut().held.take();
        match held {
            Some(Held::Now) => self.send(true),
            Some(Held::Later(index)) => self.send_later(index, true),
            None => {}
        }
    }

    /// The message, if it has somebody to go to, its files are there, the reminder has nothing to
    /// ask (unless `anyway`) and it isn't on its way already. `what`: the send it is for.
    fn ready_to_go(&self, what: Held, anyway: bool) -> Option<OutgoingMessage> {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        if compose.get_busy() {
            return None;
        }
        if self.0.open.borrow().loading_files {
            compose.set_status("Die Anhänge der weitergeleiteten Mail kommen noch, gleich geht es.".into());
            return None;
        }
        let message = self.message(true)?;
        if message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty() {
            compose.set_to_error("Wem soll die Mail gehen? Trag mindestens eine Adresse ein.".into());
            ui.invoke_focus_composer(0);
            return None;
        }
        if !anyway && reminder::needs_attachment_reminder(&message.html, message.attachments.len(), ATTACHMENT_REMINDER)
        {
            self.0.open.borrow_mut().held = Some(what);
            compose.set_reminding(true);
            return None;
        }
        Some(message)
    }

    /// Lets the person pick files (desktop) and adds them.
    fn attach(&self) {
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        compose.set_reminding(false);
        let picked = pick_files();
        if picked.is_empty() {
            return;
        }
        let mut failed = Vec::new();
        for path in picked {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read(&path) {
                Ok(bytes) => {
                    self.0.open.borrow_mut().files.push(uwumail_core::attachments::outgoing_file(&name, &bytes))
                }
                Err(err) => failed.push(format!("„{name}“ ({err})")),
            }
        }
        if !failed.is_empty() {
            compose.set_status(format!("Nicht angehängt: {}", failed.join(", ")).into());
        }
        self.show_files();
        self.changed();
        // A send the reminder held back goes on now that something is attached.
        let held = self.0.open.borrow_mut().held.take();
        let attached = !self.0.open.borrow().files.is_empty();
        match held {
            Some(Held::Now) if attached => self.send(false),
            Some(Held::Later(index)) if attached => self.send_later(index, false),
            _ => {}
        }
    }

    fn remove_file(&self, index: usize) {
        {
            let mut open = self.0.open.borrow_mut();
            if index >= open.files.len() {
                return;
            }
            open.files.remove(index);
        }
        self.show_files();
        self.changed();
    }

    fn show_files(&self) {
        let chips: Vec<FileChip> = self
            .0
            .open
            .borrow()
            .files
            .iter()
            .map(|f| FileChip { name: f.filename.clone().into(), size: crate::reader::size(f.size).into() })
            .collect();
        self.ui().global::<Compose>().set_files(ModelRc::new(VecModel::from(chips)));
    }

    /// Loads the forwarded mail's files: from the engine, or from the demo's raw message.
    fn forward_files(&self, message_id: String) {
        let number = self.0.open.borrow().number;
        let Some(online) = self.0.online.clone() else {
            let files = self.0.app.borrow().mailbox.forward_files(&message_id).map_err(|e| e.to_string());
            self.files_arrived(number, files);
            return;
        };
        let engine = online.engine.clone();
        online.run(async move { engine.message_attachments(&message_id).await.map_err(|e| e.to_string()) }, {
            move |files| {
                let inner = CURRENT.with(|current| current.borrow().upgrade());
                if let Some(inner) = inner {
                    Composer(inner).files_arrived(number, files);
                }
            }
        });
    }

    fn files_arrived(&self, number: u64, files: Result<Vec<OutgoingAttachment>, String>) {
        if number != self.0.open.borrow().number {
            return;
        }
        let ui = self.ui();
        let compose = ui.global::<Compose>();
        compose.set_loading_files(false);
        {
            let mut open = self.0.open.borrow_mut();
            open.loading_files = false;
            match files {
                Ok(mut files) => {
                    files.append(&mut open.files);
                    open.files = files;
                }
                Err(err) => compose.set_status(format!("Die Anhänge kamen nicht mit: {err}").into()),
            }
        }
        self.show_files();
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
        let app = self.0.app.borrow();
        let store = &app.mailbox.store;
        let key = self.0.open.borrow().draft_key.clone();
        let key = match job {
            Job::Save(mut message) => {
                message.draft_key = key;
                Some(demo::save_draft(store, &message)?.draft_key)
            }
            Job::Delete { account_id } => {
                if let Some(key) = key {
                    demo::delete_draft(store, &account_id, &key)?;
                }
                None
            }
            Job::Send(mut message) => {
                message.draft_key = key;
                demo::send(store, &message)?;
                None
            }
            Job::Later(mut message, at) => {
                message.draft_key = key;
                demo::send_later(store, &message, at)?;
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
        crate::reload(&ui, &mut self.0.app.borrow_mut());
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
/// The newest mail of the open conversation.
/// A `mailto:` link as the start of a new mail; its plain `body` becomes paragraphs.
fn mailto_draft(link: &MailtoDraft) -> compose::Draft {
    let html = if link.body.trim().is_empty() {
        String::new()
    } else {
        link.body
            .replace("\r\n", "\n")
            .split("\n\n")
            .map(|part| {
                let text = part.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                format!("<p>{}</p>", text.replace('\n', "<br>"))
            })
            .collect()
    };
    compose::Draft { to: link.to.clone(), cc: link.cc.clone(), subject: link.subject.clone(), html, in_reply_to: None }
}

fn open_message(app: &App) -> Option<Message> {
    app.mailbox.store.get_thread(app.open.as_ref()?, false).ok()?.messages.pop()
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

/// What a save compares against the last one: the message with its files as names and sizes only
/// (their content would make every comparison as big as the files).
fn snapshot(message: &OutgoingMessage) -> String {
    let mut light = message.clone();
    let files: Vec<(String, u64)> = light.attachments.drain(..).map(|f| (f.filename, f.size)).collect();
    format!("{}{files:?}", serde_json::to_string(&light).unwrap_or_default())
}

/// The system's file dialog; nothing on phones yet.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn pick_files() -> Vec<std::path::PathBuf> {
    rfd::FileDialog::new().set_title("Dateien anhängen").pick_files().unwrap_or_default()
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn pick_files() -> Vec<std::path::PathBuf> {
    Vec::new()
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
    fn mailto_link_starts_a_new_mail() {
        let link = uwumail_core::mailto::parse(
            "mailto:a@example.com?cc=b@example.com&subject=Hi&body=1%20<2>%0A%0Azwei%0Adrei",
        )
        .expect("link");
        let draft = mailto_draft(&link);
        assert_eq!(draft.to[0].email, "a@example.com");
        assert_eq!(draft.cc[0].email, "b@example.com");
        assert_eq!(draft.subject, "Hi");
        assert_eq!(draft.html, "<p>1 &lt;2&gt;</p><p>zwei<br>drei</p>");
        assert!(mailto_draft(&uwumail_core::mailto::MailtoDraft::default()).html.is_empty());
    }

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
