//! The contacts page: an address book of JSContact cards. What a card shows, a new card and the
//! changes of an edited one all come from `uwumail_core::contacts::cards` (`to_contact_record`,
//! `card_from_input`, `patch_from_input`), and a patch is laid on the card with the core's JMAP
//! patch (`calendar::jscal::apply_patch`), as the server would. This file keeps the cards in
//! memory and moves the editor's fields in and out.
//!
//! With `UWUMAIL_NATIVE_DATA` set the cards come from the accounts through the engine
//! (`contact_cards`, JMAP, CardDAV, Microsoft or Google), and a saved or deleted contact goes
//! there first; only when the server said yes does the page change. Without it the page shows a
//! demo address book.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use uwumail_core::calendar::jscal::apply_patch;
use uwumail_core::contacts::cards::{
    ContactEmail, ContactInput, ContactKind, ContactPhone, ContactPostal, ContactRecord, PhoneKind, card_from_input,
    patch_from_input, to_contact_record,
};
use uwumail_core::model::{AddressBookInfo, ContactCardEntry};

use crate::engine::Online;
use crate::{AppWindow, ContactAddress, ContactDraft, ContactEntry, ContactRow, ContactsData};

type Card = Map<String, Value>;

const EMAIL_KINDS: [ContactKind; 3] = [ContactKind::Home, ContactKind::Work, ContactKind::Other];
const PHONE_KINDS: [PhoneKind; 4] = [PhoneKind::Mobile, PhoneKind::Home, PhoneKind::Work, PhoneKind::Other];

/// The cards of the accounts, kept in memory, and the address book new contacts go to.
pub struct Book {
    account_id: String,
    book_id: String,
    /// Each card with the account it belongs to.
    cards: Vec<(String, Card)>,
    next: u32,
}

fn card_id(card: &Card) -> Option<&str> {
    card.get("id").and_then(Value::as_str)
}

impl Book {
    pub fn new(account_id: &str, book_id: &str) -> Book {
        Book { account_id: account_id.into(), book_id: book_id.into(), cards: Vec::new(), next: 1 }
    }

    /// The engine's cards; new contacts go to the default address book one may write to.
    pub fn from_entries(books: &[AddressBookInfo], entries: Vec<ContactCardEntry>) -> Book {
        let writable = books.iter().filter(|b| b.may_write);
        let home = books
            .iter()
            .find(|b| b.may_write && b.is_default)
            .or_else(|| writable.min_by_key(|b| b.sort_order))
            .or_else(|| books.first());
        let mut book = match home {
            Some(home) => Book::new(&home.account_id, &home.id),
            None => Book::new("", ""),
        };
        for entry in entries {
            if let Value::Object(card) = entry.card {
                book.cards.push((entry.account_id, card));
            }
        }
        book
    }

    /// The contacts, by name.
    pub fn records(&self) -> Vec<ContactRecord> {
        let mut records: Vec<_> = self.cards.iter().map(|(account, card)| to_contact_record(card, account)).collect();
        records.sort_by_cached_key(|record| record.display_name.to_lowercase());
        records
    }

    pub fn record(&self, id: &str) -> Option<ContactRecord> {
        self.cards
            .iter()
            .find(|(_, card)| card_id(card) == Some(id))
            .map(|(account, card)| to_contact_record(card, account))
    }

    /// A card of the editor's input, with `id`, in the address book new contacts go to.
    fn insert(&mut self, id: &str, input: &ContactInput) {
        let mut card = card_from_input(input);
        card.insert("id".into(), json!(id));
        card.insert("addressBookIds".into(), json!({ self.book_id.clone(): true }));
        self.cards.push((self.account_id.clone(), card));
    }

    /// A new card from the editor, kept here only (the demo book); its id.
    pub fn create(&mut self, input: &ContactInput) -> String {
        let id = format!("card-{}", self.next);
        self.next += 1;
        self.insert(&id, input);
        id
    }

    /// What the editor changed on the card, as a JMAP patch.
    fn patch(&self, id: &str, input: &ContactInput) -> Option<Card> {
        let (_, card) = self.cards.iter().find(|(_, card)| card_id(card) == Some(id))?;
        Some(patch_from_input(card, input))
    }

