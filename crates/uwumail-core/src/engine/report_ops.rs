//! The report overview (`crate::reports`): which mailboxes collect their DMARC/TLS reports there,
//! and reading those reports, a few at a time, from the raw mails.

use futures::StreamExt;

use super::*;
use crate::reports::{self, ReadReport};

/// Report mails read per call; the UI asks again while some are left.
const READ_PER_CALL: usize = 25;
/// Downloads at once.
const PARALLEL: usize = 4;
/// A failed download is tried again after this long.
const RETRY_AFTER: i64 = 60 * 60;

impl Engine {
    pub fn report_accounts(&self) -> Result<Vec<ReportAccount>> {
        self.inner.store.report_accounts(mime::now())
    }

    /// Whether a mailbox's reports go to the overview instead of its lists; the lists and folder
    /// counts load again (`mail:changed`).
    pub fn set_reports_separate(&self, account_id: &str, separate: bool) -> Result<()> {
        self.inner.store.account(account_id)?;
        self.inner.store.set_reports_separate(account_id, separate)?;
        self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        Ok(())
    }

    /// The reports of the last `days` (1..=400) of the mailboxes that collect them; reads up to
    /// [`READ_PER_CALL`] that weren't yet first.
    pub async fn report_overview(&self, days: u32) -> Result<ReportOverview> {
        let days = days.clamp(1, 400);
        let now = mime::now();
        let rows = self.inner.store.report_rows(now - i64::from(days) * 24 * 60 * 60)?;
        let open = |row: &crate::store::ReportRow| {
            row.json.is_none() && (row.error.is_none() || row.retry_at.is_some_and(|at| at <= now))
        };
        let (mut todo, mut rest) = (Vec::new(), Vec::new());
        for row in rows {
            if todo.len() < READ_PER_CALL && open(&row) { todo.push(row) } else { rest.push(row) }
        }
        // Owned rows: a stream of borrowed ones makes the future too picky about lifetimes to
        // be `Send` for a Tauri command.
        let reads = futures::stream::iter(todo)
            .map(|row| async move {
                let read = self.read_report(&row).await;
                (row, read)
            })
            .buffer_unordered(PARALLEL)
            .collect::<Vec<_>>()
            .await;

        let (mut pending, mut unreadable) = (0u32, 0u32);
        let mut read = Vec::new();
        for (row, result) in reads {
            let saved = match &result {
                Ok(parsed) => self.inner.store.save_report(&row.message_id, &row.account_id, Ok(parsed), None),
                Err((error, retry)) => {
                    let retry_at = retry.then_some(now + RETRY_AFTER);
                    self.inner.store.save_report(&row.message_id, &row.account_id, Err(error), retry_at)
                }
            };
            if let Err(error) = saved {
                // E.g. the mail went meanwhile.
                tracing::debug!("Couldn't keep a read report: {error}");
            }
            match result {
                Ok(report) => read.push(ReadReport { message_id: row.message_id, date: row.date, report }),
                Err(_) => unreadable += 1,
            }
        }
        for row in rest {
            if open(&row) {
                pending += 1;
                continue;
            }
            match row.json.as_deref().and_then(|json| serde_json::from_str(json).ok()) {
                Some(report) => read.push(ReadReport { message_id: row.message_id, date: row.date, report }),
                None => unreadable += 1,
            }
        }
        Ok(reports::overview(days, pending, unreadable, read))
    }

    /// One report mail, read from its raw message. Err: why not, and whether to try again later.
    async fn read_report(&self, row: &crate::store::ReportRow) -> std::result::Result<reports::Parsed, (String, bool)> {
        if row.size > reports::MAX_RAW as u64 {
            return Err(("too large".into(), false));
        }
        let location = match self.inner.store.locations(std::slice::from_ref(&row.message_id)) {
            Ok(mut found) => found.pop().ok_or(("gone".to_string(), false))?,
            Err(error) => return Err((error.to_string(), true)),
        };
        let raw = self.inner.raw_message(&location).await.map_err(|error| (error.to_string(), true))?;
        // Unpacking and deserializing up to 8 MB stays off the async workers.
        tokio::task::spawn_blocking(move || reports::parse(&raw))
            .await
            .map_err(|error| (error.to_string(), true))?
            .map_err(|error| (error, false))
    }
}

impl Inner {
    /// New mail without the reports of a mailbox that collects them in the overview: those
    /// don't notify (see `without_hidden`).
    pub(super) fn without_reports(&self, account_id: &str, mut mails: Vec<Message>) -> Vec<Message> {
        if self.store.reports_separate(account_id).unwrap_or(false) {
            mails.retain(|m| reports::kind_of(&m.subject, &m.attachments).is_none());
        }
        mails
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri runs commands as spawned futures: this must stay `Send` (a stream of borrowed rows
    /// once made it fail there, and only there).
    #[allow(dead_code)]
    fn overview_can_be_spawned(engine: Engine) {
        drop(tokio::spawn(async move { engine.report_overview(7).await }));
    }
}
