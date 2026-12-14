//! Mail rules: what the server does with arriving mail, as one Sieve script per mailbox
//! (`Engine::mail_rules`, `save_mail_rules`, `validate_mail_rules`). The rules, their Sieve and
//! their checks come from `uwumail_core::sieve_rules`; this file maps them onto the dialog in
//! `ui/rules.slint` (the Tauri app's Settings → Rules).
//!
//! Without an engine (the demo) the script lives in memory, with a few made-up folders, so the
//! editor can be tried and pictured.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use uwumail_core::model::{Folder, FolderRole, MailRules};
use uwumail_core::sieve_rules::{
    LABEL_OPS, MailRule, ParsedRules, RULE_FIELDS, RULE_OPS, RuleAction, RuleCondition, RuleField, RuleMatch, RuleOp,
    RuleProblem, RuleSet, empty_rule_set, new_rule, parse_rules_script, rules_to_sieve, validate_rule,
};

use crate::engine::Online;
use crate::{ActionRow, AppWindow, ConditionRow, MenuEntry, RuleRow, RulesData};

const KINDS: [&str; 6] = ["move", "trash", "markRead", "flag", "label", "forward"];

/// A folder a rule can file into: its id, its path on the server and the name the page shows.
#[derive(Clone)]
struct Place {
    id: String,
    path: String,
    shown: String,
}

/// The labels of the mailbox: keyword and name.
type Labels = Vec<(String, String)>;

struct Loaded {
    parsed: ParsedRules,
    active: bool,
    other_active: Option<String>,
}

struct State {
    ui: slint::Weak<AppWindow>,
    online: Option<Arc<Online>>,
    /// The demo's script.
    demo: Option<String>,
    /// Mailboxes whose server keeps rules: id and name.
    accounts: Vec<(String, String)>,
    account: usize,
    loaded: Option<Loaded>,
    folders: Vec<Place>,
    trash: Option<Place>,
    labels: Labels,
    /// The rule in the editor, and where it stands in the list (`None`: new).
    draft: Option<(Option<usize>, MailRule)>,
    conditions: Rc<VecModel<ConditionRow>>,
    actions: Rc<VecModel<ActionRow>>,
    /// Problems show once saving was tried.
    tried: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(work: impl FnOnce(&mut State, &AppWindow) -> R) -> Option<R> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = state.as_mut()?;
        let ui = state.ui.upgrade()?;
        Some(work(state, &ui))
    })
}

fn entry(label: &str) -> MenuEntry {
    MenuEntry { label: label.into(), icon: Image::default(), danger: false, heading: false, disabled: false }
}

fn entries<'a>(labels: impl IntoIterator<Item = &'a str>) -> ModelRc<MenuEntry> {
    ModelRc::new(VecModel::from(labels.into_iter().map(entry).collect::<Vec<_>>()))
}

pub fn field_name(field: RuleField) -> &'static str {
    match field {
        RuleField::From => "Absender",
        RuleField::To => "An",
        RuleField::Cc => "Cc",
        RuleField::ToOrCc => "An oder Cc",
        RuleField::Subject => "Betreff",
        RuleField::ListId => "Mailingliste",
        RuleField::Label => "Label",
    }
}

pub fn op_name(op: RuleOp) -> &'static str {
    match op {
        RuleOp::Contains => "enthält",
        RuleOp::NotContains => "enthält nicht",
        RuleOp::Is => "ist",
        RuleOp::IsNot => "ist nicht",
        RuleOp::StartsWith => "beginnt mit",
        RuleOp::EndsWith => "endet mit",
    }
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "move" => "In Ordner verschieben",
        "trash" => "In den Papierkorb",
        "markRead" => "Als gelesen markieren",
        "flag" => "Markieren",
        "label" => "Label setzen",
        _ => "Weiterleiten",
    }
}

fn kind_of(action: &RuleAction) -> usize {
    match action {
        RuleAction::Move { .. } => 0,
        RuleAction::Trash { .. } => 1,
        RuleAction::MarkRead => 2,
        RuleAction::Flag => 3,
        RuleAction::Label { .. } => 4,
        RuleAction::Forward { .. } => 5,
    }
}

fn label_name<'a>(labels: &'a Labels, keyword: &'a str) -> &'a str {
    labels.iter().find(|(k, _)| k == keyword).map_or(keyword, |(_, name)| name.as_str())
}

