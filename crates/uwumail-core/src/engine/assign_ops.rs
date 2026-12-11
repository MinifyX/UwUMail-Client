//! Assigning mail and marking it done, mostly in shared mailboxes: both are own keywords on the
//! server, so everyone with the mailbox sees them. `erledigt` marks done, `zugewiesen:<name>` who
//! has it (the app writes the name lower case, spaces as `_`, other characters as `+hh` bytes).
//! Exchange keeps no own keywords over IMAP (MS-STANXIMAP 2.2.4): Microsoft 365 work mailboxes
//! keep them as Outlook categories over EWS instead (`crate::categories`), read back after a sync
//! round at most every [`CATEGORIES_EVERY`]. Personal Microsoft accounts have no EWS and refuse
//! them with `not_supported` like labels.

use super::*;
use crate::assist::validate;
use crate::categories::{self, Folder, Mark};
pub use crate::categories::{ASSIGNED_PREFIX, DONE_KEYWORD};
use crate::vacation::ews_call;

/// Outlook categories of a mailbox are read at most this often: not on every push.
const CATEGORIES_EVERY: Duration = Duration::from_secs(5 * 60);

/// Whether a keyword assigns mail to someone.
fn is_assignment(keyword: &str) -> bool {
    keyword.len() > ASSIGNED_PREFIX.len() && keyword.starts_with(ASSIGNED_PREFIX)
}

/// The keyword changes that leave the mail assigned to `keyword` alone (or to no one): every other
/// assignment the messages carry comes off.
fn assignment_changes<'a>(
    keywords: impl IntoIterator<Item = &'a String>,
    keyword: Option<&str>,
) -> HashMap<String, bool> {
    let mut changes: HashMap<String, bool> = keywords
        .into_iter()
        .filter(|k| is_assignment(k) && Some(k.as_str()) != keyword)
        .map(|k| (k.clone(), false))
        .collect();
    if let Some(keyword) = keyword {
        changes.insert(keyword.to_owned(), true);
    }
    changes
}

/// After a sync round of a Microsoft 365 mailbox: reads its Outlook categories in the
/// background, unless that was done within [`CATEGORIES_EVERY`]. Failures are only logged.
pub(super) fn read_categories_soon(inner: &Arc<Inner>, account: &AccountRecord) {
    if account.auth != AuthKind::Microsoft
        || account.protocol != Protocol::Imap
        || crate::shared::is_personal_address(&account.email)
    {
        return;
    }
    {
        let mut read = inner.categories_read.lock().unwrap();
        if read.get(&account.id).is_some_and(|at| at.elapsed() < CATEGORIES_EVERY) {
            return;
        }
        read.insert(account.id.clone(), Instant::now());
    }
    let inner = Arc::clone(inner);
    let account = account.clone();
    tokio::spawn(async move {
        if let Err(error) = inner.read_categories(&account).await {
            tracing::warn!("Couldn't read the Outlook categories of {}: {}", account.id, error.message);
        }
    });
}

impl Inner {
    /// The address and an EWS token of a Microsoft 365 work mailbox (own or shared); `None` for
    /// every other mailbox, personal Microsoft accounts included (they have no EWS).
    pub(super) async fn exchange_login(&self, record: &AccountRecord) -> Result<Option<(String, String)>> {
        if record.protocol != Protocol::Imap
            || record.auth != AuthKind::Microsoft
            || crate::shared::is_personal_address(&record.email)
        {
            return Ok(None);
        }
        let Credential::Token(token) = self.credential(record).await? else { return Ok(None) };
        if crate::shared::token_owner(&token).is_personal() {
            return Ok(None);
        }
        Ok(Some((record.email.clone(), token)))
    }