    /// Lays a patch on the card. False when there is no such card or the patch doesn't fit.
    fn apply(&mut self, id: &str, patch: &Card) -> bool {
        let Some((_, card)) = self.cards.iter_mut().find(|(_, card)| card_id(card) == Some(id)) else {
            return false;
        };
        let mut value = Value::Object(std::mem::take(card));
        let applied = apply_patch(&mut value, patch);
        if let Value::Object(object) = value {
            *card = object;
        }
        applied.is_ok()
    }

    /// Lays what the editor saved on the card. False when there is no such card.
    pub fn update(&mut self, id: &str, input: &ContactInput) -> bool {
        match self.patch(id, input) {
            Some(patch) => self.apply(id, &patch),
            None => false,
        }
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.cards.len();
        self.cards.retain(|(_, card)| card_id(card) != Some(id));
        self.cards.len() != before
    }

    pub fn book_id(&self) -> &str {
        &self.book_id
    }
}

/// Whether a contact fits the search: a piece of its name, organization, an address or a number.
fn fits(record: &ContactRecord, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    std::iter::once(&record.display_name)
        .chain([&record.organization, &record.given, &record.surname])
        .chain(record.emails.iter().map(|e| &e.address))
        .chain(record.phones.iter().map(|p| &p.number))
        .any(|text| text.to_lowercase().contains(&query))
}

fn row(record: &ContactRecord) -> ContactRow {
    let first = record.emails.first().map(|e| e.address.clone());
    // The first address, else the organization, else the first number.
    let detail = first.clone().unwrap_or_else(|| {
        if record.organization.is_empty() {
            record.phones.first().map(|p| p.number.clone()).unwrap_or_default()
        } else {
            record.organization.clone()
        }
    });
    ContactRow {
        name: record.display_name.clone().into(),
        detail: detail.into(),
        initials: crate::initials(&record.display_name).into(),
        tint: crate::avatar_color(first.as_deref().unwrap_or(&record.display_name)),
    }
}

/// The page's state next to the window's.
pub struct Contacts {
    book: Book,
    query: String,
    /// The ids of the rows shown, in order.
    shown: Vec<String>,
    /// The open contact; `None` while nothing or a new one is open.
    open: Option<String>,
    emails: Rc<VecModel<ContactEntry>>,
    phones: Rc<VecModel<ContactEntry>>,
    addresses: Rc<VecModel<ContactAddress>>,
    /// The engine, when the cards come from the accounts.
    online: Option<Arc<Online>>,
    /// A save or delete is on its way to the server.
    busy: bool,
}

/// The page's state and its window.
type Page = (Rc<RefCell<Contacts>>, slint::Weak<AppWindow>);