/// One line on what a rule does: "Absender enthält „shop“ → nach Rechnungen, hört auf".
pub fn summary(rule: &MailRule, labels: &Labels) -> String {
    let joiner = if rule.match_kind == RuleMatch::All { " und " } else { " oder " };
    let when = if rule.conditions.is_empty() {
        "jede Mail".to_string()
    } else {
        rule.conditions
            .iter()
            .map(|c| match c.field {
                RuleField::Label if c.op == RuleOp::IsNot => {
                    format!("Label {} nicht gesetzt", label_name(labels, &c.value))
                }
                RuleField::Label => format!("Label {} gesetzt", label_name(labels, &c.value)),
                field => format!("{} {} „{}“", field_name(field), op_name(c.op), c.value),
            })
            .collect::<Vec<_>>()
            .join(joiner)
    };
    let mut then: Vec<String> = rule
        .actions
        .iter()
        .map(|action| match action {
            RuleAction::Move { mailbox_name, .. } => format!("nach {mailbox_name}"),
            RuleAction::Forward { address, .. } => format!("an {address} weiterleiten"),
            RuleAction::Label { keyword, name } => {
                format!("Label {}", if name.is_empty() { label_name(labels, keyword) } else { name })
            }
            other => kind_name(KINDS[kind_of(other)]).to_string(),
        })
        .collect();
    if rule.stop {
        then.push("hört auf".into());
    }
    format!("{when} → {}", then.join(", "))
}

/// The editor's sentence for a problem.
pub fn problem_text(problem: &RuleProblem) -> &'static str {
    match problem {
        RuleProblem::NoName => "Gib der Regel einen Namen.",
        RuleProblem::NoActions => "Füg mindestens eine Aktion hinzu.",
        RuleProblem::EmptyValue { .. } => "Gib den Text ein, nach dem gesucht wird.",
        RuleProblem::NoFolder { .. } => "Wähl einen Ordner.",
        RuleProblem::BadAddress { .. } => "Gib eine vollständige Adresse ein, z. B. name@example.org.",
        RuleProblem::NoLabel { .. } => "Wähle ein Label.",
        RuleProblem::TooManyForwards | RuleProblem::TooManyFolders => "Pro Regel ein Ordner und eine Weiterleitung.",
    }
}

fn problems(rule: &MailRule) -> String {
    let mut lines: Vec<&str> = validate_rule(rule).iter().map(problem_text).collect();
    lines.dedup();
    lines.join("\n")
}

fn role_name(role: FolderRole) -> &'static str {
    match role {
        FolderRole::Inbox => "Posteingang",
        FolderRole::Drafts => "Entwürfe",
        FolderRole::Sent => "Gesendet",
        FolderRole::Archive => "Archiv",
        FolderRole::Junk => "Spam",
        FolderRole::Trash => "Papierkorb",
    }
}

/// The folders a rule can move into ("Projekte/UwUMail" from their names, as the sidebar shows
/// them), and the trash.
fn places(folders: &[Folder]) -> (Vec<Place>, Option<Place>) {
    let shown = |folder: &Folder| {
        let mut parts = Vec::new();
        let mut current = Some(folder);
        // Guarded against a cycle a broken server could hand us.
        for _ in 0..64 {
            let Some(f) = current else { break };
            parts.push(f.role.map_or_else(|| f.name.clone(), |r| role_name(r).to_string()));
            current = f.parent_id.as_deref().and_then(|id| folders.iter().find(|p| p.id == id));
        }
        parts.reverse();
        parts.join("/")
    };
    let place = |f: &Folder| Place { id: f.id.clone(), path: f.path.clone(), shown: shown(f) };
    let trash = folders.iter().find(|f| f.role == Some(FolderRole::Trash)).map(place);
    let mut list: Vec<Place> =
        folders.iter().filter(|f| f.selectable && f.role != Some(FolderRole::Trash)).map(place).collect();
    list.sort_by_key(|p| p.shown.to_lowercase());
    (list, trash)
}

fn condition_row(condition: &RuleCondition, labels: &Labels) -> ConditionRow {
    let field = RULE_FIELDS.iter().position(|f| *f == condition.field).unwrap_or(0);
    let label_field = condition.field == RuleField::Label;
    let ops: &[RuleOp] = if label_field { &LABEL_OPS } else { &RULE_OPS };
    ConditionRow {
        field: field as i32,
        op: ops.iter().position(|o| *o == condition.op).unwrap_or(0) as i32,
        value: if label_field { SharedString::new() } else { condition.value.as_str().into() },
        label: labels.iter().position(|(k, _)| *k == condition.value).map_or(0, |i| i as i32 + 1),
    }
}

