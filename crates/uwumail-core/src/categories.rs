//! Assigning and done marks of Microsoft 365 mailboxes (own and shared) as Outlook categories over
//! EWS: Exchange keeps no own IMAP keywords (MS-STANXIMAP 2.2.4), but categories are what
//! colleagues in Outlook see. The category "Erledigt" is the keyword `erledigt` here, "Zugewiesen:
//! <Name>" the keyword `zugewiesen:<name>` (engine/assign_ops.rs, lib/assignment.ts); other
//! categories of a mail stay as they are.
//!
//! Mail is found by its Message-ID (`PR_INTERNET_MESSAGE_ID`, 0x1035): IMAP uids mean nothing to
//! EWS.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::calendar::xml::{self, Element};
use crate::error::{Error, Result};
use crate::model::FolderRole;
use crate::vacation::{MESSAGES, TYPES, envelope};

/// The keyword of mail that is done.
pub const DONE_KEYWORD: &str = "erledigt";
/// The start of the keyword of mail assigned to someone.
pub const ASSIGNED_PREFIX: &str = "zugewiesen:";
const DONE_CATEGORY: &str = "Erledigt";
const ASSIGNED_CATEGORY: &str = "Zugewiesen:";
/// Outlook keeps category names up to this long.
const MAX_CATEGORY: usize = 255;
/// A name an assignment names, at most (characters).
pub const MAX_NAME: usize = 64;
/// IMAP keywords the engine takes are at most this long (as in lib/assignment.ts).
const MAX_KEYWORD: usize = 64;
/// The newest categorised inbox mails read per round.
pub const READ_LIMIT: usize = 500;
/// Mails looked up with one request.
pub const BATCH: usize = 50;

/// What changes on a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark<'a> {
    Done(bool),
    /// Assigned to the person named, or to no one.
    Assigned(Option<&'a str>),
}

/// The assignment keyword for `name`, as lib/assignment.ts makes it: lower case, spaces as `_`,
/// anything else an IMAP keyword can't hold as `+hh` (its UTF-8 bytes). `None` when empty or too
/// long.
pub fn keyword_of(name: &str) -> Option<String> {
    let words = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if words.is_empty() {
        return None;
    }
    let mut out = ASSIGNED_PREFIX.to_string();
    for c in words.chars() {
        if c == ' ' {
            out.push('_');
        } else if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '@') {
            out.push(c);
        } else {
            for byte in c.to_string().bytes() {
                let _ = write!(out, "+{byte:02x}");
            }
        }
    }
    (out.len() <= MAX_KEYWORD).then_some(out)
}

/// The name an assignment keyword names, each word capitalised like the app shows it.
pub fn name_of(keyword: &str) -> Option<String> {
    let raw = keyword.strip_prefix(ASSIGNED_PREFIX).filter(|raw| !raw.is_empty())?.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = (raw[i] == b'+').then(|| raw.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                i += 3;
            }
            None => {
                bytes.push(if raw[i] == b'_' { b' ' } else { raw[i] });
                i += 1;
            }
        }
    }
    let mut name = String::new();
    let mut word_start = true;
    for c in String::from_utf8_lossy(&bytes).chars() {
        if word_start && c.is_alphabetic() {
            name.extend(c.to_uppercase());
        } else {
            name.push(c);
        }
        word_start = c.is_whitespace();
    }
    Some(name)
}

/// The name of an assignment category, or `None` for other categories.
fn assigned_name(category: &str) -> Option<&str> {
    let head = category.get(..ASSIGNED_CATEGORY.len())?;
    let name = category[ASSIGNED_CATEGORY.len()..].trim();
    (head.eq_ignore_ascii_case(ASSIGNED_CATEGORY) && !name.is_empty()).then_some(name)
}

fn is_done(category: &str) -> bool {
    category.trim().eq_ignore_ascii_case(DONE_CATEGORY)
}

/// A name checked for a category: within size, no control characters.
pub fn checked_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty()
        || name.chars().count() > MAX_NAME
        || ASSIGNED_CATEGORY.len() + 1 + name.len() > MAX_CATEGORY
        || name.chars().any(char::is_control)
    {
        return Err(Error::invalid("This name can't be used."));
    }
    Ok(name)
}