thread_local! {
    /// The page, for what comes back from the engine on Slint's event loop.
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// Runs `f` on the page's state, if the window is still there.
fn with_page(f: impl FnOnce(&mut Contacts, &ContactsData<'_>)) {
    let Some((state, weak)) = PAGE.with(|page| page.borrow().clone()) else { return };
    let Some(ui) = weak.upgrade() else { return };
    f(&mut state.borrow_mut(), &ui.global::<ContactsData>());
}

impl Contacts {
    pub fn new(book: Book) -> Contacts {
        Contacts {
            book,
            query: String::new(),
            shown: Vec::new(),
            open: None,
            emails: Rc::new(VecModel::default()),
            phones: Rc::new(VecModel::default()),
            addresses: Rc::new(VecModel::default()),
            online: None,
            busy: false,
        }
    }

    /// The contacts of the accounts, loaded by the engine once the page is attached.
    pub fn online(online: Arc<Online>) -> Contacts {
        Contacts { online: Some(online), ..Contacts::new(Book::new("", "")) }
    }

    /// Asks the engine for the address books and cards.
    fn load(&mut self, data: &ContactsData<'_>) {
        let Some(online) = self.online.clone() else { return };
        data.set_status("Kontakte werden geladen …".into());
        let engine = online.engine.clone();
        online.run(
            async move {
                let books = engine.address_books().await.map_err(|e| e.to_string())?;
                let cards = engine.contact_cards().await.map_err(|e| e.to_string())?;
                // Mailboxes whose sign-in doesn't cover contacts yet.
                let accounts = engine.contacts_accounts(false).await.unwrap_or_default();
                let sign_in = accounts.iter().filter(|a| a.needs_sign_in).count();
                Ok::<_, String>((books, cards, sign_in))
            },
            |result| {
                with_page(move |c, d| match result {
                    Ok((books, cards, sign_in)) => {
                        crate::body::log(&format!("contacts: {} address books, {} cards", books.len(), cards.len()));
                        let status = match (cards.is_empty(), books.is_empty(), sign_in) {
                            (true, _, 1) => "Melde dein Postfach neu an, damit seine Kontakte erscheinen.".into(),
                            (true, _, n) if n > 1 => {
                                format!("Melde {n} Postfächer neu an, damit ihre Kontakte erscheinen.")
                            }
                            (true, true, _) => "Keins deiner Postfächer hat ein Adressbuch.".into(),
                            _ => String::new(),
                        };
                        c.book = Book::from_entries(&books, cards);
                        d.set_status(status.into());
                        c.refresh(d);
                    }
                    Err(problem) => d.set_status(format!("Kontakte ließen sich nicht laden: {problem}").into()),
                })
            },
        );
    }

    /// Lists the contacts that fit the search; keeps the open one selected if it is among them.
    fn refresh(&mut self, data: &ContactsData<'_>) {
        let records = self.book.records();
        let total = records.len();
        let shown: Vec<_> = records.into_iter().filter(|r| fits(r, &self.query)).collect();
        self.shown = shown.iter().map(|r| r.id.clone()).collect();
        data.set_rows(ModelRc::new(VecModel::from(shown.iter().map(row).collect::<Vec<_>>())));
        data.set_total(total as i32);
        let current = self.open.as_ref().and_then(|id| self.shown.iter().position(|s| s == id));
        data.set_current(current.map_or(-1, |i| i as i32));
    }

    /// Fills the editor with `record`, or empties it for a new contact.
    fn fill(&mut self, data: &ContactsData<'_>, record: Option<&ContactRecord>) {
        let empty = ContactRecord {
            id: String::new(),
            account_id: String::new(),
            address_book_id: self.book.book_id().into(),
            display_name: String::new(),
            given: String::new(),
            surname: String::new(),
            organization: String::new(),
            title: String::new(),
            emails: vec![ContactEmail { id: String::new(), address: String::new(), kind: ContactKind::Home }],
            phones: Vec::new(),
            addresses: Vec::new(),
            birthday: None,
            anniversary: None,
            reminders: Vec::new(),
            note: String::new(),
            photo: None,
            remote_photo: false,
            is_group: false,
            profile: None,
            prm: None,
        };
        let record = record.unwrap_or(&empty);
        data.set_draft(ContactDraft {
            given: record.given.clone().into(),
            surname: record.surname.clone().into(),
            organization: record.organization.clone().into(),
            title: record.title.clone().into(),
            note: record.note.clone().into(),
            birthday: record.birthday.as_deref().map(german_date).unwrap_or_default().into(),
        });
        self.emails = Rc::new(VecModel::from(
            record
                .emails
                .iter()
                .map(|e| ContactEntry {
                    id: e.id.clone().into(),
                    text: e.address.clone().into(),
                    kind: EMAIL_KINDS.iter().position(|k| *k == e.kind).unwrap_or(0) as i32,
                })
                .collect::<Vec<_>>(),
        ));
        self.phones = Rc::new(VecModel::from(
            record
                .phones
                .iter()
                .map(|p| ContactEntry {
                    id: p.id.clone().into(),
                    text: p.number.clone().into(),
                    kind: PHONE_KINDS.iter().position(|k| *k == p.kind).unwrap_or(0) as i32,
                })
                .collect::<Vec<_>>(),
        ));
        self.addresses = Rc::new(VecModel::from(
            record
                .addresses
                .iter()
                .map(|a| ContactAddress {
                    id: a.id.clone().into(),
                    street: a.street.clone().into(),
                    postcode: a.postcode.clone().into(),
                    locality: a.locality.clone().into(),
                    country: a.country.clone().into(),
                    kind: EMAIL_KINDS.iter().position(|k| *k == a.kind).unwrap_or(0) as i32,
                })
                .collect::<Vec<_>>(),
        ));
        data.set_addresses(ModelRc::from(self.addresses.clone()));
        data.set_emails(ModelRc::from(self.emails.clone()));
        data.set_phones(ModelRc::from(self.phones.clone()));
        data.set_extras(ModelRc::new(VecModel::from(extras(record))));
        data.set_heading(record.display_name.clone().into());
        data.set_initials(crate::initials(&record.display_name).into());
        let seed = record.emails.first().map(|e| e.address.as_str()).unwrap_or(&record.display_name);
        data.set_tint(crate::avatar_color(seed));
        data.set_group(record.is_group);
        data.set_dirty(false);
        data.set_error(SharedString::new());
    }

    /// What the editor holds, as the core's input; what it doesn't show (an address's region, the
    /// anniversary) stays as it was. Err when the birthday isn't a date.
    fn input(&self, data: &ContactsData<'_>) -> Result<ContactInput, ()> {
        let draft = data.get_draft();
        let before = self.open.as_deref().and_then(|id| self.book.record(id));
        let birthday = iso_date(&draft.birthday)?;
        let region = |id: &str| {
            before.iter().flat_map(|r| &r.addresses).find(|a| !id.is_empty() && a.id == id).map(|a| a.region.clone())
        };
        Ok(ContactInput {
            address_book_id: self.book.book_id().into(),
            given: draft.given.into(),
            surname: draft.surname.into(),
            organization: draft.organization.into(),
            title: draft.title.into(),
            emails: self
                .emails
                .iter()
                .filter(|e| !e.text.trim().is_empty())
                .map(|e| ContactEmail {
                    id: e.id.into(),
                    address: e.text.trim().into(),
                    kind: EMAIL_KINDS.get(e.kind as usize).copied().unwrap_or(ContactKind::Other),
                })
                .collect(),
            phones: self
                .phones
                .iter()
                .filter(|p| !p.text.trim().is_empty())
                .map(|p| ContactPhone {
                    id: p.id.into(),
                    number: p.text.trim().into(),
                    kind: PHONE_KINDS.get(p.kind as usize).copied().unwrap_or(PhoneKind::Other),
                })
                .collect(),
            addresses: self
                .addresses
                .iter()
                .filter(|a| [&a.street, &a.postcode, &a.locality, &a.country].iter().any(|t| !t.trim().is_empty()))
                .map(|a| ContactPostal {
                    region: region(&a.id).unwrap_or_default(),
                    id: a.id.into(),
                    street: a.street.trim().into(),
                    postcode: a.postcode.trim().into(),
                    locality: a.locality.trim().into(),
                    country: a.country.trim().into(),
                    kind: EMAIL_KINDS.get(a.kind as usize).copied().unwrap_or(ContactKind::Other),
                })
                .collect(),
            birthday_changed: birthday != before.as_ref().and_then(|r| r.birthday.clone()),
            birthday,
            anniversary: None,
            anniversary_changed: false,
            reminders: None,
            note: draft.note.into(),
            photo: None,
            profile: None,
            prm: None,
        })
    }

    fn save(&mut self, data: &ContactsData<'_>) {
        if self.busy {
            return;
        }
        let Ok(input) = self.input(data) else {
            data.set_error("Gib den Geburtstag als TT.MM.JJJJ ein, oder als TT.MM. ohne Jahr.".into());
            return;
        };
        let named = [&input.given, &input.surname, &input.organization].iter().any(|t| !t.trim().is_empty());
        if !named && input.emails.is_empty() {
            data.set_error("Gib einen Namen, eine Firma oder eine E-Mail-Adresse ein.".into());
            return;
        }
        let Some(online) = self.online.clone() else {
            let id = match self.open.clone() {
                Some(id) if self.book.update(&id, &input) => id,
                Some(_) => {
                    data.set_error("Der Kontakt ließ sich nicht speichern.".into());
                    return;
                }
                None => self.book.create(&input),
            };
            self.saved(data, id, self.open.is_none());
            return;
        };
        self.busy = true;
        data.set_error(SharedString::new());
        data.set_notice("Wird gespeichert …".into());
        let engine = online.engine.clone();
        match self.open.clone() {
            Some(id) => {
                let Some(patch) = self.book.patch(&id, &input) else {
                    self.busy = false;
                    data.set_error("Der Kontakt ließ sich nicht speichern.".into());
                    return;
                };
                let (card, sent) = (id.clone(), patch.clone());
                online.run(
                    async move { engine.update_contact_card(&card, sent).await.map_err(|e| e.to_string()) },
                    move |result| {
                        with_page(move |c, d| {
                            c.busy = false;
                            match result {
                                Ok(()) => {
                                    c.book.apply(&id, &patch);
                                    c.saved(d, id, false);
                                }
                                Err(problem) => c.failed(d, "gespeichert", &problem),
                            }
                        })
                    },
                );
            }
            None => {
                let book_id = self.book.book_id().to_string();
                if book_id.is_empty() {
                    self.busy = false;
                    data.set_notice(SharedString::new());
                    data.set_error("Keins deiner Postfächer hat ein Adressbuch für neue Kontakte.".into());
                    return;
                }
                let card = Value::Object(card_from_input(&input));
                online.run(
                    async move { engine.create_contact_card(&book_id, card).await.map_err(|e| e.to_string()) },
                    move |result| {
                        with_page(move |c, d| {
                            c.busy = false;
                            match result {
                                Ok(id) => {
                                    c.book.insert(&id, &input);
                                    c.saved(d, id, true);
                                }
                                Err(problem) => c.failed(d, "gespeichert", &problem),
                            }
                        })
                    },
                );
            }
        }
    }

    /// After a save: the list anew, and the editor with the saved card if it still shows it.
    fn saved(&mut self, data: &ContactsData<'_>, id: String, created: bool) {
        let showing = if created { self.open.is_none() && data.get_fresh() } else { self.open.as_deref() == Some(&id) };
        if showing {
            self.open = Some(id.clone());
            data.set_fresh(false);
        }
        self.refresh(data);
        if showing {
            let record = self.book.record(&id);
            self.fill(data, record.as_ref());
            data.set_notice("Gespeichert".into());
        }
    }

    fn failed(&self, data: &ContactsData<'_>, what: &str, problem: &str) {
        data.set_notice(SharedString::new());
        data.set_error(format!("Der Kontakt wurde nicht {what}: {problem}").into());
    }

    fn delete(&mut self, data: &ContactsData<'_>) {
        let Some(id) = self.open.clone() else { return };
        if self.busy {
            return;
        }
        let Some(online) = self.online.clone() else {
            self.book.delete(&id);
            self.deleted(data, &id);
            return;
        };
        self.busy = true;
        let (engine, card) = (online.engine.clone(), id.clone());
        online.run(async move { engine.delete_contact_card(&card).await.map_err(|e| e.to_string()) }, move |result| {
            with_page(move |c, d| {
                c.busy = false;
                match result {
                    Ok(()) => {
                        c.book.delete(&id);
                        c.deleted(d, &id);
                    }
                    Err(problem) => c.failed(d, "gelöscht", &problem),
                }
            })
        });
    }

    fn deleted(&mut self, data: &ContactsData<'_>, id: &str) {
        if self.open.as_deref() == Some(id) {
            self.open = None;
            data.set_fresh(false);
            self.fill(data, None);
            data.set_notice(SharedString::new());
        }
        self.refresh(data);
    }
}

/// What the editor cannot change yet, as lines below it.
fn extras(record: &ContactRecord) -> Vec<SharedString> {
    record.anniversary.iter().map(|date| format!("Jahrestag: {}", german_date(date)).into()).collect()
}

/// "07.04.1994" → "1994-04-07", "7.4." → "--04-07", "" → None; Err when it isn't a date.
fn iso_date(text: &str) -> Result<Option<String>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = text.split('.').map(str::trim).collect();
    let (day, month, year) = match parts.as_slice() {
        [day, month] | [day, month, ""] => (*day, *month, None),
        [day, month, year] => (*day, *month, Some(*year)),
        _ => return Err(()),
    };
    let number = |t: &str, digits: std::ops::RangeInclusive<usize>| {
        if digits.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()) { t.parse::<u32>().ok() } else { None }
    };
    let (day, month) = (number(day, 1..=2).ok_or(())?, number(month, 1..=2).ok_or(())?);
    let year = year.map(|y| number(y, 4..=4).ok_or(())).transpose()?;
    let leap = year.is_none_or(|y| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(()),
    };
    if day == 0 || day > days {
        return Err(());
    }
    Ok(Some(match year {
        Some(year) => format!("{year:04}-{month:02}-{day:02}"),
        None => format!("--{month:02}-{day:02}"),
    }))
}