fn action_row(action: &RuleAction, folders: &[Place], labels: &Labels) -> ActionRow {
    let mut row =
        ActionRow { kind: kind_of(action) as i32, folder: 0, label: 0, address: SharedString::new(), keep: true };
    match action {
        RuleAction::Move { mailbox_id, .. } => {
            row.folder = folders.iter().position(|p| p.id == *mailbox_id).map_or(0, |i| i as i32 + 1);
        }
        RuleAction::Label { keyword, .. } => {
            row.label = labels.iter().position(|(k, _)| k == keyword).map_or(0, |i| i as i32 + 1);
        }
        RuleAction::Forward { address, keep_copy } => {
            row.address = address.as_str().into();
            row.keep = *keep_copy;
        }
        _ => {}
    }
    row
}

/// The condition a row says, keeping the old value where the row has no answer for it.
fn condition_of(row: &ConditionRow, old: &RuleCondition, labels: &Labels) -> RuleCondition {
    let field = RULE_FIELDS.get(row.field as usize).copied().unwrap_or(RuleField::From);
    if field == RuleField::Label {
        let op = LABEL_OPS.get(row.op as usize).copied().unwrap_or(RuleOp::Is);
        let value = match (row.label as usize).checked_sub(1).and_then(|i| labels.get(i)) {
            Some((keyword, _)) => keyword.clone(),
            None if old.field == RuleField::Label => old.value.clone(),
            None => labels.first().map(|(k, _)| k.clone()).unwrap_or_default(),
        };
        return RuleCondition { field, op, value };
    }
    let op = RULE_OPS.get(row.op as usize).copied().unwrap_or(RuleOp::Contains);
    let value = if old.field == RuleField::Label && field != old.field { String::new() } else { row.value.to_string() };
    RuleCondition { field, op, value }
}

fn action_of(
    row: &ActionRow,
    old: Option<&RuleAction>,
    folders: &[Place],
    trash: Option<&Place>,
    labels: &Labels,
) -> RuleAction {
    let same = |kind: usize| old.is_some_and(|o| kind_of(o) == kind);
    match row.kind {
        0 => match (row.folder as usize).checked_sub(1).and_then(|i| folders.get(i)) {
            Some(p) => RuleAction::Move { mailbox_id: p.id.clone(), mailbox_name: p.path.clone() },
            // A folder that is gone stays until another is chosen.
            None if same(0) => old.cloned().expect("same kind"),
            None => RuleAction::Move { mailbox_id: String::new(), mailbox_name: String::new() },
        },
        1 => RuleAction::Trash {
            mailbox_id: trash.map(|t| t.id.clone()).unwrap_or_default(),
            mailbox_name: trash.map(|t| t.path.clone()).unwrap_or_default(),
        },
        2 => RuleAction::MarkRead,
        3 => RuleAction::Flag,
        4 => match (row.label as usize).checked_sub(1).and_then(|i| labels.get(i)) {
            Some((keyword, name)) => RuleAction::Label { keyword: keyword.clone(), name: name.clone() },
            None if same(4) => old.cloned().expect("same kind"),
            None => RuleAction::Label { keyword: String::new(), name: String::new() },
        },
        _ => RuleAction::Forward { address: row.address.trim().to_string(), keep_copy: row.keep },
    }
}

impl State {
    fn set(&self) -> Option<&RuleSet> {
        match &self.loaded.as_ref()?.parsed {
            ParsedRules::Rules { set } => Some(set),
            ParsedRules::Foreign { .. } => None,
        }
    }

    fn account_id(&self) -> Option<String> {
        self.accounts.get(self.account).map(|(id, _)| id.clone())
    }

    fn say(&self, ui: &AppWindow, text: &str, tone: i32) {
        let data = ui.global::<RulesData>();
        data.set_status(text.into());
        data.set_status_tone(tone);
    }