/// The keywords Outlook categories stand for: done, and the first assignment.
pub fn keywords_of(categories: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if categories.iter().any(|c| is_done(c)) {
        out.push(DONE_KEYWORD.to_string());
    }
    if let Some(keyword) = categories.iter().find_map(|c| assigned_name(c).and_then(keyword_of)) {
        out.push(keyword);
    }
    out
}

/// A mail's categories with `mark` made: ours replaced, the others as they were.
pub fn with_mark(categories: &[String], mark: Mark) -> Vec<String> {
    let mut out: Vec<String> = categories
        .iter()
        .filter(|c| match mark {
            Mark::Done(_) => !is_done(c),
            Mark::Assigned(_) => assigned_name(c).is_none(),
        })
        .cloned()
        .collect();
    match mark {
        Mark::Done(true) => out.push(DONE_CATEGORY.to_string()),
        Mark::Assigned(Some(name)) => out.push(format!("{ASSIGNED_CATEGORY} {name}")),
        _ => {}
    }
    out
}

// Requests

/// Where to look for mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    /// A well-known folder of the mailbox.
    Distinguished(&'static str),
    /// A folder EWS named by id (the id holds the mailbox).
    Id(String),
}

/// The well-known folder of a role; archive and own folders are looked up by name.
pub fn distinguished(role: Option<FolderRole>) -> Option<&'static str> {
    Some(match role? {
        FolderRole::Inbox => "inbox",
        FolderRole::Sent => "sentitems",
        FolderRole::Drafts => "drafts",
        FolderRole::Trash => "deleteditems",
        FolderRole::Junk => "junkemail",
        FolderRole::Archive => return None,
    })
}

fn mailbox(email: &str) -> String {
    format!("<t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox>", xml::escape(email))
}