/// "1990-04-07" → "07.04.1990", "--04-07" → "07.04.".
fn german_date(date: &str) -> String {
    match date.rsplitn(3, '-').collect::<Vec<_>>().as_slice() {
        [day, month, year] if !year.trim_start_matches('-').is_empty() => format!("{day}.{month}.{year}"),
        [day, month, _] => format!("{day}.{month}."),
        _ => date.to_string(),
    }
}

/// Called once the event loop is over: leaves the page (and with it the engine) to the end of the
/// process instead of dropping it. Dropping a Tokio runtime waits for its threads, and in the
/// thread's last cleanup those are gone already: the app would never quit.
pub fn detach() {
    std::mem::forget(PAGE.with(|page| page.borrow_mut().take()));
    crate::accounts::detach();
}

/// Connects the page to the window.
pub fn attach(ui: &AppWindow, contacts: Contacts) {
    let state = Rc::new(RefCell::new(contacts));
    let data = ui.global::<ContactsData>();
    state.borrow_mut().refresh(&data);
    state.borrow_mut().load(&data);
    PAGE.with(|page| *page.borrow_mut() = Some((state, ui.as_weak())));

    let with = Rc::new(|f: &dyn Fn(&mut Contacts, &ContactsData<'_>)| with_page(|c, d| f(c, d)));

    data.on_search({
        let with = with.clone();
        move |query| {
            with(&|c, d| {
                c.query = query.to_string();
                c.refresh(d);
            })
        }
    });
    data.on_open({
        let with = with.clone();
        move |index| {
            with(&|c, d| {
                let Some(id) = c.shown.get(index as usize).cloned() else { return };
                if c.open.as_deref() == Some(id.as_str()) && !d.get_fresh() {
                    return;
                }
                c.open = Some(id.clone());
                d.set_fresh(false);
                d.set_notice(SharedString::new());
                let record = c.book.record(&id);
                c.fill(d, record.as_ref());
            })
        }
    });
    data.on_create({
        let with = with.clone();
        move || {
            with(&|c, d| {
                c.open = None;
                d.set_current(-1);
                d.set_fresh(true);
                d.set_notice(SharedString::new());
                c.fill(d, None);
            })
        }
    });
    data.on_add_email({
        let with = with.clone();
        move || {
            with(&|c, d| {
                c.emails.push(ContactEntry { id: "".into(), text: "".into(), kind: 0 });
                d.set_dirty(true);
            })
        }
    });
    data.on_add_phone({
        let with = with.clone();
        move || {
            with(&|c, d| {
                c.phones.push(ContactEntry { id: "".into(), text: "".into(), kind: 0 });
                d.set_dirty(true);
            })
        }
    });
    data.on_remove_email({
        let with = with.clone();
        move |i| {
            with(&|c, d| {
                if (i as usize) < c.emails.row_count() {
                    c.emails.remove(i as usize);
                    d.set_dirty(true);
                }
            })
        }
    });
    data.on_remove_phone({
        let with = with.clone();
        move |i| {
            with(&|c, d| {
                if (i as usize) < c.phones.row_count() {
                    c.phones.remove(i as usize);
                    d.set_dirty(true);
                }
            })
        }
    });
    data.on_add_address({
        let with = with.clone();
        move || {
            with(&|c, d| {
                c.addresses.push(ContactAddress {
                    id: "".into(),
                    street: "".into(),
                    postcode: "".into(),
                    locality: "".into(),
                    country: "".into(),
                    kind: 0,
                });
                d.set_dirty(true);
            })
        }
    });
    data.on_remove_address({
        let with = with.clone();
        move |i| {
            with(&|c, d| {
                if (i as usize) < c.addresses.row_count() {
                    c.addresses.remove(i as usize);
                    d.set_dirty(true);
                }
            })
        }
    });
    data.on_save({
        let with = with.clone();
        move || with(&|c, d| c.save(d))
    });
    data.on_discard({
        let with = with.clone();
        move || {
            with(&|c, d| {
                let record = c.open.as_deref().and_then(|id| c.book.record(id));
                c.fill(d, record.as_ref());
            })
        }
    });
    data.on_delete(move || with(&|c, d| c.delete(d)));
}

/// A demo address book: made-up people on reserved domains, made into cards by the core.
pub fn demo_book() -> Book {
    let mut book = Book::new("demo", "demo-book");
    let people: [(&str, &str, &str, &str, &str); 8] = [
        ("Leni", "Lange", "", "leni@example.com", "+49 151 0000001"),
        ("Jonas", "Berg", "Berg & Partner", "jonas@example.org", ""),
        ("Mira", "Sommer", "", "mira@example.net", "+49 160 0000002"),
        ("Tom", "Weber", "Weber Bau", "tom@example.org", "+49 30 0000003"),
        ("", "", "Paketdienst", "versand@shop.example", ""),
        ("Anna", "Schmidt", "", "anna@example.com", ""),
        ("Lukas", "Fischer", "UwUMail Team", "lukas@uwumail.test", ""),
        ("Sophie", "Wagner", "", "", "+49 170 0000004"),
    ];
    for (given, surname, organization, email, phone) in people {
        let emails = (!email.is_empty())
            .then(|| ContactEmail { id: String::new(), address: email.into(), kind: ContactKind::Home })
            .into_iter()
            .collect();
        let phones = (!phone.is_empty())
            .then(|| ContactPhone { id: String::new(), number: phone.into(), kind: PhoneKind::Mobile })
            .into_iter()
            .collect();
        book.create(&ContactInput {
            address_book_id: "demo-book".into(),
            given: given.into(),
            surname: surname.into(),
            organization: organization.into(),
            title: String::new(),
            emails,
            phones,
            addresses: Vec::new(),
            birthday: (given == "Leni").then(|| "1994-04-07".into()),
            birthday_changed: given == "Leni",
            anniversary: None,
            anniversary_changed: false,
            reminders: None,
            note: String::new(),
            photo: None,
            profile: None,
            prm: None,
        });
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(given: &str, email: &str) -> ContactInput {
        ContactInput {
            address_book_id: "b".into(),
            given: given.into(),
            surname: String::new(),
            organization: String::new(),
            title: String::new(),
            emails: vec![ContactEmail { id: String::new(), address: email.into(), kind: ContactKind::Work }],
            phones: Vec::new(),
            addresses: Vec::new(),
            birthday: None,
            birthday_changed: false,
            anniversary: None,
            anniversary_changed: false,
            reminders: None,
            note: String::new(),
            photo: None,
            profile: None,
            prm: None,
        }
    }

    #[test]
    fn the_demo_book_lists_by_name() {
        let book = demo_book();
        let names: Vec<_> = book.records().into_iter().map(|r| r.display_name).collect();
        assert_eq!(names.len(), 8);
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| n.to_lowercase());
        assert_eq!(names, sorted);
        // Without a name the organization stands in.
        assert!(names.contains(&"Paketdienst".to_string()));
        let leni = book.records().into_iter().find(|r| r.given == "Leni").unwrap();
        assert_eq!(leni.birthday.as_deref(), Some("1994-04-07"));
        assert!(extras(&leni).is_empty());
    }

    #[test]
    fn an_edit_becomes_a_patch_on_the_card() {
        let mut book = Book::new("a", "b");
        let id = book.create(&input("Leni", "leni@example.com"));
        let record = book.record(&id).unwrap();
        assert_eq!(record.display_name, "Leni");
        assert_eq!(record.emails[0].kind, ContactKind::Work);

        // Keep the entry's id, change the address, add a phone and a surname.
        let mut changed = input("Leni", "leni@example.net");
        changed.surname = "Lange".into();
        changed.emails[0].id = record.emails[0].id.clone();
        changed.phones.push(ContactPhone { id: String::new(), number: "+49 1".into(), kind: PhoneKind::Mobile });
        assert!(book.update(&id, &changed));
        let after = book.record(&id).unwrap();
        assert_eq!(after.display_name, "Leni Lange");
        assert_eq!(after.emails.len(), 1);
        assert_eq!(after.emails[0].id, record.emails[0].id);
        assert_eq!(after.emails[0].address, "leni@example.net");
        assert_eq!(after.phones[0].number, "+49 1");

        // Taking the address out removes it from the card.
        let mut fewer = changed.clone();
        fewer.emails.clear();
        fewer.phones[0].id = after.phones[0].id.clone();
        assert!(book.update(&id, &fewer));
        assert!(book.record(&id).unwrap().emails.is_empty());

        assert!(book.delete(&id));
        assert!(book.record(&id).is_none());
        assert!(!book.update(&id, &fewer));
    }

    #[test]
    fn search_finds_names_addresses_and_numbers() {
        let book = demo_book();
        let hits = |q: &str| book.records().into_iter().filter(|r| fits(r, q)).count();
        assert_eq!(hits(""), 8);
        assert_eq!(hits("LENI"), 1);
        assert_eq!(hits("example.org"), 2);
        assert_eq!(hits("0000004"), 1);
        assert_eq!(hits("weber bau"), 1);
        assert_eq!(hits("nobody"), 0);
    }

    #[test]
    fn dates_read_the_german_way() {
        assert_eq!(german_date("1990-04-07"), "07.04.1990");
        assert_eq!(german_date("--04-07"), "07.04.");
        assert_eq!(german_date("?"), "?");
    }

    #[test]
    fn birthdays_are_typed_the_german_way() {
        assert_eq!(iso_date(""), Ok(None));
        assert_eq!(iso_date("07.04.1994"), Ok(Some("1994-04-07".into())));
        assert_eq!(iso_date(" 7.4. "), Ok(Some("--04-07".into())));
        assert_eq!(iso_date("29.02."), Ok(Some("--02-29".into())));
        assert_eq!(iso_date("29.02.2000"), Ok(Some("2000-02-29".into())));
        for wrong in ["29.02.2023", "31.04.1990", "1.13.", "0.1.", "07.04.94", "morgen", "1994-04-07"] {
            assert_eq!(iso_date(wrong), Err(()), "{wrong}");
        }
        for date in ["1994-04-07", "--02-29"] {
            assert_eq!(iso_date(&german_date(date)), Ok(Some(date.into())));
        }
    }

    #[test]
    fn the_engines_cards_go_to_the_default_book_one_may_write_to() {
        let info = |id: &str, account: &str, is_default: bool, may_write: bool| AddressBookInfo {
            id: id.into(),
            account_id: account.into(),
            name: id.into(),
            is_default,
            sort_order: 0,
            may_write,
            may_delete: may_write,
        };
        let books = [info("shared", "a", true, false), info("mine", "b", true, true), info("other", "b", false, true)];
        let card = |id: &str| json!({ "id": id, "name": { "full": id }, "addressBookIds": { "mine": true } });
        let entries = vec![
            ContactCardEntry { account_id: "a".into(), card: card("a:1") },
            ContactCardEntry { account_id: "b".into(), card: card("b:2") },
        ];
        let mut book = Book::from_entries(&books, entries);
        assert_eq!(book.book_id(), "mine");
        assert_eq!(book.records().len(), 2);
        assert_eq!(book.record("a:1").unwrap().account_id, "a");
        book.insert("b:3", &input("Neu", "neu@example.com"));
        let new = book.record("b:3").unwrap();
        assert_eq!((new.account_id.as_str(), new.address_book_id.as_str()), ("b", "mine"));
    }
}