    fn show(&self, ui: &AppWindow) {
        let data = ui.global::<RulesData>();
        data.set_accounts(entries(self.accounts.iter().map(|(_, name)| name.as_str())));
        data.set_account(self.account as i32);
        let Some(loaded) = &self.loaded else {
            data.set_mode(0);
            return;
        };
        let (notice, action, locked) = match (&loaded.other_active, loaded.active) {
            (Some(name), _) => (
                if name.is_empty() {
                    "Gerade sortiert ein anderes Filterskript deine Mails auf dem Server. Wenn du hier Regeln speicherst, wird es abgeschaltet.".to_string()
                } else {
                    format!(
                        "Gerade sortiert ein anderes Filterskript, „{name}“, deine Mails auf dem Server. Wenn du hier Regeln speicherst, wird es abgeschaltet."
                    )
                },
                "Stattdessen diese Regeln nutzen",
                true,
            ),
            (None, false) => {
                ("Diese Regeln sind auf dem Server gerade ausgeschaltet.".to_string(), "Einschalten", false)
            }
            (None, true) => (String::new(), "", false),
        };
        data.set_notice(notice.into());
        data.set_notice_action(action.into());
        data.set_locked(locked);
        if let Some((at, rule)) = &self.draft {
            data.set_mode(3);
            data.set_ed_new(at.is_none());
            let count = self.set().map_or(0, |s| s.rules.len());
            data.set_ed_first(*at == Some(0));
            data.set_ed_last(at.is_some_and(|i| i + 1 >= count));
            data.set_problems(if self.tried { problems(rule).into() } else { SharedString::new() });
            return;
        }
        match &loaded.parsed {
            ParsedRules::Rules { set } => {
                data.set_mode(1);
                let rows: Vec<RuleRow> = set
                    .rules
                    .iter()
                    .map(|r| RuleRow {
                        title: r.name.as_str().into(),
                        summary: summary(r, &self.labels).into(),
                        enabled: r.enabled,
                    })
                    .collect();
                data.set_rules(ModelRc::new(VecModel::from(rows)));
            }
            ParsedRules::Foreign { text } => {
                data.set_mode(2);
                data.set_script(text.as_str().into());
            }
        }
    }

    /// Puts `rule` into the editor.
    fn edit(&mut self, ui: &AppWindow, at: Option<usize>, rule: MailRule) {
        let data = ui.global::<RulesData>();
        data.set_ed_name(rule.name.as_str().into());
        data.set_ed_enabled(rule.enabled);
        data.set_ed_stop(rule.stop);
        data.set_ed_match(i32::from(rule.match_kind == RuleMatch::Any));
        self.conditions =
            Rc::new(VecModel::from(rule.conditions.iter().map(|c| condition_row(c, &self.labels)).collect::<Vec<_>>()));
        self.actions = Rc::new(VecModel::from(
            rule.actions.iter().map(|a| action_row(a, &self.folders, &self.labels)).collect::<Vec<_>>(),
        ));
        data.set_conditions(self.conditions.clone().into());
        data.set_actions(self.actions.clone().into());
        self.tried = false;
        self.draft = Some((at, rule));
        self.say(ui, "", 0);
        self.show(ui);
    }

    /// The editor's fields that are not rows, into the draft.
    fn take_fields(&mut self, ui: &AppWindow) {
        let data = ui.global::<RulesData>();
        if let Some((_, rule)) = &mut self.draft {
            rule.name = data.get_ed_name().to_string();
            rule.enabled = data.get_ed_enabled();
            rule.stop = data.get_ed_stop();
            rule.match_kind = if data.get_ed_match() == 1 { RuleMatch::Any } else { RuleMatch::All };
        }
    }