fn folder_xml(folder: &Folder, email: &str) -> String {
    match folder {
        Folder::Distinguished(id) => {
            format!(r#"<t:DistinguishedFolderId Id="{id}">{}</t:DistinguishedFolderId>"#, mailbox(email))
        }
        Folder::Id(id) => format!(r#"<t:FolderId Id="{}"/>"#, xml::escape(id)),
    }
}

const ITEM_SHAPE: &str = r#"<m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties><t:FieldURI FieldURI="item:Categories"/><t:FieldURI FieldURI="message:InternetMessageId"/></t:AdditionalProperties></m:ItemShape>"#;

/// Looks for a folder of the mailbox by its display name, anywhere below the top.
pub fn find_folder_body(email: &str, name: &str) -> String {
    envelope(&format!(
        r#"<m:FindFolder Traversal="Deep"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:Restriction><t:IsEqualTo><t:FieldURI FieldURI="folder:DisplayName"/><t:FieldURIOrConstant><t:Constant Value="{}"/></t:FieldURIOrConstant></t:IsEqualTo></m:Restriction><m:ParentFolderIds>{}</m:ParentFolderIds></m:FindFolder>"#,
        xml::escape(name),
        folder_xml(&Folder::Distinguished("msgfolderroot"), email)
    ))
}

/// Looks for the mails with these Message-IDs (without `<>`) in a folder.
pub fn find_items_body(email: &str, folder: &Folder, message_ids: &[String]) -> String {
    let equal = |id: &String| {
        format!(
            r#"<t:IsEqualTo><t:ExtendedFieldURI PropertyTag="0x1035" PropertyType="String"/><t:FieldURIOrConstant><t:Constant Value="{}"/></t:FieldURIOrConstant></t:IsEqualTo>"#,
            xml::escape(&format!("<{id}>"))
        )
    };
    let restriction = match message_ids {
        [one] => equal(one),
        many => format!("<t:Or>{}</t:Or>", many.iter().map(equal).collect::<String>()),
    };
    envelope(&format!(
        r#"<m:FindItem Traversal="Shallow">{ITEM_SHAPE}<m:IndexedPageItemView MaxEntriesReturned="{}" Offset="0" BasePoint="Beginning"/><m:Restriction>{restriction}</m:Restriction><m:ParentFolderIds>{}</m:ParentFolderIds></m:FindItem>"#,
        message_ids.len() * 2,
        folder_xml(folder, email)
    ))
}

/// The newest inbox mails that have any category, for reading ours.
pub fn read_body(email: &str) -> String {
    envelope(&format!(
        r#"<m:FindItem Traversal="Shallow">{ITEM_SHAPE}<m:IndexedPageItemView MaxEntriesReturned="{READ_LIMIT}" Offset="0" BasePoint="Beginning"/><m:Restriction><t:Exists><t:FieldURI FieldURI="item:Categories"/></t:Exists></m:Restriction><m:SortOrder><t:FieldOrder Order="Descending"><t:FieldURI FieldURI="item:DateTimeReceived"/></t:FieldOrder></m:SortOrder><m:ParentFolderIds>{}</m:ParentFolderIds></m:FindItem>"#,
        folder_xml(&Folder::Distinguished("inbox"), email)
    ))
}

/// Sets the categories of found mails.
pub fn update_body(changes: &[(Item, Vec<String>)]) -> String {
    let mut body = String::from(
        r#"<m:UpdateItem ConflictResolution="AlwaysOverwrite" MessageDisposition="SaveOnly"><m:ItemChanges>"#,
    );
    for (item, categories) in changes {
        let update = if categories.is_empty() {
            r#"<t:DeleteItemField><t:FieldURI FieldURI="item:Categories"/></t:DeleteItemField>"#.to_string()
        } else {
            let list: String = categories.iter().map(|c| format!("<t:String>{}</t:String>", xml::escape(c))).collect();
            format!(
                r#"<t:SetItemField><t:FieldURI FieldURI="item:Categories"/><t:{kind}><t:Categories>{list}</t:Categories></t:{kind}></t:SetItemField>"#,
                kind = item.kind
            )
        };
        let _ = write!(
            body,
            r#"<t:ItemChange><t:ItemId Id="{}" ChangeKey="{}"/><t:Updates>{update}</t:Updates></t:ItemChange>"#,
            xml::escape(&item.id),
            xml::escape(&item.change_key)
        );
    }
    body.push_str("</m:ItemChanges></m:UpdateItem>");
    envelope(&body)
}

// Answers

/// A mail as FindItem lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub change_key: String,
    /// Without `<>`.
    pub message_id: String,
    pub categories: Vec<String>,
    /// Its element name (`Message`, `MeetingRequest`, …), which an update names again.
    pub kind: String,
}

fn unreadable() -> Error {
    Error::internal("Exchange's answer can't be read.")
}

fn with_response_class<'a>(element: &'a Element, out: &mut Vec<&'a Element>) {
    if element.attribute("ResponseClass").is_some() {
        out.push(element);
    }
    for child in &element.children {
        with_response_class(child, out);
    }
}

/// The answer as a tree, once every response message in it says it worked.
pub fn checked(body: &[u8]) -> Result<Element> {
    let root = xml::parse(body).map_err(|_| unreadable())?;
    let mut messages = Vec::new();
    with_response_class(&root, &mut messages);
    if messages.is_empty() {
        return Err(unreadable());
    }
    if let Some(failed) = messages.iter().find(|m| m.attribute("ResponseClass") == Some("Error")) {
        let text = failed.child(MESSAGES, "MessageText").map(Element::trimmed_text).unwrap_or_default();
        let code = failed.child(MESSAGES, "ResponseCode").map(Element::trimmed_text).unwrap_or_default();
        return Err(Error::internal(format!("Exchange refused the categories ({code}): {text}")));
    }
    Ok(root)
}

/// The first folder a FindFolder answer lists.
pub fn parse_folder(body: &[u8]) -> Result<Option<Folder>> {
    let root = checked(body)?;
    Ok(root.find(TYPES, "FolderId").and_then(|f| f.attribute("Id")).map(|id| Folder::Id(id.to_string())))
}

