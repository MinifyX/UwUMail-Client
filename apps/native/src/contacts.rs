//! The contacts page: an address book of JSContact cards. What a card shows, a new card and the
//! changes of an edited one all come from `uwumail_core::contacts::cards` (`to_contact_record`,
//! `card_from_input`, `patch_from_input`), and a patch is laid on the card with the core's JMAP
//! patch (`calendar::jscal::apply_patch`), as the server would. This file keeps the cards of the
//! demo address book and moves the editor's fields in and out.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Map, Value, json};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use uwumail_core::calendar::jscal::apply_patch;
use uwumail_core::contacts::cards::{
    ContactEmail, ContactInput, ContactKind, ContactPhone, ContactRecord, PhoneKind, card_from_input, patch_from_input,
    to_contact_record,
};

use crate::{AppWindow, ContactDraft, ContactEntry, ContactRow, ContactsData};

type Card = Map<String, Value>;

const EMAIL_KINDS: [ContactKind; 3] = [ContactKind::Home, ContactKind::Work, ContactKind::Other];
const PHONE_KINDS: [PhoneKind; 4] = [PhoneKind::Mobile, PhoneKind::Home, PhoneKind::Work, PhoneKind::Other];

/// One address book of one account, kept in memory.
pub struct Book {
    account_id: String,
    book_id: String,
    cards: Vec<Card>,
    next: u32,
}

impl Book {
    pub fn new(account_id: &str, book_id: &str) -> Book {
        Book { account_id: account_id.into(), book_id: book_id.into(), cards: Vec::new(), next: 1 }
    }

    /// The contacts, by name.
    pub fn records(&self) -> Vec<ContactRecord> {
        let mut records: Vec<_> = self.cards.iter().map(|card| to_contact_record(card, &self.account_id)).collect();
        records.sort_by_cached_key(|record| record.display_name.to_lowercase());
        records
    }

    pub fn record(&self, id: &str) -> Option<ContactRecord> {
        self.card(id).map(|card| to_contact_record(card, &self.account_id))
    }

    fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|card| card.get("id").and_then(Value::as_str) == Some(id))
    }

    /// A new card from the editor; its id.
    pub fn create(&mut self, input: &ContactInput) -> String {
        let mut card = card_from_input(input);
        let id = format!("card-{}", self.next);
        self.next += 1;
        card.insert("id".into(), json!(id));
        self.cards.push(card);
        id
    }

    /// Lays what the editor saved on the card. False when there is no such card.
    pub fn update(&mut self, id: &str, input: &ContactInput) -> bool {
        let Some(card) = self.cards.iter_mut().find(|card| card.get("id").and_then(Value::as_str) == Some(id)) else {
            return false;
        };
        let patch = patch_from_input(card, input);
        let mut value = Value::Object(std::mem::take(card));
        let applied = apply_patch(&mut value, &patch);
        if let Value::Object(object) = value {
            *card = object;
        }
        applied.is_ok()
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.cards.len();
        self.cards.retain(|card| card.get("id").and_then(Value::as_str) != Some(id));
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
        }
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

    /// What the editor holds, as the core's input. Addresses and dates the editor doesn't show
    /// stay as they were.
    fn input(&self, data: &ContactsData<'_>) -> ContactInput {
        let draft = data.get_draft();
        let before = self.open.as_deref().and_then(|id| self.book.record(id));
        ContactInput {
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
            addresses: before.as_ref().map(|r| r.addresses.clone()).unwrap_or_default(),
            birthday: None,
            birthday_changed: false,
            anniversary: None,
            anniversary_changed: false,
            reminders: None,
            note: draft.note.into(),
            photo: None,
            profile: None,
            prm: None,
        }
    }

    fn save(&mut self, data: &ContactsData<'_>) {
        let input = self.input(data);
        let named = [&input.given, &input.surname, &input.organization].iter().any(|t| !t.trim().is_empty());
        if !named && input.emails.is_empty() {
            data.set_error("Gib einen Namen, eine Firma oder eine E-Mail-Adresse ein.".into());
            return;
        }
        let id = match self.open.clone() {
            Some(id) => {
                if !self.book.update(&id, &input) {
                    data.set_error("Der Kontakt ließ sich nicht speichern.".into());
                    return;
                }
                id
            }
            None => self.book.create(&input),
        };
        self.open = Some(id.clone());
        data.set_fresh(false);
        self.refresh(data);
        let record = self.book.record(&id);
        self.fill(data, record.as_ref());
        data.set_notice("Gespeichert".into());
    }
}

/// What the editor cannot change yet, as lines below it.
fn extras(record: &ContactRecord) -> Vec<SharedString> {
    let mut lines = Vec::new();
    for address in &record.addresses {
        let parts = [&address.street, &address.postcode, &address.locality, &address.country];
        let text = parts.iter().filter(|p| !p.is_empty()).map(|p| p.as_str()).collect::<Vec<_>>().join(", ");
        if !text.is_empty() {
            lines.push(format!("Adresse: {text}").into());
        }
    }
    if let Some(birthday) = &record.birthday {
        lines.push(format!("Geburtstag: {}", german_date(birthday)).into());
    }
    lines
}

/// "1990-04-07" → "07.04.1990", "--04-07" → "07.04.".
fn german_date(date: &str) -> String {
    match date.rsplitn(3, '-').collect::<Vec<_>>().as_slice() {
        [day, month, year] if !year.trim_start_matches('-').is_empty() => format!("{day}.{month}.{year}"),
        [day, month, _] => format!("{day}.{month}."),
        _ => date.to_string(),
    }
}

/// Connects the page to the window.
pub fn attach(ui: &AppWindow, contacts: Contacts) {
    let state = Rc::new(RefCell::new(contacts));
    let data = ui.global::<ContactsData>();
    state.borrow_mut().refresh(&data);

    let weak = ui.as_weak();
    let with = move |f: &dyn Fn(&mut Contacts, &ContactsData<'_>)| {
        let Some(ui) = weak.upgrade() else { return };
        f(&mut state.borrow_mut(), &ui.global::<ContactsData>());
    };
    let with = Rc::new(with);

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
    data.on_delete(move || {
        with(&|c, d| {
            let Some(id) = c.open.take() else { return };
            c.book.delete(&id);
            d.set_fresh(false);
            c.refresh(d);
            c.fill(d, None);
            d.set_notice(SharedString::new());
        })
    });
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
        assert_eq!(extras(&leni), vec![SharedString::from("Geburtstag: 07.04.1994")]);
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
}