    fn option_lists(&self, ui: &AppWindow) {
        let data = ui.global::<RulesData>();
        data.set_fields(entries(RULE_FIELDS.iter().map(|f| field_name(*f))));
        data.set_ops(entries(RULE_OPS.iter().map(|o| op_name(*o))));
        data.set_label_ops(entries(["ist gesetzt", "ist nicht gesetzt"]));
        data.set_kinds(entries(KINDS.iter().map(|k| kind_name(k))));
        data.set_folders(entries(
            std::iter::once("Ordner wählen").chain(self.folders.iter().map(|p| p.shown.as_str())),
        ));
        data.set_labels(entries(std::iter::once("Label wählen").chain(self.labels.iter().map(|(_, n)| n.as_str()))));
    }
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    let demo = online.is_none().then(demo_script);
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            ui: ui.as_weak(),
            online,
            demo,
            accounts: Vec::new(),
            account: 0,
            loaded: None,
            folders: Vec::new(),
            trash: None,
            labels: Vec::new(),
            draft: None,
            conditions: Rc::new(VecModel::default()),
            actions: Rc::new(VecModel::default()),
            tried: false,
        })
    });
    let data = ui.global::<RulesData>();
    data.on_account_chosen(|index| {
        with(|s, ui| {
            s.account = index.max(0) as usize;
            s.draft = None;
            load(s, ui);
        });
    });
    data.on_new_rule(|| {
        with(|s, ui| {
            let mut rule = new_rule();
            rule.actions.clear();
            s.edit(ui, None, rule)
        });
    });
    data.on_edit(|index| {
        with(|s, ui| {
            if let Some(rule) = s.set().and_then(|set| set.rules.get(index as usize)).cloned() {
                s.edit(ui, Some(index as usize), rule);
            }
        });
    });
    data.on_cancel(|| {
        with(|s, ui| {
            s.draft = None;
            s.show(ui);
        });
    });
    data.on_condition_changed(|index, row| {
        with(|s, _| {
            let Some((_, rule)) = &mut s.draft else { return };
            let Some(old) = rule.conditions.get_mut(index as usize) else { return };
            *old = condition_of(&row, old, &s.labels);
            // The row as the rule now has it (a label field has other comparisons).
            let fresh = condition_row(old, &s.labels);
            if fresh != row {
                s.conditions.set_row_data(index as usize, fresh);
            }
        });
    });
    data.on_condition_added(|| {
        with(|s, ui| {
            let Some((_, rule)) = &mut s.draft else { return };
            let condition = RuleCondition { field: RuleField::From, op: RuleOp::Contains, value: String::new() };
            s.conditions.push(condition_row(&condition, &s.labels));
            rule.conditions.push(condition);
            s.show(ui);
        });
    });
    data.on_condition_removed(|index| {
        with(|s, ui| {
            let Some((_, rule)) = &mut s.draft else { return };
            if (index as usize) < rule.conditions.len() {
                rule.conditions.remove(index as usize);
                s.conditions.remove(index as usize);
                s.show(ui);
            }
        });
    });
    data.on_action_changed(|index, row| {
        with(|s, _| {
            let Some((_, rule)) = &mut s.draft else { return };
            let Some(old) = rule.actions.get_mut(index as usize) else { return };
            *old = action_of(&row, Some(old), &s.folders, s.trash.as_ref(), &s.labels);
            let fresh = action_row(old, &s.folders, &s.labels);
            // The forward address stays as typed (spaces and all) while it is typed.
            if fresh.kind != row.kind || fresh.folder != row.folder || fresh.label != row.label {
                s.actions.set_row_data(index as usize, ActionRow { address: row.address.clone(), ..fresh });
            }
        });
    });
    data.on_action_added(|| {
        with(|s, ui| {
            let Some((_, rule)) = &mut s.draft else { return };
            // The first kind the rule doesn't have yet.
            let kind = (0..KINDS.len()).find(|k| !rule.actions.iter().any(|a| kind_of(a) == *k)).unwrap_or(2);
            let row = ActionRow { kind: kind as i32, folder: 0, label: 0, address: SharedString::new(), keep: true };
            let action = action_of(&row, None, &s.folders, s.trash.as_ref(), &s.labels);
            s.actions.push(action_row(&action, &s.folders, &s.labels));
            rule.actions.push(action);
            s.show(ui);
        });
    });
    data.on_action_removed(|index| {
        with(|s, ui| {
            let Some((_, rule)) = &mut s.draft else { return };
            if (index as usize) < rule.actions.len() {
                rule.actions.remove(index as usize);
                s.actions.remove(index as usize);
                s.show(ui);
            }
        });
    });
    data.on_save(|| {
        with(|s, ui| {
            s.take_fields(ui);
            s.tried = true;
            let Some((at, rule)) = s.draft.clone() else { return };
            if !validate_rule(&rule).is_empty() {
                return s.show(ui);
            }
            let mut set = s.set().cloned().unwrap_or_else(empty_rule_set);
            match at {
                Some(i) if i < set.rules.len() => set.rules[i] = rule,
                _ => set.rules.push(rule),
            }
            save(s, ui, rules_to_sieve(&set), ParsedRules::Rules { set }, "Regel gespeichert");
        });
    });
    data.on_remove(|| {
        with(|s, ui| {
            let Some((Some(at), rule)) = s.draft.clone() else { return };
            let Some(mut set) = s.set().cloned() else { return };
            if at < set.rules.len() {
                set.rules.remove(at);
            }
            let said = format!("Regel „{}“ gelöscht", rule.name);
            save(s, ui, rules_to_sieve(&set), ParsedRules::Rules { set }, &said);
        });
    });
    data.on_shift(|by| {
        with(|s, ui| {
            s.take_fields(ui);
            let Some((Some(at), _)) = s.draft.clone() else { return };
            let Some(mut set) = s.set().cloned() else { return };
            let to = at as i64 + i64::from(by);
            if !(0..set.rules.len() as i64).contains(&to) {
                return;
            }
            set.rules.swap(at, to as usize);
            if let Some((place, _)) = &mut s.draft {
                *place = Some(to as usize);
            }
            save(s, ui, rules_to_sieve(&set), ParsedRules::Rules { set }, "Reihenfolge gespeichert");
        });
    });
    data.on_notice_acted(|| {
        with(|s, ui| {
            // Saving what is there switches it on (and the other script off).
            let script = match &s.loaded.as_ref().map(|l| &l.parsed) {
                Some(ParsedRules::Rules { set }) => rules_to_sieve(set),
                Some(ParsedRules::Foreign { text }) => text.clone(),
                None => return,
            };
            let parsed = parse_rules_script(&script);
            save(s, ui, script, parsed, "Die Regeln sind eingeschaltet.");
        });
    });
    data.on_check_script(|| {
        with(|s, ui| {
            let script = ui.global::<RulesData>().get_script().to_string();
            check(s, ui, script);
        });
    });
    data.on_save_script(|| {
        with(|s, ui| {
            let script = ui.global::<RulesData>().get_script().to_string();
            let parsed = parse_rules_script(&script);
            save(s, ui, script, parsed, "Gespeichert");
        });
    });
    data.on_replace_script(|| {
        with(|s, ui| {
            let set = empty_rule_set();
            save(s, ui, rules_to_sieve(&set), ParsedRules::Rules { set }, "Gespeichert");
        });
    });
}