/// The mails a FindItem answer lists, and whether that was all there are.
pub fn parse_items(body: &[u8]) -> Result<(Vec<Item>, bool)> {
    let root = checked(body)?;
    let Some(folder) = root.find(MESSAGES, "RootFolder") else { return Err(unreadable()) };
    let complete = folder.attribute("IncludesLastItemInRange") != Some("false");
    let items = folder.child(TYPES, "Items").map(|i| i.children.as_slice()).unwrap_or_default();
    let found = items
        .iter()
        .filter(|item| item.namespace == TYPES && item.name.chars().all(|c| c.is_ascii_alphabetic()))
        .filter_map(|item| {
            let id = item.child(TYPES, "ItemId")?;
            let message_id = item.child(TYPES, "InternetMessageId")?.trimmed_text();
            let message_id = message_id.trim_start_matches('<').trim_end_matches('>');
            Some(Item {
                id: id.attribute("Id")?.to_string(),
                change_key: id.attribute("ChangeKey").unwrap_or_default().to_string(),
                message_id: (!message_id.is_empty()).then(|| message_id.to_string())?,
                categories: item
                    .child(TYPES, "Categories")
                    .map(|c| c.children_named(TYPES, "String").map(|s| s.trimmed_text().to_string()).collect())
                    .unwrap_or_default(),
                kind: item.name.clone(),
            })
        })
        .collect();
    Ok((found, complete))
}