    /// Reads the categories of the newest categorised inbox mails and puts ours on the mail here.
    async fn read_categories(&self, account: &AccountRecord) -> Result<()> {
        let Some((email, token)) = self.exchange_login(account).await? else { return Ok(()) };
        let Some(inbox) = self.store.folder_by_role(&account.id, FolderRole::Inbox)? else { return Ok(()) };
        let url = self.ews_url.lock().unwrap().clone();
        let (items, complete) =
            categories::parse_items(&ews_call(&url, &email, &token, categories::read_body(&email)).await?)?;
        if self.store.set_marks(&inbox.id, &categories::marks_by_message_id(&items), complete)? {
            self.emit(EngineEvent::MailChanged { account_id: account.id.clone() });
        }
        Ok(())
    }

    /// The EWS folder an IMAP folder is: a well-known one by role, otherwise found by name.
    async fn ews_folder(&self, url: &str, email: &str, token: &str, folder: &FolderRecord) -> Result<Option<Folder>> {
        if let Some(id) = categories::distinguished(folder.role) {
            return Ok(Some(Folder::Distinguished(id)));
        }
        let leaf = match folder.delimiter.as_deref().filter(|d| !d.is_empty()) {
            Some(delimiter) => folder.path.rsplit(delimiter).next().unwrap_or(&folder.path),
            None => &folder.path,
        };
        // shortcut: the first folder of that name anywhere in the mailbox; two folders of the same name in different places would need the whole path walked.
        let name = imap::decode_modified_utf7(leaf);
        categories::parse_folder(&ews_call(url, email, token, categories::find_folder_body(email, &name)).await?)
    }

    /// Makes `mark` on these mails of one mailbox in Exchange. Returns the Message-IDs it found.
    async fn write_categories(
        &self,
        email: &str,
        token: &str,
        locations: &[&MessageLocation],
        mark: Mark<'_>,
    ) -> Result<HashSet<String>> {
        let url = self.ews_url.lock().unwrap().clone();
        let mut by_folder: HashMap<&str, Vec<String>> = HashMap::new();
        for location in locations {
            if let Some(id) = &location.message_id {
                let ids = by_folder.entry(location.folder_id.as_str()).or_default();
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
        }
        let mut found = HashSet::new();
        for (folder_id, ids) in by_folder {
            let folder = self.store.folder(folder_id)?;
            let Some(target) = self.ews_folder(&url, email, token, &folder).await? else { continue };
            for chunk in ids.chunks(categories::BATCH) {
                let answer = ews_call(&url, email, token, categories::find_items_body(email, &target, chunk)).await?;
                let (items, _) = categories::parse_items(&answer)?;
                let mut changes = Vec::new();
                for item in items.into_iter().filter(|item| chunk.contains(&item.message_id)) {
                    found.insert(item.message_id.clone());
                    let wanted = categories::with_mark(&item.categories, mark);
                    if wanted != item.categories {
                        changes.push((item, wanted));
                    }
                }
                if !changes.is_empty() {
                    categories::checked(&ews_call(&url, email, token, categories::update_body(&changes)).await?)?;
                }
            }
        }
        Ok(found)
    }
}

impl Engine {
    /// Assigns mail to the person `keyword` names (`zugewiesen:<name>`), or to no one. Unlike
    /// labels set by hand this teaches nothing.
    pub async fn set_assignee(&self, message_ids: &[String], keyword: Option<&str>) -> Result<()> {
        let keyword = keyword.map(|k| k.trim().to_lowercase());
        if let Some(bad) = keyword.as_deref().filter(|k| !is_assignment(k) || !validate::is_own_keyword(k)) {
            return Err(Error::invalid(format!("\"{bad}\" doesn't assign mail.")));
        }
        // Outlook shows the name as the app does, not the keyword.
        let name = keyword
            .as_deref()
            .map(|k| categories::name_of(k).ok_or_else(|| Error::invalid("This name can't be used.")))
            .transpose()?
            .map(|name| categories::checked_name(&name))
            .transpose()?;
        let messages = self.inner.store.messages_by_ids(message_ids)?;
        let changes = assignment_changes(messages.iter().flat_map(|m| &m.keywords), keyword.as_deref());
        self.apply_marks(message_ids, &changes, Mark::Assigned(name.as_deref())).await
    }

