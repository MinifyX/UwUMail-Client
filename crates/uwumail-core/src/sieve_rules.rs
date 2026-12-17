//! Mail rules as a Sieve script (RFC 5228), shared with the UwUMail app and webmail.
//!
//! The rules live on the server as one script named "UwUMail" ([`crate::jmap_sieve`] carries it).
//! Its second line carries the rules as JSON, so the editor can read them back; the Sieve below it
//! is generated from that JSON. When the Sieve no longer matches what the JSON would generate,
//! somebody edited the script elsewhere (ManageSieve, another client), and the interface switches
//! to showing the text instead of guessing what the edit meant.
//!
//! Byte for byte what apps/desktop/src/lib/sieveRules.ts writes and reads, so a script saved by
//! either side reads back as rules on the other.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One rule: when its conditions hold, its actions run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    /// Random and stable, for lists and editing.
    pub id: String,
    /// User-visible; newlines are stripped.
    pub name: String,
    /// Disabled rules stay in the JSON but are not emitted as Sieve.
    pub enabled: bool,
    #[serde(rename = "match")]
    pub match_kind: RuleMatch,
    /// Empty: the rule applies to every message.
    pub conditions: Vec<RuleCondition>,
    /// At least one.
    pub actions: Vec<RuleAction>,
    /// Don't apply further rules.
    pub stop: bool,
}

/// Whether every condition must hold, or one is enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleMatch {
    All,
    Any,
}

/// What a condition looks at. `Label` asks whether the message carries a label's keyword (only
/// `Is` and `IsNot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleField {
    From,
    To,
    Cc,
    ToOrCc,
    Subject,
    ListId,
    Label,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleOp {
    Contains,
    NotContains,
    Is,
    IsNot,
    StartsWith,
    EndsWith,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleCondition {
    pub field: RuleField,
    pub op: RuleOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RuleAction {
    /// `mailbox_name` is the full path, "/"-separated.
    Move {
        mailbox_id: String,
        mailbox_name: String,
    },
    MarkRead,
    Flag,
    Trash {
        mailbox_id: String,
        mailbox_name: String,
    },
    Forward {
        address: String,
        keep_copy: bool,
    },
    /// Puts a label on: its keyword as a flag; `name` is only shown.
    Label {
        keyword: String,
        name: String,
    },
}

/// The rules as stored; `v` is always 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub v: u8,
    pub rules: Vec<MailRule>,
}

/// Something that keeps a rule from being saved; indexes count conditions or actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RuleProblem {
    NoName,
    NoActions,
    EmptyValue { condition: usize },
    NoFolder { action: usize },
    BadAddress { action: usize },
    NoLabel { action: usize },
    TooManyForwards,
    TooManyFolders,
}

/// A script read back: the rules, or text written or changed by something else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ParsedRules {
    Rules { set: RuleSet },
    Foreign { text: String },
}

pub const RULE_FIELDS: [RuleField; 7] = [
    RuleField::From,
    RuleField::To,
    RuleField::Cc,
    RuleField::ToOrCc,
    RuleField::Subject,
    RuleField::ListId,
    RuleField::Label,
];
/// What a label condition may ask: has it, or hasn't it.
pub const LABEL_OPS: [RuleOp; 2] = [RuleOp::Is, RuleOp::IsNot];
pub const RULE_OPS: [RuleOp; 6] =
    [RuleOp::Contains, RuleOp::NotContains, RuleOp::Is, RuleOp::IsNot, RuleOp::StartsWith, RuleOp::EndsWith];

const HEADER: &str =
    "# Mail rules managed by UwUMail. Edit them in UwUMail; edits made elsewhere switch UwUMail to text mode.";
const DATA_PREFIX: &str = "# uwumail-rules: ";

impl RuleField {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "from" => Self::From,
            "to" => Self::To,
            "cc" => Self::Cc,
            "toOrCc" => Self::ToOrCc,
            "subject" => Self::Subject,
            "listId" => Self::ListId,
            "label" => Self::Label,
            _ => return None,
        })
    }

    fn header(self) -> &'static str {
        match self {
            Self::From => "\"from\"",
            Self::To => "\"to\"",
            Self::Cc => "\"cc\"",
            Self::ToOrCc => "[\"to\", \"cc\"]",
            Self::Subject => "\"subject\"",
            Self::ListId => "\"list-id\"",
            Self::Label => "",
        }
    }

    /// Fields holding addresses: "is", "starts with" and "ends with" look at the bare address
    /// (`address :all`), since the header's display name and angle brackets would stand in the
    /// way of `"*@shop.example"`. "contains" searches the whole header, names included.
    fn is_address(self) -> bool {
        matches!(self, Self::From | Self::To | Self::Cc | Self::ToOrCc)
    }
}

