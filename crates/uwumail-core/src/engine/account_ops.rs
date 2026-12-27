//! What a UwUMail server keeps for the person behind a mailbox: masked addresses, the own profile
//! picture, and sharing calendars with the people of the server. Only mailboxes that sign in over
//! JMAP to a server offering these have them; everything goes through the login the engine
//! holds, so no password or token ever reaches the page.

use serde::Serialize;

use super::*;
use crate::calendar::{Source as CalendarSource, jmap_cal};
use crate::jmap_backups::{self, BackupFilter, BackupPreview, BackupSearch, RestoreOutcome};
use crate::jmap_masked::{self, MaskedAddress, MaskedInput, MaskedOptions, MaskedPatch};
use crate::jmap_profile::{self, ProfileOptions, ProfilePatch, ProfilePicture};
use crate::jmap_uwudocs::{self, UwuDocsFiled, UwuDocsPatch, UwuDocsStatus};

/// How long the settings wait for one server to tell what it offers.
const FEATURES_WAIT: Duration = Duration::from_secs(4);

/// What a mailbox's UwUMail server keeps for the person; mailboxes without any are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerAccountFeatures {
    pub account_id: String,
    pub masked: Option<MaskedOptions>,
    pub profile: Option<ProfileOptions>,
    /// The person may search their own deleted mail in the server's backups.
    pub backups: bool,
    /// The document services its server can file mail in once connected (`uwudocs`, `paperless`,
    /// `papra`, see `jmap_uwudocs`); empty when it files nowhere.
    pub uwudocs: Vec<String>,
    /// The domains its mail may go to, when the server lets it send only to addresses it hosts
    /// (`internal_only`); `None` when it may send anywhere.
    pub internal_domains: Option<Vec<String>>,
}

