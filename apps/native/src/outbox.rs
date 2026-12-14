//! What the composer hands to the engine (engine.rs): saving, deleting, sending and scheduling
//! one draft, one step after the other.
//!
//! Each open draft gets its own [`Lane`], a task on the engine's runtime that works through the
//! steps in the order they were asked for. It alone knows the draft's key (its Message-ID), so a
//! second save never starts before the first one has said which key it got, and a send or a
//! delete always finds the latest saved version. Results come back on Slint's event loop.

use std::sync::Arc;

use tokio::sync::mpsc;
use uwumail_core::Engine;
use uwumail_core::model::OutgoingMessage;

use crate::engine::Online;

/// One step for a draft.
pub enum Job {
    /// Save it (again): the saved version replaces the one before.
    Save(OutgoingMessage),
    /// Remove every saved version of it from this account.
    Delete {
        account_id: String,
    },
    Send(OutgoingMessage),
    /// Send it at this time (Unix milliseconds).
    Later(OutgoingMessage, i64),
}

/// Which step a result belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Save,
    Delete,
    Send,
    Later,
}

impl Job {
    pub fn kind(&self) -> Kind {
        match self {
            Job::Save(_) => Kind::Save,
            Job::Delete { .. } => Kind::Delete,
            Job::Send(_) => Kind::Send,
            Job::Later(..) => Kind::Later,
        }
    }
}

/// Called on Slint's event loop with the step's kind and its result.
pub type Reply = Box<dyn FnOnce(Kind, Result<(), String>) + Send>;

pub struct Lane {
    jobs: mpsc::UnboundedSender<(Job, Reply)>,
}

impl Lane {
    /// A lane for a new draft (not saved yet). It ends once it is dropped and its steps are done.
    pub fn open(online: &Arc<Online>) -> Self {
        let (jobs, mut queue) = mpsc::unbounded_channel::<(Job, Reply)>();
        let engine = online.engine.clone();
        online.run(
            async move {
                let mut key = None;
                while let Some((job, reply)) = queue.recv().await {
                    let kind = job.kind();
                    let result = step(&engine, &mut key, job).await.map_err(|e| e.to_string());
                    let _ = slint::invoke_from_event_loop(move || reply(kind, result));
                }
            },
            |()| {},
        );
        Lane { jobs }
    }

    pub fn push(&self, job: Job, reply: Reply) {
        // The lane's task only ends when this sender is gone.
        let _ = self.jobs.send((job, reply));
    }
}

/// Does one step. `key` is the draft's key on the server, `None` until it was saved.
async fn step(engine: &Engine, key: &mut Option<String>, job: Job) -> uwumail_core::Result<()> {
    match job {
        Job::Save(mut message) => {
            message.draft_key = key.clone();
            let saved = engine.save_draft(message).await?;
            *key = Some(saved.draft_key);
        }
        Job::Delete { account_id } => {
            if let Some(draft) = key.as_deref() {
                engine.delete_draft(&account_id, draft).await?;
            }
            *key = None;
        }
        // Both remove the saved draft themselves; it stays when sending fails.
        Job::Send(mut message) => {
            message.draft_key = key.clone();
            engine.send(message).await?;
            *key = None;
        }
        Job::Later(mut message, at) => {
            message.draft_key = key.clone();
            engine.send_later(message, &rfc3339(at)).await?;
            *key = None;
        }
    }
    Ok(())
}

/// Unix milliseconds as RFC 3339 in UTC, as `Engine::send_later` takes them.
fn rfc3339(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis).unwrap_or_default().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_go_out_as_rfc3339() {
        assert_eq!(rfc3339(1_797_318_000_000), "2026-12-15T07:00:00+00:00");
    }
}