impl RuleOp {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "contains" => Self::Contains,
            "notContains" => Self::NotContains,
            "is" => Self::Is,
            "isNot" => Self::IsNot,
            "startsWith" => Self::StartsWith,
            "endsWith" => Self::EndsWith,
            _ => return None,
        })
    }
}

/// A keyword as a flag can carry it: what the server makes of a label's name.
pub fn is_label_keyword(keyword: &str) -> bool {
    (1..=64).contains(&keyword.len())
        && keyword.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn empty_rule_set() -> RuleSet {
    RuleSet { v: 1, rules: Vec::new() }
}

/// 16 random hex digits.
fn random_id() -> String {
    uuid::Uuid::new_v4().as_bytes()[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A fresh rule for the editor, with a random id.
pub fn new_rule() -> MailRule {
    MailRule {
        id: random_id(),
        name: String::new(),
        enabled: true,
        match_kind: RuleMatch::All,
        conditions: vec![RuleCondition { field: RuleField::From, op: RuleOp::Contains, value: String::new() }],
        actions: Vec::new(),
        stop: false,
    }
}

/// Whitespace as JavaScript's `trim` sees it.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// Line breaks (and other control characters but tab) would end a comment or break a string.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\u{0}'..='\u{8}' | '\u{a}'..='\u{1f}' | '\u{7f}')).collect()
}

/// A Sieve quoted string.
fn quote(text: &str) -> String {
    format!("\"{}\"", clean(text).replace('\\', "\\\\").replace('"', "\\\""))
}

/// Wildcards in a value compared with `:matches` are meant literally.
fn literal_pattern(text: &str) -> String {
    let mut out = String::new();
    for c in clean(text).chars() {
        if matches!(c, '\\' | '*' | '?') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Forward addresses: one plain mailbox, nothing a header or the Sieve string could misread.
pub fn is_forward_address(address: &str) -> bool {
    let trimmed = js_trim(address);
    if trimmed.encode_utf16().count() > 254 {
        return false;
    }
    let plain = |part: &str| {
        !part.is_empty()
            && part.chars().all(|c| {
                !is_js_space(c) && !matches!(c, '@' | '"' | '\\' | '<' | '>' | '(' | ')' | ',' | ';' | ':' | '[' | ']')
            })
    };
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    // The domain needs a dot with something on both sides; the parts may hold more dots.
    plain(local) && plain(domain) && domain.char_indices().any(|(i, c)| c == '.' && i > 0 && i + 1 < domain.len())
}

/// Everything that keeps `rule` from being saved, in the order the editor lists it.
pub fn validate_rule(rule: &MailRule) -> Vec<RuleProblem> {
    let mut problems = Vec::new();
    if js_trim(&clean(&rule.name)).is_empty() {
        problems.push(RuleProblem::NoName);
    }
    for (index, condition) in rule.conditions.iter().enumerate() {
        let value = clean(&condition.value);
        let value = js_trim(&value);
        if value.is_empty() || (condition.field == RuleField::Label && !is_label_keyword(value)) {
            problems.push(RuleProblem::EmptyValue { condition: index });
        }
    }
    if rule.actions.is_empty() {
        problems.push(RuleProblem::NoActions);
    }
    let mut forwards = 0;
    let mut folders = 0;
    for (index, action) in rule.actions.iter().enumerate() {
        match action {
            RuleAction::Move { mailbox_id, .. } | RuleAction::Trash { mailbox_id, .. } => {
                folders += 1;
                if mailbox_id.is_empty() {
                    problems.push(RuleProblem::NoFolder { action: index });
                }
            }
            RuleAction::Forward { address, .. } => {
                forwards += 1;
                if !is_forward_address(address) {
                    problems.push(RuleProblem::BadAddress { action: index });
                }
            }
            RuleAction::Label { keyword, .. } if !is_label_keyword(keyword) => {
                problems.push(RuleProblem::NoLabel { action: index });
            }
            _ => {}
        }
    }
    // The server sends at most one redirect per message, and one mail should land in one folder.
    if forwards > 1 {
        problems.push(RuleProblem::TooManyForwards);
    }
    if folders > 1 {
        problems.push(RuleProblem::TooManyFolders);
    }
    problems
}

/// The Sieve test of one condition.
fn test(condition: &RuleCondition) -> String {
    let header = condition.field.header();
    let value = js_trim(&condition.value);
    if condition.field == RuleField::Label {
        // Labels the server set without AI before the rules ran come as X-UwUMail-Label headers
        // (the server removes such headers that came with the mail); ones an earlier rule set are
        // flags.
        let has = format!("anyof (header :is \"X-UwUMail-Label\" {0}, hasflag {0})", quote(value));
        return if condition.op == RuleOp::IsNot { format!("not {has}") } else { has };
    }
    let address = condition.field.is_address();
    let positive = match condition.op {
        RuleOp::Contains | RuleOp::NotContains => format!("header :contains {header} {}", quote(value)),
        RuleOp::Is | RuleOp::IsNot if address => format!("address :is :all {header} {}", quote(value)),
        RuleOp::Is | RuleOp::IsNot => format!("header :is {header} {}", quote(value)),
        RuleOp::StartsWith | RuleOp::EndsWith => {
            let pattern = if condition.op == RuleOp::StartsWith {
                format!("{}*", literal_pattern(value))
            } else {
                format!("*{}", literal_pattern(value))
            };
            if address {
                format!("address :matches :all {header} {}", quote(&pattern))
            } else {
                format!("header :matches {header} {}", quote(&pattern))
            }
        }
    };
    if matches!(condition.op, RuleOp::NotContains | RuleOp::IsNot) { format!("not {positive}") } else { positive }
}

fn rule_to_sieve(rule: &MailRule) -> String {
    let condition = if rule.conditions.is_empty() {
        "true".to_string()
    } else {
        let all = rule.conditions.iter().map(test).collect::<Vec<_>>().join(", ");
        format!("{} ({all})", if rule.match_kind == RuleMatch::Any { "anyof" } else { "allof" })
    };
    let mut lines = Vec::new();
    if rule.actions.iter().any(|action| matches!(action, RuleAction::MarkRead)) {
        lines.push("addflag \"\\\\Seen\";".to_string());
    }
    if rule.actions.iter().any(|action| matches!(action, RuleAction::Flag)) {
        lines.push("addflag \"\\\\Flagged\";".to_string());
    }
    for action in &rule.actions {
        if let RuleAction::Label { keyword, .. } = action {
            lines.push(format!("addflag {};", quote(js_trim(keyword))));
        }
    }
    for action in &rule.actions {
        if let RuleAction::Forward { address, keep_copy } = action {
            lines.push(format!("redirect {}{};", if *keep_copy { ":copy " } else { "" }, quote(js_trim(address))));
        }
    }
    for action in &rule.actions {
        if let RuleAction::Move { mailbox_id, mailbox_name } | RuleAction::Trash { mailbox_id, mailbox_name } = action {
            lines.push(format!("fileinto :mailboxid {} {};", quote(mailbox_id), quote(mailbox_name)));
        }
    }
    if rule.stop {
        lines.push("stop;".into());
    }
    let mut out = vec![format!("# {}", clean(&rule.name)), format!("if {condition} {{")];
    out.extend(lines.iter().map(|line| format!("    {line}")));
    out.push("}".into());
    out.join("\n")
}

/// The rule set as it is stored: every string cleaned, so the JSON and the Sieve agree.
fn normalize(set: &RuleSet) -> RuleSet {
    RuleSet {
        v: 1,
        rules: set
            .rules
            .iter()
            .map(|rule| MailRule {
                id: clean(&rule.id),
                name: clean(&rule.name),
                enabled: rule.enabled,
                match_kind: rule.match_kind,
                conditions: rule
                    .conditions
                    .iter()
                    .map(|condition| RuleCondition {
                        field: condition.field,
                        op: condition.op,
                        value: clean(&condition.value),
                    })
                    .collect(),
                actions: rule
                    .actions
                    .iter()
                    .map(|action| match action {
                        RuleAction::Move { mailbox_id, mailbox_name } => {
                            RuleAction::Move { mailbox_id: clean(mailbox_id), mailbox_name: clean(mailbox_name) }
                        }
                        RuleAction::Trash { mailbox_id, mailbox_name } => {
                            RuleAction::Trash { mailbox_id: clean(mailbox_id), mailbox_name: clean(mailbox_name) }
                        }
                        RuleAction::Forward { address, keep_copy } => {
                            RuleAction::Forward { address: clean(address), keep_copy: *keep_copy }
                        }
                        RuleAction::Label { keyword, name } => {
                            RuleAction::Label { keyword: clean(keyword), name: clean(name) }
                        }
                        RuleAction::MarkRead => RuleAction::MarkRead,
                        RuleAction::Flag => RuleAction::Flag,
                    })
                    .collect(),
                stop: rule.stop,
            })
            .collect(),
    }
}

/// The whole script: header, data line, `require` and one block per enabled rule.
pub fn rules_to_sieve(input: &RuleSet) -> String {
    let set = normalize(input);
    let active: Vec<&MailRule> = set.rules.iter().filter(|rule| rule.enabled).collect();
    let actions = || active.iter().flat_map(|rule| rule.actions.iter());
    let fileinto = actions().any(|action| matches!(action, RuleAction::Move { .. } | RuleAction::Trash { .. }));
    let imap4flags = actions()
        .any(|action| matches!(action, RuleAction::MarkRead | RuleAction::Flag | RuleAction::Label { .. }))
        || active.iter().any(|rule| rule.conditions.iter().any(|condition| condition.field == RuleField::Label));
    let copy = actions().any(|action| matches!(action, RuleAction::Forward { keep_copy: true, .. }));
    let mut require = Vec::new();
    if fileinto {
        require.push("fileinto");
    }
    if imap4flags {
        require.push("imap4flags");
    }
    if fileinto {
        require.push("mailboxid");
    }
    if copy {
        require.push("copy");
    }
    // Only strings and booleans: serializing can't fail.
    let data = serde_json::to_string(&set).unwrap_or_default();
    let mut head = vec![HEADER.to_string(), format!("{DATA_PREFIX}{data}")];
    if !require.is_empty() {
        let names = require.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ");
        head.push(format!("require [{names}];"));
    }
    let mut blocks = vec![head.join("\n")];
    blocks.extend(active.iter().map(|rule| rule_to_sieve(rule)));
    blocks.join("\n\n") + "\n"
}

fn unify_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Line endings and trailing whitespace don't count as an edit.
fn canonical(text: &str) -> String {
    let unified = unify_line_endings(text);
    let lines: Vec<&str> = unified.split('\n').map(|line| line.trim_end_matches(is_js_space)).collect();
    js_trim(&lines.join("\n")).to_string()
}

fn read_action(value: &Value) -> Option<RuleAction> {
    let value = value.as_object()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(String::from);
    match value.get("type")?.as_str()? {
        kind @ ("move" | "trash") => {
            let (mailbox_id, mailbox_name) = (text("mailboxId")?, text("mailboxName")?);
            Some(if kind == "move" {
                RuleAction::Move { mailbox_id, mailbox_name }
            } else {
                RuleAction::Trash { mailbox_id, mailbox_name }
            })
        }
        "forward" => {
            Some(RuleAction::Forward { address: text("address")?, keep_copy: value.get("keepCopy")?.as_bool()? })
        }
        "label" => Some(RuleAction::Label { keyword: text("keyword")?, name: text("name")? }),
        "markRead" => Some(RuleAction::MarkRead),
        "flag" => Some(RuleAction::Flag),
        _ => None,
    }
}

fn read_condition(value: &Value) -> Option<RuleCondition> {
    let value = value.as_object()?;
    let field = RuleField::from_name(value.get("field")?.as_str()?)?;
    let op = RuleOp::from_name(value.get("op")?.as_str()?)?;
    if field == RuleField::Label && !LABEL_OPS.contains(&op) {
        return None;
    }
    Some(RuleCondition { field, op, value: value.get("value")?.as_str()?.to_string() })
}

fn read_rule(value: &Value) -> Option<MailRule> {
    let value = value.as_object()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(String::from);
    let flag = |key: &str| value.get(key).and_then(Value::as_bool);
    let match_kind = match value.get("match").and_then(Value::as_str) {
        Some("all") => RuleMatch::All,
        Some("any") => RuleMatch::Any,
        _ => return None,
    };
    Some(MailRule {
        id: text("id")?,
        name: text("name")?,
        enabled: flag("enabled")?,
        match_kind,
        conditions: value.get("conditions")?.as_array()?.iter().map(read_condition).collect::<Option<_>>()?,
        actions: value.get("actions")?.as_array()?.iter().map(read_action).collect::<Option<_>>()?,
        stop: flag("stop")?,
    })
}

fn read_set(data: &Map<String, Value>) -> Option<RuleSet> {
    if data.get("v").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let rules = data.get("rules")?.as_array()?.iter().map(read_rule).collect::<Option<_>>()?;
    Some(RuleSet { v: 1, rules })
}

/// Reads the rules back, or says the script was written or changed by something else.
pub fn parse_rules_script(text: &str) -> ParsedRules {
    let foreign = || ParsedRules::Foreign { text: text.to_string() };
    let unified = unify_line_endings(text);
    let Some(line) = unified.split('\n').find(|candidate| candidate.starts_with(DATA_PREFIX)) else {
        return foreign();
    };
    let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&line[DATA_PREFIX.len()..]) else {
        return foreign();
    };
    let Some(set) = read_set(&data) else {
        return foreign();
    };
    if canonical(&rules_to_sieve(&set)) != canonical(text) {
        return foreign();
    }
    ParsedRules::Rules { set: normalize(&set) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(build: impl FnOnce(&mut MailRule)) -> MailRule {
        let mut rule =
            MailRule { id: "r1".into(), name: "Rule".into(), actions: vec![RuleAction::MarkRead], ..new_rule() };
        build(&mut rule);
        rule
    }

    fn set(rules: Vec<MailRule>) -> RuleSet {
        RuleSet { v: 1, rules }
    }

    fn cond(field: RuleField, op: RuleOp, value: &str) -> RuleCondition {
        RuleCondition { field, op, value: value.into() }
    }

    fn folder(trash: bool, id: &str, name: &str) -> RuleAction {
        let (mailbox_id, mailbox_name) = (id.to_string(), name.to_string());
        if trash {
            RuleAction::Trash { mailbox_id, mailbox_name }
        } else {
            RuleAction::Move { mailbox_id, mailbox_name }
        }
    }

    fn forward(address: &str, keep_copy: bool) -> RuleAction {
        RuleAction::Forward { address: address.into(), keep_copy }
    }

    fn label(keyword: &str, name: &str) -> RuleAction {
        RuleAction::Label { keyword: keyword.into(), name: name.into() }
    }

    /// The Sieve part of a script, without the two comment lines on top.
    fn body(script: &str) -> String {
        script.split('\n').skip(2).collect::<Vec<_>>().join("\n")
    }

    fn lines(lines: &[&str]) -> String {
        lines.join("\n")
    }

    use RuleField as F;
    use RuleOp as O;

    fn labelled() -> MailRule {
        rule(|r| {
            r.name = "Shop".into();
            r.match_kind = RuleMatch::Any;
            r.conditions = vec![cond(F::Label, O::Is, "rechnungen"), cond(F::Label, O::IsNot, "newsletter")];
            r.actions = vec![label("orders-shipping", "Orders & shipping"), label("travel", "Travel")];
        })
    }

    // describe("labels in rules")

    #[test]
    fn sets_labels_as_keyword_flags_and_asks_for_them_as_header_or_flag() {
        assert_eq!(
            body(&rules_to_sieve(&set(vec![labelled()]))),
            lines(&[
                "require [\"imap4flags\"];",
                "",
                "# Shop",
                "if anyof (anyof (header :is \"X-UwUMail-Label\" \"rechnungen\", hasflag \"rechnungen\"), not anyof (header :is \"X-UwUMail-Label\" \"newsletter\", hasflag \"newsletter\")) {",
                "    addflag \"orders-shipping\";",
                "    addflag \"travel\";",
                "}",
                "",
            ])
        );
    }

    #[test]
    fn needs_imap4flags_for_a_label_condition_alone() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.conditions = vec![cond(F::Label, O::Is, "travel")];
            r.actions = vec![forward("a@b.example", false)];
        })]));
        assert!(body(&script).starts_with("require [\"imap4flags\"];"));
    }

    #[test]
    fn reads_labels_back() {
        assert_eq!(
            parse_rules_script(&rules_to_sieve(&set(vec![labelled()]))),
            ParsedRules::Rules { set: set(vec![labelled()]) }
        );
    }

    #[test]
    fn wants_a_label_that_can_be_a_keyword_and_only_has_or_hasnt() {
        assert_eq!(validate_rule(&labelled()), vec![]);
        assert_eq!(
            validate_rule(&rule(|r| {
                r.conditions = vec![];
                r.actions = vec![label("", "")];
            })),
            vec![RuleProblem::NoLabel { action: 0 }]
        );
        assert_eq!(
            validate_rule(&rule(|r| r.conditions = vec![cond(F::Label, O::Is, "Not A Keyword")])),
            vec![RuleProblem::EmptyValue { condition: 0 }]
        );
        let script = rules_to_sieve(&set(vec![labelled()])).replacen("\"op\":\"isNot\"", "\"op\":\"contains\"", 1);
        assert!(matches!(parse_rules_script(&script), ParsedRules::Foreign { .. }));
    }

    // describe("rulesToSieve")

    #[test]
    fn writes_the_documented_layout_for_a_rule_with_every_kind_of_action() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.name = "Boss".into();
            r.conditions = vec![cond(F::From, O::Contains, "boss@example.com")];
            r.actions = vec![folder(false, "M12", "Work/Boss"), forward("me@example.org", true), RuleAction::MarkRead];
            r.stop = true;
        })]));
        let all: Vec<&str> = script.split('\n').collect();
        assert_eq!(
            all[0],
            "# Mail rules managed by UwUMail. Edit them in UwUMail; edits made elsewhere switch UwUMail to text mode."
        );
        assert!(all[1].starts_with("# uwumail-rules: {\"v\":1,\"rules\":["));
        assert_eq!(
            body(&script),
            lines(&[
                "require [\"fileinto\", \"imap4flags\", \"mailboxid\", \"copy\"];",
                "",
                "# Boss",
                "if allof (header :contains \"from\" \"boss@example.com\") {",
                "    addflag \"\\\\Seen\";",
                "    redirect :copy \"me@example.org\";",
                "    fileinto :mailboxid \"M12\" \"Work/Boss\";",
                "    stop;",
                "}",
                "",
            ])
        );
    }

    #[test]
    fn data_line_is_the_json_the_page_writes() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.conditions = vec![cond(F::ToOrCc, O::StartsWith, "a\tb")];
            r.actions = vec![folder(true, "T", "Trash"), forward("x@y.example", false), label("k", "K")];
        })]));
        assert_eq!(
            script.split('\n').nth(1).unwrap(),
            "# uwumail-rules: {\"v\":1,\"rules\":[{\"id\":\"r1\",\"name\":\"Rule\",\"enabled\":true,\"match\":\"all\",\
             \"conditions\":[{\"field\":\"toOrCc\",\"op\":\"startsWith\",\"value\":\"a\\tb\"}],\"actions\":[\
             {\"type\":\"trash\",\"mailboxId\":\"T\",\"mailboxName\":\"Trash\"},\
             {\"type\":\"forward\",\"address\":\"x@y.example\",\"keepCopy\":false},\
             {\"type\":\"label\",\"keyword\":\"k\",\"name\":\"K\"}],\"stop\":false}]}"
        );
    }

    #[test]
    fn requires_only_the_extensions_that_are_used_and_nothing_for_an_empty_set() {
        assert_eq!(body(&rules_to_sieve(&empty_rule_set())), "");
        assert!(
            body(&rules_to_sieve(&set(vec![rule(|r| r.actions = vec![RuleAction::Flag])])))
                .starts_with("require [\"imap4flags\"];\n")
        );
        assert!(
            body(&rules_to_sieve(&set(vec![rule(|r| r.actions = vec![forward("a@b.example", false)])])))
                .starts_with("\n# Rule\n")
        );
    }

    #[test]
    fn emits_flags_first_then_the_redirect_then_the_folder() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.conditions = vec![];
            r.actions =
                vec![folder(true, "T", "Trash"), RuleAction::Flag, forward("x@y.example", false), RuleAction::MarkRead];
        })]));
        assert!(script.contains(&lines(&[
            "if true {",
            "    addflag \"\\\\Seen\";",
            "    addflag \"\\\\Flagged\";",
            "    redirect \"x@y.example\";",
            "    fileinto :mailboxid \"T\" \"Trash\";",
            "}",
        ])));
    }

    #[test]
    fn maps_every_field_and_operator_to_its_test() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.match_kind = RuleMatch::Any;
            r.conditions = vec![
                cond(F::To, O::Is, "me@example.org"),
                cond(F::ToOrCc, O::IsNot, "team@example.org"),
                cond(F::Cc, O::NotContains, "noise"),
                cond(F::Subject, O::Is, "Hello"),
                cond(F::ListId, O::StartsWith, "dev"),
                cond(F::Subject, O::EndsWith, "!"),
            ];
        })]));
        let expected = format!(
            "if anyof ({}) {{",
            [
                "address :is :all \"to\" \"me@example.org\"",
                "not address :is :all [\"to\", \"cc\"] \"team@example.org\"",
                "not header :contains \"cc\" \"noise\"",
                "header :is \"subject\" \"Hello\"",
                "header :matches \"list-id\" \"dev*\"",
                "header :matches \"subject\" \"*!\"",
            ]
            .join(", ")
        );
        assert!(script.contains(&expected), "{script}");
    }

    #[test]
    fn escapes_quotes_and_backslashes_and_strips_line_breaks_from_every_string() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.name = "Evil\n} discard; # \"name\"".into();
            r.conditions = vec![cond(F::Subject, O::Contains, "say \"hi\" \\ bye\r\n")];
            r.actions = vec![folder(false, "M\"1", "A\\B\nC")];
        })]));
        assert!(script.contains("# Evil} discard; # \"name\"\n"));
        assert!(script.contains("header :contains \"subject\" \"say \\\"hi\\\" \\\\ bye\""));
        assert!(script.contains("fileinto :mailboxid \"M\\\"1\" \"A\\\\BC\";"));
        // Nothing a name smuggled in became a command of its own.
        assert!(!script.split('\n').any(|line| line.trim_start().starts_with("discard")));
    }

    #[test]
    fn treats_wildcards_in_starts_with_and_ends_with_as_literal_characters() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.conditions = vec![cond(F::Subject, O::StartsWith, "50% *off?"), cond(F::Subject, O::EndsWith, "a\\b")];
        })]));
        // :matches sees 50% \*off\?* and *a\\b; the Sieve string doubles every backslash once more.
        assert!(script.contains(r#"header :matches "subject" "50% \\*off\\?*""#));
        assert!(script.contains(r#"header :matches "subject" "*a\\\\b""#));
    }

    /// The bug this is here for: "Sender ends with @shop.example" became
    /// `header :matches "from" "*@shop.example"`, which never matches `Shop <news@shop.example>`
    /// because of the closing bracket.
    #[test]
    fn compares_the_bare_address_for_starts_and_ends_with_on_address_fields() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.conditions = vec![
                cond(F::From, O::EndsWith, "@shop.example"),
                cond(F::To, O::StartsWith, "team-"),
                cond(F::Cc, O::EndsWith, "*.example"),
                cond(F::ToOrCc, O::StartsWith, "me@"),
            ];
        })]));
        let expected = format!(
            "if allof ({}) {{",
            [
                r#"address :matches :all "from" "*@shop.example""#,
                r#"address :matches :all "to" "team-*""#,
                r#"address :matches :all "cc" "*\\*.example""#,
                r#"address :matches :all ["to", "cc"] "me@*""#,
            ]
            .join(", ")
        );
        assert!(script.contains(&expected), "{script}");
        assert!(!script.contains("header :matches \"from\""));
    }

    #[test]
    fn leaves_disabled_rules_out_of_the_sieve_but_keeps_them_in_the_data_line() {
        let script = rules_to_sieve(&set(vec![rule(|r| {
            r.name = "Off".into();
            r.enabled = false;
            r.actions = vec![RuleAction::Flag];
        })]));
        assert_eq!(body(&script), "");
        assert!(script.contains("\"name\":\"Off\""));
    }

    // describe("parseRulesScript")

    fn sample() -> RuleSet {
        set(vec![
            rule(|r| {
                r.id = "a".into();
                r.name = "Newsletters".into();
                r.match_kind = RuleMatch::Any;
                r.conditions = vec![cond(F::ListId, O::Contains, "news"), cond(F::From, O::EndsWith, "@shop.example")];
                r.actions = vec![folder(false, "M3", "Reading/News"), RuleAction::MarkRead];
                r.stop = true;
            }),
            rule(|r| {
                r.id = "b".into();
                r.name = "Paused".into();
                r.enabled = false;
            }),
            rule(|r| {
                r.id = "c".into();
                r.name = "Forward invoices".into();
                r.conditions = vec![cond(F::Subject, O::Contains, "Invoice \"2026\"")];
                r.actions = vec![forward("books@example.org", true)];
            }),
        ])
    }

    #[test]
    fn reads_back_exactly_what_it_wrote() {
        assert_eq!(parse_rules_script(&rules_to_sieve(&sample())), ParsedRules::Rules { set: sample() });
    }

    #[test]
    fn doesnt_mind_crlf_line_endings_or_trailing_whitespace() {
        let crlf = rules_to_sieve(&sample()).replace('\n', "  \r\n");
        assert_eq!(parse_rules_script(&crlf), ParsedRules::Rules { set: sample() });
    }

    #[test]
    fn reads_an_empty_rule_set() {
        assert_eq!(
            parse_rules_script(&rules_to_sieve(&empty_rule_set())),
            ParsedRules::Rules { set: empty_rule_set() }
        );
    }

    #[test]
    fn returns_the_cleaned_rules_when_a_name_held_a_line_break() {
        let parsed = parse_rules_script(&rules_to_sieve(&set(vec![rule(|r| r.name = "Two\nLines".into())])));
        let ParsedRules::Rules { set } = parsed else { panic!("not rules") };
        assert_eq!(set.rules[0].name, "TwoLines");
    }

    #[test]
    fn calls_a_script_edited_by_hand_foreign() {
        let edited = rules_to_sieve(&sample()).replacen("stop;", "discard;", 1);
        assert_eq!(parse_rules_script(&edited), ParsedRules::Foreign { text: edited.clone() });
    }

    #[test]
    fn calls_a_script_without_the_data_line_foreign() {
        let text = "require [\"fileinto\"];\nif header :contains \"subject\" \"x\" { fileinto \"X\"; }\n";
        assert_eq!(parse_rules_script(text), ParsedRules::Foreign { text: text.into() });
    }

    #[test]
    fn calls_a_data_line_that_doesnt_match_the_sieve_foreign() {
        let tampered = rules_to_sieve(&sample()).replacen("\"name\":\"Newsletters\"", "\"name\":\"Other\"", 1);
        assert!(matches!(parse_rules_script(&tampered), ParsedRules::Foreign { .. }));
    }

    #[test]
    fn calls_broken_or_unexpected_json_foreign_instead_of_failing() {
        let with_data = |data: &str| format!("# uwumail-rules: {data}\n");
        for data in [
            "{not json",
            r#"{"v":2,"rules":[]}"#,
            r#"{"v":1,"rules":[{"id":"x"}]}"#,
            r#"{"v":1,"rules":[{"id":"x","name":"n","enabled":true,"match":"all","conditions":[],"actions":[{"type":"discard"}],"stop":false}]}"#,
        ] {
            assert!(matches!(parse_rules_script(&with_data(data)), ParsedRules::Foreign { .. }), "{data}");
        }
    }

    // describe("validateRule")

    #[test]
    fn accepts_a_complete_rule() {
        assert_eq!(
            validate_rule(&rule(|r| {
                r.conditions = vec![cond(F::From, O::Contains, "x")];
                r.actions = vec![forward("a@b.example", false)];
            })),
            vec![]
        );
    }

    #[test]
    fn names_every_problem() {
        let problems = validate_rule(&rule(|r| {
            r.name = " ".into();
            r.conditions = vec![cond(F::From, O::Contains, "")];
            r.actions = vec![
                folder(false, "", ""),
                folder(true, "T", "Trash"),
                forward("not an address", false),
                forward("a@b.example", false),
            ];
        }));
        assert_eq!(
            problems,
            vec![
                RuleProblem::NoName,
                RuleProblem::EmptyValue { condition: 0 },
                RuleProblem::NoFolder { action: 0 },
                RuleProblem::BadAddress { action: 2 },
                RuleProblem::TooManyForwards,
                RuleProblem::TooManyFolders,
            ]
        );
        assert_eq!(
            validate_rule(&rule(|r| r.actions = vec![])),
            vec![RuleProblem::EmptyValue { condition: 0 }, RuleProblem::NoActions]
        );
    }

    #[test]
    fn problems_serialize_like_the_page() {
        assert_eq!(
            serde_json::to_value(RuleProblem::EmptyValue { condition: 2 }).unwrap(),
            serde_json::json!({ "kind": "emptyValue", "condition": 2 })
        );
        assert_eq!(
            serde_json::to_value(ParsedRules::Foreign { text: "x".into() }).unwrap(),
            serde_json::json!({ "kind": "foreign", "text": "x" })
        );
    }

    // describe("isForwardAddress")

    #[test]
    fn takes_plain_addresses_only() {
        assert!(is_forward_address("me@example.org"));
        assert!(is_forward_address(" me@example.org "));
        for bad in
            ["me", "me@example", "a b@example.org", "a\"@example.org", "a@b.example, c@d.example", "<a@b.example>"]
        {
            assert!(!is_forward_address(bad), "{bad}");
        }
        assert!(!is_forward_address("me@.org") && !is_forward_address("me@example.") && !is_forward_address("@x.y"));
        assert!(is_forward_address("me@a.b.c") && is_forward_address("m.e@x..y"));
    }

    // describe("newRule")

    #[test]
    fn hands_out_a_fresh_id_every_time() {
        assert_ne!(new_rule().id, new_rule().id);
        assert_eq!(new_rule().id.len(), 16);
    }
}