    /// Marks mail done, or open again.
    pub async fn set_done(&self, message_ids: &[String], done: bool) -> Result<()> {
        let changes = HashMap::from([(DONE_KEYWORD.to_owned(), done)]);
        self.apply_marks(message_ids, &changes, Mark::Done(done)).await
    }

    /// Microsoft 365 mail gets `mark` as Outlook categories, all other mail `changes` as keywords.
    async fn apply_marks(&self, message_ids: &[String], changes: &HashMap<String, bool>, mark: Mark<'_>) -> Result<()> {
        let locations = self.inner.store.locations(message_ids)?;
        let mut by_account: HashMap<&str, Vec<&MessageLocation>> = HashMap::new();
        for location in &locations {
            by_account.entry(location.account_id.as_str()).or_default().push(location);
        }
        let mut keywords = Vec::new();
        let mut missing = 0;
        for (account_id, here) in by_account {
            let record = self.inner.store.account(account_id)?;
            let Some((email, token)) = self.inner.exchange_login(&record).await? else {
                keywords.extend(here.iter().map(|l| l.id.clone()));
                continue;
            };
            let found = self.inner.write_categories(&email, &token, &here, mark).await?;
            let (done, lost): (Vec<&MessageLocation>, Vec<&MessageLocation>) =
                here.into_iter().partition(|l| l.message_id.as_ref().is_some_and(|id| found.contains(id)));
            missing += lost.len();
            let ids: Vec<String> = done.iter().map(|l| l.id.clone()).collect();
            for (keyword, on) in changes {
                self.inner.store.change_keyword(&ids, keyword, *on)?;
            }
            self.inner.emit_changed(&done.into_iter().cloned().collect::<Vec<_>>());
        }
        if !keywords.is_empty() {
            self.apply_keywords(&keywords, changes).await?;
        }
        if missing > 0 {
            return Err(Error::internal(format!("Exchange didn't find {missing} of these mails.")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_assignment_replaces_the_others() {
        let on = ["zugewiesen:mia".to_owned(), "erledigt".to_owned(), "zugewiesen:ben".to_owned()];
        let changes = assignment_changes(&on, Some("zugewiesen:ben"));
        assert_eq!(changes, HashMap::from([("zugewiesen:mia".to_owned(), false), ("zugewiesen:ben".to_owned(), true)]));
        let cleared = assignment_changes(&on, None);
        assert_eq!(cleared.len(), 2);
        assert!(cleared.values().all(|on| !on));
        assert!(!is_assignment("zugewiesen:") && !is_assignment("rechnungen"));
    }

    /// A fake EWS: answers each request with what `answer` makes of it, and hands the requests
    /// (head and body) to the test.
    async fn fake_ews(answer: fn(&str) -> String) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/EWS/Exchange.asmx", listener.local_addr().unwrap());
        let (seen, requests) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buffer = [0u8; 8192];
                loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string())
                            })
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0);
                        if rest.len() >= length {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&request).to_string();
                let body = answer(&text);
                let _ = seen.send(text);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        (url, requests)
    }

    /// One categorised mail, `<one@mail.example>`, whatever is asked; updates work.
    fn exchange(request: &str) -> String {
        if request.contains("<m:UpdateItem") {
            return r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><m:UpdateItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"><m:ResponseMessages><m:UpdateItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode></m:UpdateItemResponseMessage></m:ResponseMessages></m:UpdateItemResponse></s:Body></s:Envelope>"#.into();
        }
        // Reading back: Outlook has since marked it done, and someone took the assignment off.
        let categories = if request.contains("<t:Exists>") {
            "<t:String>Rot</t:String><t:String>Erledigt</t:String>"
        } else {
            "<t:String>Rot</t:String><t:String>Zugewiesen: Ben</t:String>"
        };
        crate::categories::tests::FOUND.replace(
            r#"<t:Categories><t:String>Rot</t:String><t:String>Zugewiesen: Mia Müller</t:String></t:Categories>"#,
            &format!("<t:Categories>{categories}</t:Categories>"),
        )
    }