/// Opens the dialog and reads the rules again.
pub fn open(ui: &AppWindow) {
    ui.global::<RulesData>().set_open(true);
    with(|s, ui| {
        s.draft = None;
        s.say(ui, "Regeln werden geladen …", 0);
        s.loaded = None;
        s.show(ui);
        let Some(online) = s.online.clone() else {
            s.accounts = vec![("demo".into(), "Demo".into())];
            return load(s, ui);
        };
        let engine = online.engine.clone();
        online.run(
            async move {
                let ids = engine.rule_accounts().await?;
                let accounts = engine.list_accounts()?;
                Ok::<_, uwumail_core::Error>(
                    ids.into_iter()
                        .map(|id| {
                            let name = accounts.iter().find(|a| a.id == id).map_or(id.clone(), |a| a.email.clone());
                            (id, name)
                        })
                        .collect::<Vec<_>>(),
                )
            },
            move |found| {
                with(|s, ui| match found {
                    Ok(accounts) if accounts.is_empty() => {
                        s.accounts.clear();
                        s.say(ui, "Keins deiner Postfächer liegt auf einem Server, der Mail-Regeln speichert.", 0);
                        s.show(ui);
                    }
                    Ok(accounts) => {
                        s.account = s.account.min(accounts.len() - 1);
                        s.accounts = accounts;
                        load(s, ui);
                    }
                    Err(err) => {
                        s.say(ui, &format!("Die Regeln konnten nicht geladen werden. {}", err.message), 2);
                        s.show(ui);
                    }
                });
            },
        );
    });
}

