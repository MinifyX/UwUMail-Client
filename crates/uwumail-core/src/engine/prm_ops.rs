//! People data on contacts of a UwUMail server (`jmap_prm`): entries, the mail with a contact, the
//! vCard export and the calendars plans go to. Only the own account of a server has them. The app
//! speaks in app ids (`acc:remote`); the server's ids are turned into those both ways here.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::*;
use crate::contacts::{app_id, split_id};
use crate::jmap_prm::{self, PrmSettings};

/// A mail with a contact, as the app shows it in the history.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactMailItem {
    #[serde(flatten)]
    pub mail: jmap_prm::ContactMail,
    /// This device's message id; none while the mail isn't stored here.
    pub local_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactMails {
    pub mails: Vec<ContactMailItem>,
    pub has_more: bool,
}

/// The server's ids of an entry as app ids.
fn entry_to_app(account_id: &str, mut entry: Value) -> Value {
    for key in ["id", "relatedContactId", "pairId", "calendarEventId"] {
        if let Some(id) = entry.get(key).and_then(Value::as_str).map(String::from) {
            entry[key] = json!(app_id(account_id, &id));
        }
    }
    if let Some(ids) = entry.get_mut("contactIds").and_then(Value::as_array_mut) {
        for id in ids.iter_mut() {
            if let Some(remote) = id.as_str().map(String::from) {
                *id = json!(app_id(account_id, &remote));
            }
        }
    }
    entry
}

/// An app id of a contact of this account as the server's id.
fn remote_of<'a>(account_id: &str, id: &'a str) -> Result<&'a str> {
    let (account, remote) = split_id(id)?;
    if account != account_id {
        return Err(Error::invalid("An entry can only name contacts of the same mailbox."));
    }
    Ok(remote)
}

/// The contact ids of an entry or a change as the server's.
fn entry_to_remote(account_id: &str, entry: &mut Map<String, Value>) -> Result<()> {
    if let Some(ids) = entry.get_mut("contactIds") {
        let list = ids.as_array().ok_or_else(|| Error::invalid("An entry needs a contact."))?;
        let remote: Result<Vec<Value>> =
            list.iter().map(|id| Ok(json!(remote_of(account_id, id.as_str().unwrap_or_default())?))).collect();
        *ids = Value::Array(remote?);
    }
    if let Some(related) = entry.get_mut("relatedContactId").filter(|related| !related.is_null()) {
        *related = json!(remote_of(account_id, related.as_str().unwrap_or_default())?);
    }
    Ok(())
}

/// A calendar choice of the settings: `auto`, `off` and ids, as app ids or the server's.
fn calendar_to_app(account_id: &str, choice: String) -> String {
    if choice == "auto" || choice == "off" { choice } else { app_id(account_id, &choice) }
}

fn calendar_to_remote(account_id: &str, choice: &str) -> Result<String> {
    match choice {
        "auto" | "off" => Ok(choice.to_string()),
        id => Ok(remote_of(account_id, id)?.to_string()),
    }
}