    fn mail(engine: &Engine, inbox: &str, uid: u32, message_id: &str) -> String {
        let raw = format!(
            "From: Finn <finn@mail.example>\r\nTo: team@contoso.example\r\nSubject: Workshop\r\n\
             Message-ID: <{message_id}>\r\nContent-Type: text/plain\r\n\r\nHallo\r\n"
        );
        let parsed = crate::mime::parse(raw.as_bytes());
        engine
            .inner
            .store
            .insert_message("alex", inbox, uid, MessageFlags::default(), raw.len() as u64, None, &parsed)
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn microsoft_365_keeps_marks_as_outlook_categories() {
        let (_dir, engine, secrets) = super::super::shared_ops::tests::engine();
        super::super::shared_ops::tests::signed_in(&engine, &secrets, "alex", "team@contoso.example").await;
        let info = FolderInfo {
            path: "INBOX",
            name: "INBOX",
            role: Some(FolderRole::Inbox),
            delimiter: Some("/"),
            selectable: true,
            parent_ref: None,
        };
        let inbox = engine.inner.store.upsert_folder("alex", &info).unwrap();
        let one = mail(&engine, &inbox, 1, "one@mail.example");
        let (url, mut requests) = fake_ews(exchange).await;
        *engine.inner.ews_url.lock().unwrap() = url;
        let keywords = |id: &str| engine.inner.store.messages_by_ids(&[id.to_string()]).unwrap()[0].keywords.clone();

        engine.set_assignee(std::slice::from_ref(&one), Some("zugewiesen:mia_m+c3+bcller")).await.unwrap();
        let find = requests.recv().await.unwrap();
        assert!(find.to_ascii_lowercase().contains("x-anchormailbox: team@contoso.example"), "{find}");
        assert!(find.contains("authorization: Bearer token-alex"), "{find}");
        assert!(
            find.contains(r#"<t:DistinguishedFolderId Id="inbox"><t:Mailbox><t:EmailAddress>team@contoso.example"#)
        );
        assert!(find.contains("&lt;one@mail.example&gt;"), "{find}");
        let update = requests.recv().await.unwrap();
        assert!(
            update.contains(
                "<t:Categories><t:String>Rot</t:String><t:String>Zugewiesen: Mia Müller</t:String></t:Categories>"
            ),
            "Ben's assignment goes, Rot stays: {update}"
        );
        assert_eq!(keywords(&one), ["zugewiesen:mia_m+c3+bcller"]);

        // What Outlook says wins; an IMAP sync wouldn't touch it (see imap::sync_folder).
        let record = engine.inner.store.account("alex").unwrap();
        engine.inner.read_categories(&record).await.unwrap();
        assert!(requests.recv().await.unwrap().contains("<t:Exists>"));
        assert_eq!(keywords(&one), ["erledigt"]);

        // Mail Exchange doesn't have: an error, and nothing changes here.
        let gone = mail(&engine, &inbox, 2, "gone@mail.example");
        let error = engine.set_done(std::slice::from_ref(&gone), true).await.unwrap_err();
        assert!(error.message.contains("didn't find 1"), "{}", error.message);
        assert!(keywords(&gone).is_empty());
        // Nothing to change: no update is sent.
        engine.set_done(std::slice::from_ref(&one), false).await.unwrap();
        assert!(requests.try_recv().is_ok_and(|r| r.contains("<m:FindItem")));
        assert!(requests.recv().await.unwrap().contains("<m:FindItem"));
        assert!(requests.try_recv().is_err(), "no UpdateItem");
        assert!(keywords(&one).is_empty());
    }

    /// Tauri runs commands as spawned futures: these must stay `Send`.
    #[allow(dead_code)]
    fn marks_can_be_spawned(engine: Engine) {
        let ids = vec![String::new()];
        let other = engine.clone();
        let more = ids.clone();
        drop(tokio::spawn(async move { engine.set_assignee(&ids, Some("zugewiesen:mia")).await }));
        drop(tokio::spawn(async move { other.set_done(&more, true).await }));
    }
}