/// Reads the rules, folders and labels of the chosen mailbox.
fn load(s: &mut State, ui: &AppWindow) {
    s.loaded = None;
    s.say(ui, "Regeln werden geladen …", 0);
    s.show(ui);
    let Some(account) = s.account_id() else { return };
    let Some(online) = s.online.clone() else {
        let (folders, trash) = places(&demo_folders());
        s.folders = folders;
        s.trash = trash;
        s.labels = vec![("rechnung".into(), "Rechnung".into()), ("familie".into(), "Familie".into())];
        let script = s.demo.clone().unwrap_or_default();
        return loaded(s, ui, Ok((MailRules { script: Some(script), active: true, other_active: None }, Vec::new())));
    };
    let (folders, trash) = places(&online.engine.list_folders(Some(&account)).unwrap_or_default());
    s.folders = folders;
    s.trash = trash;
    let engine = online.engine.clone();
    let asked = account.clone();
    online.run(
        async move {
            let rules = engine.mail_rules(Some(&account)).await?;
            // Labels live on the account's server (its scope has the account's id).
            let labels = engine.assist_labels(&account, Some("de")).await.ok();
            let labels = labels
                .as_ref()
                .and_then(|v| v.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|l| {
                            Some((l.get("keyword")?.as_str()?.to_string(), l.get("name")?.as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok((rules, labels))
        },
        move |result| {
            // Another mailbox was chosen meanwhile: its own load answers.
            with(|s, ui| {
                if s.account_id().as_deref() == Some(asked.as_str()) {
                    loaded(s, ui, result)
                }
            });
        },
    );
}

fn loaded(s: &mut State, ui: &AppWindow, result: uwumail_core::Result<(MailRules, Labels)>) {
    match result {
        Ok((rules, labels)) => {
            if !labels.is_empty() {
                s.labels = labels;
            }
            s.loaded = Some(Loaded {
                parsed: rules
                    .script
                    .as_deref()
                    .map_or_else(|| ParsedRules::Rules { set: empty_rule_set() }, parse_rules_script),
                // A mailbox without a script has nothing switched off.
                active: rules.active || rules.script.is_none(),
                other_active: rules.other_active,
            });
            s.option_lists(ui);
            s.say(ui, "", 0);
        }
        Err(err) => s.say(ui, &format!("Die Regeln konnten nicht geladen werden. {}", err.message), 2),
    }
    s.show(ui);
}

/// Checks the script with the server, stores it and switches it on.
fn save(s: &mut State, ui: &AppWindow, script: String, parsed: ParsedRules, said: &str) {
    let Some(account) = s.account_id() else { return };
    let said = said.to_string();
    let Some(online) = s.online.clone() else {
        s.demo = Some(script);
        return saved(s, ui, Ok(None), parsed, &said);
    };
    ui.global::<RulesData>().set_busy(true);
    let engine = online.engine.clone();
    let asked = account.clone();
    online.run(
        async move {
            if let Some(problem) = engine.validate_mail_rules(&script, Some(&account)).await? {
                return Ok(Some(problem));
            }
            engine.save_mail_rules(&script, Some(&account)).await?;
            Ok(None)
        },
        move |result| {
            with(|s, ui| {
                if s.account_id().as_deref() == Some(asked.as_str()) {
                    saved(s, ui, result, parsed, &said)
                } else {
                    // Saved for the mailbox shown before: don't show its rules for this one.
                    ui.global::<RulesData>().set_busy(false);
                }
            });
        },
    );
}

fn saved(s: &mut State, ui: &AppWindow, result: uwumail_core::Result<Option<String>>, parsed: ParsedRules, said: &str) {
    ui.global::<RulesData>().set_busy(false);
    match result {
        Ok(None) => {
            s.loaded = Some(Loaded { parsed, active: true, other_active: None });
            s.draft = None;
            s.say(ui, said, 3);
        }
        Ok(Some(problem)) => s.say(ui, &format!("Der Server nimmt diese Regeln nicht an: {problem}"), 2),
        Err(err) => s.say(ui, &format!("Die Regeln konnten nicht gespeichert werden. {}", err.message), 2),
    }
    s.show(ui);
}

/// Asks the server whether it takes the script.
fn check(s: &mut State, ui: &AppWindow, script: String) {
    let Some(account) = s.account_id() else { return };
    let Some(online) = s.online.clone() else {
        return s.say(ui, "Der Server nimmt diese Regeln an.", 3);
    };
    ui.global::<RulesData>().set_busy(true);
    let engine = online.engine.clone();
    online.run(async move { engine.validate_mail_rules(&script, Some(&account)).await }, |result| {
        with(|s, ui| {
            ui.global::<RulesData>().set_busy(false);
            match result {
                Ok(None) => s.say(ui, "Der Server nimmt diese Regeln an.", 3),
                Ok(Some(problem)) => s.say(ui, &format!("Der Server nimmt diese Regeln nicht an: {problem}"), 2),
                Err(err) => s.say(ui, &err.message, 2),
            }
        });
    });
}

fn demo_folders() -> Vec<Folder> {
    let folder = |id: &str, name: &str, role: Option<FolderRole>| Folder {
        id: id.into(),
        account_id: "demo".into(),
        name: name.into(),
        path: name.into(),
        role,
        parent_id: None,
        selectable: true,
        unread: 0,
        total: 0,
    };
    vec![
        folder("inbox", "INBOX", Some(FolderRole::Inbox)),
        folder("rechnungen", "Rechnungen", None),
        folder("newsletter", "Newsletter", None),
        folder("trash", "Trash", Some(FolderRole::Trash)),
    ]
}

fn demo_script() -> String {
    let rule = |name: &str, field, value: &str, actions| MailRule {
        name: name.into(),
        conditions: vec![RuleCondition { field, op: RuleOp::Contains, value: value.into() }],
        actions,
        ..new_rule()
    };
    let set = RuleSet {
        v: 1,
        rules: vec![
            rule(
                "Rechnungen",
                RuleField::Subject,
                "Rechnung",
                vec![RuleAction::Move { mailbox_id: "rechnungen".into(), mailbox_name: "Rechnungen".into() }],
            ),
            MailRule {
                stop: true,
                ..rule(
                    "Newsletter",
                    RuleField::ListId,
                    "news",
                    vec![
                        RuleAction::MarkRead,
                        RuleAction::Move { mailbox_id: "newsletter".into(), mailbox_name: "Newsletter".into() },
                    ],
                )
            },
        ],
    };
    rules_to_sieve(&set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_says_what_a_rule_does() {
        let labels: Labels = vec![("rechnung".into(), "Rechnung".into())];
        let mut rule = new_rule();
        rule.conditions = vec![
            RuleCondition { field: RuleField::From, op: RuleOp::Contains, value: "shop".into() },
            RuleCondition { field: RuleField::Label, op: RuleOp::IsNot, value: "rechnung".into() },
        ];
        rule.actions = vec![
            RuleAction::Move { mailbox_id: "1".into(), mailbox_name: "Shop".into() },
            RuleAction::Forward { address: "a@example.org".into(), keep_copy: true },
        ];
        rule.stop = true;
        assert_eq!(
            summary(&rule, &labels),
            "Absender enthält „shop“ und Label Rechnung nicht gesetzt → nach Shop, an a@example.org weiterleiten, hört auf"
        );
        rule.conditions.clear();
        rule.actions = vec![RuleAction::MarkRead];
        rule.stop = false;
        assert_eq!(summary(&rule, &labels), "jede Mail → Als gelesen markieren");
    }

    #[test]
    fn rows_and_rules_go_both_ways() {
        let (folders, trash) = places(&demo_folders());
        assert_eq!(
            folders.iter().map(|p| p.shown.as_str()).collect::<Vec<_>>(),
            ["Newsletter", "Posteingang", "Rechnungen"]
        );
        assert_eq!(trash.as_ref().map(|t| t.id.as_str()), Some("trash"));
        let labels: Labels = vec![("rechnung".into(), "Rechnung".into())];

        let moved = RuleAction::Move { mailbox_id: "rechnungen".into(), mailbox_name: "Rechnungen".into() };
        let row = action_row(&moved, &folders, &labels);
        assert_eq!((row.kind, row.folder), (0, 3));
        assert_eq!(action_of(&row, Some(&moved), &folders, trash.as_ref(), &labels), moved);
        // To the trash: the account's trash folder.
        let row = ActionRow { kind: 1, ..row };
        assert!(matches!(action_of(&row, Some(&moved), &folders, trash.as_ref(), &labels),
            RuleAction::Trash { mailbox_id, .. } if mailbox_id == "trash"));
        // A folder that is gone stays until another is chosen.
        let gone = RuleAction::Move { mailbox_id: "x".into(), mailbox_name: "Alt".into() };
        let row = action_row(&gone, &folders, &labels);
        assert_eq!(row.folder, 0);
        assert_eq!(action_of(&row, Some(&gone), &folders, trash.as_ref(), &labels), gone);

        // A condition turned into a label one takes the first label and its comparisons.
        let old = RuleCondition { field: RuleField::Subject, op: RuleOp::Contains, value: "x".into() };
        let row = ConditionRow { field: 6, op: 0, value: "x".into(), label: 0 };
        let label = condition_of(&row, &old, &labels);
        assert_eq!((label.field, label.op, label.value.as_str()), (RuleField::Label, RuleOp::Is, "rechnung"));
        assert_eq!(condition_row(&label, &labels).label, 1);
        let back = condition_of(&ConditionRow { field: 0, op: 1, value: "".into(), label: 1 }, &label, &labels);
        assert_eq!((back.field, back.op, back.value.as_str()), (RuleField::From, RuleOp::NotContains, ""));
    }

    #[test]
    fn the_demo_script_reads_back_as_rules() {
        let ParsedRules::Rules { set } = parse_rules_script(&demo_script()) else { panic!("foreign") };
        assert_eq!(set.rules.len(), 2);
        assert!(set.rules.iter().all(|r| validate_rule(r).is_empty()));
        assert_eq!(problem_text(&RuleProblem::NoName), "Gib der Regel einen Namen.");
    }
}