/// The keywords our categories stand for, by Message-ID.
pub fn marks_by_message_id(items: &[Item]) -> HashMap<String, Vec<String>> {
    items.iter().map(|item| (item.message_id.clone(), keywords_of(&item.categories))).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_and_keywords_match_the_app() {
        // The same keywords lib/assignment.test.ts expects.
        assert_eq!(keyword_of("  Mia  Müller ").as_deref(), Some("zugewiesen:mia_m+c3+bcller"));
        assert_eq!(keyword_of("ben@team.example").as_deref(), Some("zugewiesen:ben@team.example"));
        assert_eq!(keyword_of(" "), None);
        assert_eq!(keyword_of(&"x".repeat(60)), None);
        assert_eq!(name_of("zugewiesen:mia_m+c3+bcller").as_deref(), Some("Mia Müller"));
        assert_eq!(name_of("zugewiesen:"), None);
        assert_eq!(name_of("erledigt"), None);
        // A broken escape stays as it was.
        assert_eq!(name_of("zugewiesen:a+zz").as_deref(), Some("A+zz"));
        assert!(checked_name(&"x".repeat(MAX_NAME + 1)).is_err());
        assert!(checked_name("a\u{7}b").is_err());
        assert_eq!(checked_name(" Mia   Müller ").unwrap(), "Mia Müller");
    }

    #[test]
    fn our_categories_are_replaced_and_others_kept() {
        let on = strings(&["Rot", "zugewiesen: Ben", "Erledigt", "Zugewiesen: Mia"]);
        assert_eq!(keywords_of(&on), strings(&["erledigt", "zugewiesen:ben"]));
        assert_eq!(with_mark(&on, Mark::Assigned(Some("Lena"))), strings(&["Rot", "Erledigt", "Zugewiesen: Lena"]));
        assert_eq!(with_mark(&on, Mark::Assigned(None)), strings(&["Rot", "Erledigt"]));
        assert_eq!(with_mark(&on, Mark::Done(false)), strings(&["Rot", "zugewiesen: Ben", "Zugewiesen: Mia"]));
        assert_eq!(with_mark(&strings(&["Rot"]), Mark::Done(true)), strings(&["Rot", "Erledigt"]));
        assert!(keywords_of(&strings(&["Zugewiesen:", "Erledigt später"])).is_empty());
    }

    #[test]
    fn requests_are_escaped() {
        let body = find_items_body(
            "team&co@contoso.example",
            &Folder::Distinguished("inbox"),
            &strings(&["a\"b@mail.example", "c@mail.example"]),
        );
        assert!(body.contains("<t:EmailAddress>team&amp;co@contoso.example</t:EmailAddress>"), "{body}");
        assert!(body.contains(r#"Value="&lt;a&quot;b@mail.example&gt;""#), "{body}");
        assert!(body.contains("<t:Or>") && body.contains(r#"PropertyTag="0x1035""#));
        let item = Item {
            id: "AAM=".into(),
            change_key: "CQ\"".into(),
            message_id: "x@mail.example".into(),
            categories: Vec::new(),
            kind: "Message".into(),
        };
        let update = update_body(&[(item.clone(), strings(&["Zugewiesen: <Mia>"])), (item, Vec::new())]);
        assert!(update.contains("<t:Message><t:Categories><t:String>Zugewiesen: &lt;Mia&gt;</t:String>"), "{update}");
        assert!(update.contains(r#"ChangeKey="CQ&quot;""#));
        assert!(update.contains("<t:DeleteItemField>"));
        assert!(find_folder_body("a@contoso.example", "Kunde <A>").contains(r#"Value="Kunde &lt;A&gt;""#));
        assert!(read_body("a@contoso.example").contains(r#"MaxEntriesReturned="500""#));
    }

    pub(crate) const FOUND: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<m:FindItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
<m:ResponseMessages><m:FindItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode>
<m:RootFolder TotalItemsInView="2" IncludesLastItemInRange="true"><t:Items>
<t:Message><t:ItemId Id="AAA1" ChangeKey="CK1"/><t:Categories><t:String>Rot</t:String><t:String>Zugewiesen: Mia Müller</t:String></t:Categories><t:InternetMessageId>&lt;one@mail.example&gt;</t:InternetMessageId></t:Message>
<t:MeetingRequest><t:ItemId Id="AAA2" ChangeKey="CK2"/><t:Categories><t:String>Erledigt</t:String></t:Categories><t:InternetMessageId>&lt;two@mail.example&gt;</t:InternetMessageId></t:MeetingRequest>
<t:Message><t:ItemId Id="AAA3"/></t:Message>
</t:Items></m:RootFolder></m:FindItemResponseMessage></m:ResponseMessages></m:FindItemResponse></s:Body></s:Envelope>"#;

    #[test]
    fn reads_exchange_answers() {
        let (items, complete) = parse_items(FOUND.as_bytes()).unwrap();
        assert!(complete);
        assert_eq!(items.len(), 2, "the one without a Message-ID is left out");
        assert_eq!(items[0].message_id, "one@mail.example");
        assert_eq!(items[1].kind, "MeetingRequest");
        let marks = marks_by_message_id(&items);
        assert_eq!(marks["one@mail.example"], strings(&["zugewiesen:mia_m+c3+bcller"]));
        assert_eq!(marks["two@mail.example"], strings(&["erledigt"]));

        let partial = FOUND.replace(r#"IncludesLastItemInRange="true""#, r#"IncludesLastItemInRange="false""#);
        assert!(!parse_items(partial.as_bytes()).unwrap().1);

        let refused = r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<m:UpdateItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"><m:ResponseMessages>
<m:UpdateItemResponseMessage ResponseClass="Success"/>
<m:UpdateItemResponseMessage ResponseClass="Error"><m:MessageText>Access is denied.</m:MessageText><m:ResponseCode>ErrorAccessDenied</m:ResponseCode></m:UpdateItemResponseMessage>
</m:ResponseMessages></m:UpdateItemResponse></s:Body></s:Envelope>"#;
        assert!(checked(refused.as_bytes()).unwrap_err().message.contains("ErrorAccessDenied"));
        assert!(checked(b"<s:Envelope xmlns:s=\"x\"><s:Fault/></s:Envelope>").is_err());
        assert!(parse_items(b"<<<").is_err());

        let folder = r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<m:FindFolderResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
<m:ResponseMessages><m:FindFolderResponseMessage ResponseClass="Success"><m:RootFolder><t:Folders>
<t:Folder><t:FolderId Id="F1" ChangeKey="x"/></t:Folder></t:Folders></m:RootFolder>
</m:FindFolderResponseMessage></m:ResponseMessages></m:FindFolderResponse></s:Body></s:Envelope>"#;
        assert_eq!(parse_folder(folder.as_bytes()).unwrap(), Some(Folder::Id("F1".into())));
    }
}