impl Engine {
    /// The JMAP login of a mailbox, for what only its own server keeps.
    pub(super) async fn server_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap {
            return Err(Error::not_supported("This needs a mailbox on a UwUMail server."));
        }
        self.inner.jmap_client(account_id).await
    }

    /// Per mailbox on a UwUMail server, whether it makes masked addresses, keeps a profile
    /// picture and may only send to addresses on its server. Servers that can't be reached right now, or take too long, are left out.
    pub async fn server_account_features(&self) -> Result<Vec<ServerAccountFeatures>> {
        let accounts: Vec<_> =
            self.inner.store.accounts()?.into_iter().filter(|account| account.protocol == Protocol::Jmap).collect();
        let asks = accounts.into_iter().map(|account| async move {
            let ask = self.inner.jmap_client(&account.id);
            match tokio::time::timeout(FEATURES_WAIT, ask).await {
                Ok(Ok(client)) => {
                    let features = ServerAccountFeatures {
                        account_id: account.id.clone(),
                        masked: jmap_masked::options(&client),
                        profile: jmap_profile::options(&client),
                        backups: jmap_backups::available(&client),
                        uwudocs: client.session.uwudocs.clone(),
                        internal_domains: client.session.internal_domains.clone(),
                    };
                    (features.masked.is_some()
                        || features.profile.is_some()
                        || features.backups
                        || !features.uwudocs.is_empty()
                        || features.internal_domains.is_some())
                    .then_some(features)
                }
                Ok(Err(error)) => {
                    tracing::debug!("{} couldn't tell what its server offers: {error}", account.id);
                    None
                }
                Err(_) => None,
            }
        });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    pub async fn masked_addresses(&self, account_id: &str) -> Result<Vec<MaskedAddress>> {
        jmap_masked::list(&*self.server_client(account_id).await?).await
    }

    pub async fn create_masked_address(&self, account_id: &str, input: &MaskedInput) -> Result<MaskedAddress> {
        jmap_masked::create(&*self.server_client(account_id).await?, input).await
    }

    pub async fn update_masked_address(&self, account_id: &str, id: &str, patch: &MaskedPatch) -> Result<()> {
        jmap_masked::update(&*self.server_client(account_id).await?, id, patch).await
    }

    pub async fn profile_picture(&self, account_id: &str) -> Result<ProfilePicture> {
        jmap_profile::get(&*self.server_client(account_id).await?).await
    }

    /// Stores a new picture (a `data:` URI the page cropped) or removes it with `None`.
    pub async fn set_profile_picture(&self, account_id: &str, picture: Option<&str>) -> Result<ProfilePicture> {
        jmap_profile::set_picture(&*self.server_client(account_id).await?, picture).await
    }

    pub async fn update_profile_picture(&self, account_id: &str, patch: &ProfilePatch) -> Result<()> {
        jmap_profile::update(&*self.server_client(account_id).await?, patch).await
    }

    /// The mailbox's own mail in its server's backups, by headers and date.
    pub async fn search_backups(&self, account_id: &str, filter: &BackupFilter) -> Result<BackupSearch> {
        jmap_backups::search(&*self.server_client(account_id).await?, filter).await
    }

    pub async fn preview_backup_mail(&self, account_id: &str, ids: &[String]) -> Result<Vec<BackupPreview>> {
        jmap_backups::preview(&*self.server_client(account_id).await?, ids).await
    }

    /// Takes mail back from the backups into "Restored <date>", then syncs so the folder shows.
    pub async fn restore_backup_mail(&self, account_id: &str, ids: &[String]) -> Result<RestoreOutcome> {
        let outcome = jmap_backups::restore(&*self.server_client(account_id).await?, ids).await?;
        if !outcome.restored.is_empty() {
            self.sync_now(Some(account_id));
        }
        Ok(outcome)
    }

    pub async fn uwudocs_status(&self, account_id: &str) -> Result<UwuDocsStatus> {
        jmap_uwudocs::get(&*self.server_client(account_id).await?).await
    }

    pub async fn set_uwudocs(&self, account_id: &str, patch: &UwuDocsPatch) -> Result<UwuDocsStatus> {
        jmap_uwudocs::set(&*self.server_client(account_id).await?, patch).await
    }

    /// Files a mail (this device's message id) in the connected document service, or one of its
    /// attachments (the app's attachment id), through the mailbox's server. What went there already
    /// is refused unless `again`.
    pub async fn send_to_uwudocs(&self, message_id: &str, attachment_id: Option<&str>, again: bool) -> Result<()> {
        let (client, email_id) = self.uwudocs_mail(message_id).await?;
        let blob_id = match attachment_id {
            None => None,
            Some(attachment_id) => {
                let blobs = self.attachment_blobs(&client, message_id, &email_id).await?;
                let blob = blobs.into_iter().find(|(id, _)| id == attachment_id).map(|(_, blob)| blob);
                Some(blob.ok_or_else(|| Error::not_found("The server doesn't know this attachment."))?)
            }
        };
        jmap_uwudocs::send(&client, &email_id, blob_id.as_deref(), again).await
    }

    /// What of a mail went to the connected document service.
    pub async fn uwudocs_filed(&self, message_id: &str) -> Result<UwuDocsFiled> {
        let (client, email_id) = self.uwudocs_mail(message_id).await?;
        let filed = jmap_uwudocs::filed(&client, &email_id).await?;
        let mail = filed.contains(&None);
        let attachments = if filed.iter().any(Option::is_some) {
            let blobs = self.attachment_blobs(&client, message_id, &email_id).await?;
            blobs.into_iter().filter(|(_, blob)| filed.contains(&Some(blob.clone()))).map(|(id, _)| id).collect()
        } else {
            Vec::new()
        };
        Ok(UwuDocsFiled { mail, attachments })
    }

    /// The server a message lives on, and its id there.
    async fn uwudocs_mail(&self, message_id: &str) -> Result<(Arc<JmapClient>, String)> {
        let gone = || Error::not_found("This message no longer exists.");
        let location = self.inner.store.locations(&[message_id.to_string()])?.pop().ok_or_else(gone)?;
        let email_id = location.remote_id.ok_or_else(gone)?;
        Ok((self.server_client(&location.account_id).await?, email_id))
    }

    /// The app's attachment ids of a message with the server's blobs behind them.
    async fn attachment_blobs(
        &self,
        client: &JmapClient,
        message_id: &str,
        email_id: &str,
    ) -> Result<Vec<(String, String)>> {
        let message = self
            .inner
            .store
            .messages_by_ids(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let arguments = serde_json::json!({
            "accountId": client.account_id(),
            "ids": [email_id],
            "properties": ["attachments"],
            "bodyProperties": ["blobId", "cid", "name", "size"],
        });
        let responses = client.call(vec![("Email/get", arguments)]).await?;
        let parts = crate::ocr::server_parts(responses.get(0, "Email/get")?);
        Ok(parts
            .iter()
            .filter_map(|part| {
                let id = crate::ocr::attachment_for_blob(&part.blob_id, &parts, &message.attachments)?;
                Some((id, part.blob_id.clone()))
            })
            .collect())
    }

    /// The people of a mailbox's server to share its calendars with.
    pub async fn calendar_people(&self, account_id: &str) -> Result<Vec<Person>> {
        jmap_cal::people(&*self.server_client(account_id).await?).await
    }

    /// Shares a calendar with a person of its server at a level (`read`, `write`, `all`), or stops
    /// sharing it with them (`None`).
    pub async fn share_calendar(&self, calendar_id: &str, person_id: &str, level: Option<&str>) -> Result<()> {
        let (source, entry) = self.inner.calendar_entry(calendar_id).await?;
        if !matches!(source, CalendarSource::Jmap) || !entry.info.sharing.may_share {
            return Err(Error::invalid("This calendar can't be shared from here."));
        }
        let client = self.server_client(&entry.info.account_id).await?;
        jmap_cal::share_calendar(&client, &entry.remote, person_id, level).await?;
        self.inner.calendar_changed(Some(&entry.info.account_id));
        Ok(())
    }
}
