//! Receipts („Belege“, UwUMail-Server docs/jmap-receipts.md): only UwUMail servers find them, in
//! the mail of the login's own account while its parcels are on. The app lists them across those
//! mailboxes, marks, deletes and restores them, and saves their PDFs and exports. Mail ids are
//! this device's on the way out and the server's on the way in.

use super::*;
use crate::attachments::AttachmentFile;
use crate::jmap_receipts::{self, Receipt, ReceiptExport, ReceiptFilter, ReceiptPatch, ReceiptsSession};

/// How long one server may take to answer.
const ASK_WAIT: Duration = Duration::from_secs(8);
/// How long one server may take for a whole list (up to ten pages).
const LIST_WAIT: Duration = Duration::from_secs(30);

/// The receipts of a filter; `complete` is false when a mailbox stopped early or couldn't answer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReceiptList {
    pub receipts: Vec<Receipt>,
    pub complete: bool,
}

/// A mailbox with receipts, and how its server keeps them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptAccount {
    pub account_id: String,
    #[serde(flatten)]
    pub session: ReceiptsSession,
}

fn off() -> Error {
    Error::not_supported("This mailbox keeps no receipts.")
}

impl Engine {
    /// The mailboxes whose server keeps receipts; shared mailboxes never do, and servers that
    /// can't be asked right now are left out, unless none can (then it's an error).
    pub async fn receipt_accounts(&self) -> Result<Vec<ReceiptAccount>> {
        let accounts = self.inner.store.accounts()?;
        let asks =
            accounts.into_iter().filter(|account| account.protocol == Protocol::Jmap).map(|account| async move {
                let client = self.receipts_client(&account.id).await?;
                let session = client.session.receipts.clone().ok_or_else(off)?;
                Ok(vec![ReceiptAccount { account_id: account.id, session }])
            });
        found_or_failed(futures::future::join_all(asks).await)
    }

    /// The login of a mailbox with receipts.
    async fn receipts_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap
            || self.inner.jmap_share_of(account_id).is_some()
        {
            return Err(off());
        }
        let client = tokio::time::timeout(ASK_WAIT, self.inner.jmap_client(account_id))
            .await
            .map_err(|_| Error::connection("The mail server didn't answer in time."))??;
        if client.session.receipts.is_none() {
            return Err(off());
        }
        Ok(client)
    }

    /// The receipts the filter names, newest first: of one mailbox, or of all with receipts.
    /// `filter.email_id` is this device's message id; it asks only that mail's mailbox.
    pub async fn receipts(&self, account_id: Option<&str>, mut filter: ReceiptFilter) -> Result<ReceiptList> {
        let mut accounts: Vec<String> = match account_id {
            Some(id) => vec![id.to_owned()],
            None => self.inner.store.accounts()?.into_iter().map(|account| account.id).collect(),
        };
        if let Some(local) = filter.email_id.take() {
            let none = || Ok(ReceiptList { receipts: Vec::new(), complete: true });
            let Some(location) = self.inner.store.locations(&[local])?.pop() else { return none() };
            let Some(remote) = location.remote_id else { return none() };
            accounts.retain(|id| *id == location.account_id);
            filter.email_id = Some(remote);
        }
        // Mailboxes without receipts (any but UwUMail ones) are no error, just nothing.
        // All at once: an offline mailbox must not hold up the others (BL-2).
        let clients = futures::future::join_all(accounts.iter().map(|id| self.receipts_client(id))).await;
        let asked: Vec<_> =
            accounts.into_iter().zip(clients).filter_map(|(id, client)| Some((id, client.ok()?))).collect();
        let filter = &filter;
        let asks = asked.iter().map(|(account_id, client)| async move {
            let list = tokio::time::timeout(LIST_WAIT, jmap_receipts::list(client, filter))
                .await
                .map_err(|_| Error::connection("The mail server didn't answer in time."))??;
            Ok::<_, Error>((account_id, list))
        });
        let mut all = ReceiptList { receipts: Vec::new(), complete: true };
        let mut failed = None;
        let mut any = false;
        for answer in futures::future::join_all(asks).await {
            match answer {
                Ok((account_id, (list, complete))) => {
                    any = true;
                    all.complete &= complete;
                    all.receipts.extend(self.inner.with_local_receipt_ids(account_id, list));
                }
                Err(error) => {
                    tracing::debug!("A mailbox couldn't list its receipts: {error}");
                    all.complete = false;
                    failed = Some(error);
                }
            }
        }
        // Only when none could answer is it an error; else the list says it isn't complete.
        if let (false, Some(error)) = (any, failed) {
            return Err(error);
        }
        all.receipts.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.created.cmp(&a.created)));
        Ok(all)
    }

    /// Marks one business, remembers its payee or takes it back from the trash.
    pub async fn update_receipt(&self, account_id: &str, id: &str, patch: &ReceiptPatch) -> Result<()> {
        jmap_receipts::update(&*self.receipts_client(account_id).await?, id, patch).await?;
        self.inner.emit(EngineEvent::ReceiptsChanged {});
        Ok(())
    }

    /// Deletes one; a business receipt goes to the trash. Returns until when it waits there.
    pub async fn delete_receipt(&self, account_id: &str, id: &str) -> Result<Option<String>> {
        let until = jmap_receipts::destroy(&*self.receipts_client(account_id).await?, id).await?;
        self.inner.emit(EngineEvent::ReceiptsChanged {});
        Ok(until)
    }

    /// The CSV or ZIP the server made, in the cache, to save.
    pub async fn export_receipts(&self, account_id: &str, input: &ReceiptExport) -> Result<AttachmentFile> {
        let (filename, bytes) = jmap_receipts::export(&*self.receipts_client(account_id).await?, input).await?;
        let mime_type = if input.format == "zip" { "application/zip" } else { "text/csv" };
        self.receipt_file(account_id, filename, mime_type, &bytes)
    }

    /// A receipt's PDF (by its server blob id), in the cache, to save.
    pub async fn receipt_document(&self, account_id: &str, blob_id: &str, name: &str) -> Result<AttachmentFile> {
        let (filename, bytes) =
            jmap_receipts::document(&*self.receipts_client(account_id).await?, blob_id, name).await?;
        self.receipt_file(account_id, filename, "application/pdf", &bytes)
    }

    fn receipt_file(
        &self,
        account_id: &str,
        filename: String,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<AttachmentFile> {
        let path = self.inner.attachments.store_message(&format!("receipts-{account_id}"), &filename, bytes)?;
        Ok(AttachmentFile {
            path,
            filename,
            mime_type: mime_type.into(),
            size: bytes.len() as u64,
            // Always .pdf, .csv or .zip (`jmap_receipts::with_extension`).
            dangerous: false,
        })
    }
}

impl Inner {
    /// The server's email ids as this device's message ids; mail not stored here is left out.
    fn with_local_receipt_ids(&self, account_id: &str, mut list: Vec<Receipt>) -> Vec<Receipt> {
        let remote: Vec<String> = list
            .iter()
            .flat_map(|receipt| {
                receipt.email_ids.iter().cloned().chain(receipt.documents.iter().filter_map(|d| d.email_id.clone()))
            })
            .collect();
        let local = self.store.ids_by_remote(account_id, &remote).unwrap_or_default();
        for receipt in &mut list {
            receipt.account_id = account_id.to_owned();
            receipt.email_ids = receipt.email_ids.iter().filter_map(|remote| local.get(remote).cloned()).collect();
            for document in &mut receipt.documents {
                document.email_id = document.email_id.as_ref().and_then(|remote| local.get(remote).cloned());
            }
        }
        list
    }
}