impl Engine {
    /// The client of an account whose server keeps people data.
    async fn prm_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        let client = self.inner.jmap_client(account_id).await?;
        if !client.session.prm {
            return Err(Error::not_supported("This mailbox keeps no notes on contacts."));
        }
        Ok(client)
    }

    /// PRM 2's methods (`jmap_prm::page_call`), answered as they came.
    pub async fn prm_call(&self, account_id: &str, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
        jmap_prm::page_call(&*self.prm_client(account_id).await?, calls).await
    }

    /// Uploads a chat export (base64) for `Prm/importChat` and returns its blob id.
    pub async fn prm_upload(&self, account_id: &str, base64: &str, mime_type: &str) -> Result<String> {
        use base64::Engine as _;
        if base64.len() > jmap_prm::MAX_CHAT_EXPORT / 3 * 4 + 4 {
            return Err(Error::invalid("A chat export may be at most 50 MB."));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64)
            .map_err(|_| Error::invalid("That file could not be read."))?;
        let mime_type = if matches!(mime_type, "text/plain" | "application/zip") { mime_type } else { "text/plain" };
        let client = self.prm_client(account_id).await?;
        if !client.session.prm_channels {
            return Err(Error::not_supported("This server keeps no channels for contacts."));
        }
        client.upload(bytes, mime_type).await
    }

    /// Every entry of a contact, newest first.
    pub async fn contact_entries(&self, card_id: &str) -> Result<Vec<Value>> {
        let (account_id, remote) = split_id(card_id)?;
        let client = self.prm_client(account_id).await?;
        let entries = jmap_prm::entries(&client, remote).await?;
        Ok(entries.into_iter().map(|entry| entry_to_app(account_id, entry)).collect())
    }

    /// Adds an entry to the contacts it names (all of one mailbox) and returns its id.
    pub async fn create_contact_entry(&self, entry: Map<String, Value>) -> Result<String> {
        let mut entry = entry;
        let first = entry
            .get("contactIds")
            .and_then(Value::as_array)
            .and_then(|ids| ids.first())
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid("An entry needs a contact."))?;
        let account_id = split_id(first)?.0.to_string();
        entry_to_remote(&account_id, &mut entry)?;
        let client = self.prm_client(&account_id).await?;
        let id = jmap_prm::create_entry(&client, entry).await?;
        self.inner.contacts_changed(&account_id);
        Ok(app_id(&account_id, &id))
    }

    pub async fn update_contact_entry(&self, entry_id: &str, patch: Map<String, Value>) -> Result<()> {
        let (account_id, remote) = split_id(entry_id)?;
        let mut patch = patch;
        entry_to_remote(account_id, &mut patch)?;
        let client = self.prm_client(account_id).await?;
        jmap_prm::update_entry(&client, remote, patch).await?;
        self.inner.contacts_changed(account_id);
        Ok(())
    }

    pub async fn destroy_contact_entry(&self, entry_id: &str) -> Result<()> {
        let (account_id, remote) = split_id(entry_id)?;
        let client = self.prm_client(account_id).await?;
        jmap_prm::destroy_entry(&client, remote).await?;
        self.inner.contacts_changed(account_id);
        Ok(())
    }

    /// A page of the mail with a contact, newest first, with this device's ids where it has them.
    pub async fn contact_mails(&self, card_id: &str, position: usize) -> Result<ContactMails> {
        let (account_id, remote) = split_id(card_id)?;
        let client = self.prm_client(account_id).await?;
        let (mails, has_more) = jmap_prm::contact_mails(&client, remote, position).await?;
        let remote_ids: Vec<String> = mails.iter().map(|mail| mail.id.clone()).collect();
        let local = self.inner.store.ids_by_remote(account_id, &remote_ids).unwrap_or_default();
        let mails =
            mails.into_iter().map(|mail| ContactMailItem { local_id: local.get(&mail.id).cloned(), mail }).collect();
        Ok(ContactMails { mails, has_more })
    }

    /// A contact as a vCard file in the cache, ready to be saved where the user picks.
    pub async fn contact_vcard(&self, card_id: &str) -> Result<attachments::AttachmentFile> {
        let (account_id, _) = split_id(card_id)?;
        let client = self.prm_client(account_id).await?;
        let card = self.contact_card(card_id).await?;
        let blob = card
            .get("uwuVcardBlobId")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::not_found("This contact has no vCard to export."))?;
        let name = super::contacts_ops::card_name(&card).unwrap_or_default();
        let name = name.trim();
        let filename = attachments::safe_filename(&format!("{}.vcf", if name.is_empty() { "Kontakt" } else { name }));
        let bytes = jmap_prm::vcard_download(&client, blob, &filename).await?;
        let path = self.inner.attachments.store_message(&format!("vcard-{card_id}"), &filename, &bytes)?;
        Ok(attachments::AttachmentFile {
            path,
            filename,
            mime_type: "text/vcard".into(),
            size: bytes.len() as u64,
            dangerous: false,
        })
    }

    /// The calendars activities and reminders of an account go to.
    pub async fn prm_settings(&self, account_id: &str) -> Result<PrmSettings> {
        let client = self.prm_client(account_id).await?;
        let settings = jmap_prm::parse_settings(&crate::jmap_settings::load(&client).await?.values);
        Ok(PrmSettings {
            activities_calendar: calendar_to_app(account_id, settings.activities_calendar),
            reminders_calendar: calendar_to_app(account_id, settings.reminders_calendar),
        })
    }

    pub async fn set_prm_settings(&self, account_id: &str, settings: PrmSettings) -> Result<()> {
        let client = self.prm_client(account_id).await?;
        let mut changes = Map::new();
        changes.insert(
            jmap_prm::SETTING_ACTIVITIES.into(),
            json!(calendar_to_remote(account_id, &settings.activities_calendar)?),
        );
        changes.insert(
            jmap_prm::SETTING_REMINDERS.into(),
            json!(calendar_to_remote(account_id, &settings.reminders_calendar)?),
        );
        let saved = crate::jmap_settings::save(&client, &changes, None).await?;
        if !saved.ok {
            return Err(Error::invalid("The server didn't take these calendars."));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_speak_in_app_ids() {
        let entry = entry_to_app(
            "a1",
            json!({ "id": "y1", "contactIds": ["k1", "k2"], "relatedContactId": "k3", "pairId": null }),
        );
        assert_eq!(entry["id"], "a1:y1");
        assert_eq!(entry["contactIds"], json!(["a1:k1", "a1:k2"]));
        assert_eq!(entry["relatedContactId"], "a1:k3");
        assert_eq!(entry["pairId"], Value::Null);

        let mut new = json!({ "contactIds": ["a1:k1"], "relatedContactId": "a1:k3" });
        entry_to_remote("a1", new.as_object_mut().unwrap()).unwrap();
        assert_eq!(new, json!({ "contactIds": ["k1"], "relatedContactId": "k3" }));
        let mut other = json!({ "contactIds": ["a2:k1"] });
        assert!(entry_to_remote("a1", other.as_object_mut().unwrap()).is_err());
        assert_eq!(calendar_to_remote("a1", "a1:c4").unwrap(), "c4");
        assert_eq!(calendar_to_app("a1", "off".into()), "off");
    }

    #[test]
    fn contact_events_name_their_contact() {
        use crate::model::OccurrencePrm;
        let prm = OccurrencePrm::from_jmap(
            Some(&json!({ "kind": "reminder", "entryId": "y1", "contactIds": ["k4", "k5"] })),
            "a1",
        );
        assert_eq!(prm, Some(OccurrencePrm { kind: "reminder".into(), contact_id: Some("a1:k4".into()) }));
        assert_eq!(OccurrencePrm::from_jmap(Some(&json!({ "kind": "party" })), "a1"), None);
        assert_eq!(OccurrencePrm::from_jmap(None, "a1"), None);
    }
}
