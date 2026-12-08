//! Approvals AI assistants wait for, and the note on drafts they wrote, for JMAP accounts on a
//! UwUMail server with `urn:uwumail:jmap:mcp` (see `jmap_mcp`). Other accounts have none.
//!
//! A sync looks at the approvals at the first sync after start and whenever a push named
//! `McpApproval`. New pending ones after that first look notify (`ApprovalsChanged.notices`); so
//! does an `McpApprovalRequest` push, which comes over Web Push only. Each approval rings once.

use super::*;
use crate::jmap_mcp::{self, Approval, ApprovalNotice};

/// How long the list waits for one account's server.
const SERVER_WAIT: Duration = Duration::from_secs(15);

/// What the engine remembers about approvals, in memory only.
#[derive(Default)]
pub(super) struct ApprovalState {
    /// Accounts whose approvals were looked at since start or since a push said they changed.
    checked: HashSet<String>,
    /// Per account, the pending approvals at the last look; none before the first look.
    seen: HashMap<String, HashSet<String>>,
    /// Approvals that rang already, as (account, approval).
    notified: HashSet<(String, String)>,
}

impl ApprovalState {
    /// Takes the pending approvals of one look and says which of them ring: those new since the
    /// last look that haven't rung yet. The first look only learns what waits.
    fn look(&mut self, account_id: &str, pending: &[&Approval]) -> Vec<ApprovalNotice> {
        let ids: HashSet<String> = pending.iter().map(|a| a.id.clone()).collect();
        let notices = match self.seen.get(account_id) {
            None => Vec::new(),
            Some(before) => pending
                .iter()
                .filter(|a| !before.contains(&a.id))
                .filter(|a| self.notified.insert((account_id.to_string(), a.id.clone())))
                .map(|a| ApprovalNotice::of(a))
                .collect(),
        };
        // Decided ones won't ring again anyway; the set stays small.
        self.notified.retain(|(account, id)| account != account_id || ids.contains(id));
        self.seen.insert(account_id.to_string(), ids);
        notices
    }

    /// Whether a pushed request still has to ring, and remembers that it did.
    fn rings(&mut self, account_id: &str, approval_id: &str) -> bool {
        if let Some(seen) = self.seen.get_mut(account_id) {
            seen.insert(approval_id.to_string());
        }
        self.notified.insert((account_id.to_string(), approval_id.to_string()))
    }
}

impl Engine {
    /// The approvals of every account that has them: pending ones and those of the last 7 days,
    /// newest first. A server that can't be asked now is left out.
    pub async fn mcp_approvals(&self) -> Result<Vec<Approval>> {
        let accounts: Vec<String> = self
            .inner
            .store
            .accounts()?
            .into_iter()
            .filter(|account| account.protocol == Protocol::Jmap)
            .map(|account| account.id)
            .collect();
        let asks = accounts.iter().map(|account_id| async move {
            let work = async {
                let client = self.inner.jmap_client(account_id).await?;
                if client.session.mcp.is_none() {
                    return Ok(Vec::new());
                }
                jmap_mcp::list(&client, account_id).await
            };
            match tokio::time::timeout(SERVER_WAIT, work).await {
                Ok(Ok(approvals)) => approvals,
                Ok(Err(error)) => {
                    tracing::info!("Couldn't read the approvals of {account_id}: {error}");
                    Vec::new()
                }
                Err(_) => Vec::new(),
            }
        });
        let mut approvals: Vec<Approval> = futures::future::join_all(asks).await.into_iter().flatten().collect();
        approvals.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
        Ok(approvals)
    }

    /// One approval, read again from its server.
    pub async fn mcp_approval(&self, account_id: &str, approval_id: &str) -> Result<Approval> {
        jmap_mcp::check_id(approval_id)?;
        let client = self.inner.mcp_client(account_id).await?;
        jmap_mcp::get(&client, account_id, approval_id).await?.ok_or_else(|| Error::not_found("This approval is gone."))
    }

    /// Approves (`approve`) or declines a pending approval. On yes the server does it at once; the
    /// answer says what became of it.
    pub async fn mcp_decide(&self, account_id: &str, approval_id: &str, approve: bool) -> Result<Approval> {
        jmap_mcp::check_id(approval_id)?;
        let client = self.inner.mcp_client(account_id).await?;
        if approve && client.session.mcp.is_some_and(|mcp| !mcp.enabled) {
            return Err(Error::not_supported("AI assistants are switched off for this mailbox."));
        }
        let decided = jmap_mcp::decide(&client, account_id, approval_id, approve).await;
        // Whatever happened, the list is read again.
        self.inner.emit(EngineEvent::ApprovalsChanged { account_id: account_id.to_string(), notices: Vec::new() });
        let decided = decided?;
        if decided.status == "approved" {
            // A mail went out or mails were deleted: the mailbox shows it soon.
            self.sync_now(Some(account_id));
        }
        Ok(decided)
    }

    /// Who wrote a draft, when an AI assistant did (`$aiDraft`): asked of the server for the name.
    /// `None` for the person's own drafts and for mailboxes without AI assistants.
    pub async fn ai_draft(&self, message_id: &str) -> Result<Option<AiDraft>> {
        let Some(message) = self.inner.store.messages_by_ids(&[message_id.to_string()])?.pop() else {
            return Ok(None);
        };
        if !message.keywords.iter().any(|keyword| keyword == crate::jmap::AI_DRAFT) {
            return Ok(None);
        }
        let Some(remote_id) = self.inner.store.locations(&[message_id.to_string()])?.pop().and_then(|l| l.remote_id)
        else {
            return Ok(None);
        };
        let asked = async {
            let client = self.inner.jmap_client(&message.account_id).await?;
            if client.session.mcp.is_none() {
                return Ok(None);
            }
            jmap_mcp::ai_draft(&client, &remote_id).await.map(Some)
        };
        Ok(match tokio::time::timeout(SERVER_WAIT, asked).await {
            // The server says nobody wrote it: it's the person's.
            Ok(Ok(Some(None))) => None,
            Ok(Ok(Some(Some(name)))) => Some(AiDraft { connection_name: name }),
            // The keyword says so, but the name can't be asked now.
            Ok(Ok(None)) | Ok(Err(_)) | Err(_) => Some(AiDraft { connection_name: None }),
        })
    }
}

impl Inner {
    /// The client of an account whose server has approvals.
    async fn mcp_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if self.store.account(account_id)?.protocol != Protocol::Jmap {
            return Err(Error::not_supported("This mailbox has no AI assistants."));
        }
        let client = self.jmap_client(account_id).await?;
        if client.session.mcp.is_none() {
            return Err(Error::not_supported("This mailbox has no AI assistants."));
        }
        Ok(client)
    }

    /// A push named `McpApproval`: the sync it starts looks at the approvals again.
    pub(super) fn approvals_changed(&self, account_id: &str) {
        self.approvals.lock().unwrap().checked.remove(account_id);
    }

    /// After a sync: looks at the approvals when that's due, and rings for new pending ones.
    pub(super) async fn check_approvals(&self, client: &JmapClient, account_id: &str) {
        if client.session.mcp.is_none() || !self.approvals.lock().unwrap().checked.insert(account_id.to_string()) {
            return;
        }
        match jmap_mcp::list(client, account_id).await {
            Ok(approvals) => {
                let pending: Vec<&Approval> = approvals.iter().filter(|a| a.is_pending()).collect();
                let notices = self.approvals.lock().unwrap().look(account_id, &pending);
                self.emit(EngineEvent::ApprovalsChanged { account_id: account_id.to_string(), notices });
            }
            Err(error) => {
                tracing::info!("Couldn't read the approvals of {account_id}: {error}");
                self.approvals.lock().unwrap().checked.remove(account_id);
            }
        }
    }

    /// An `McpApprovalRequest` push: rings for the approval unless it rang already. The approval is
    /// read again from the server; when that fails, the pushed sentence stands in.
    pub(super) async fn approval_requested(&self, client: &JmapClient, account_id: &str, pushed: ApprovalNotice) {
        // Only an id the server could have given; anything else names no approval.
        if client.session.mcp.is_none() || !jmap_mcp::is_id(&pushed.approval_id) {
            return;
        }
        let notice = match jmap_mcp::get(client, account_id, &pushed.approval_id).await {
            Ok(Some(approval)) if approval.is_pending() => ApprovalNotice::of(&approval),
            // Decided elsewhere already, or gone.
            Ok(_) => {
                self.emit(EngineEvent::ApprovalsChanged { account_id: account_id.to_string(), notices: Vec::new() });
                return;
            }
            Err(error) => {
                tracing::info!("Couldn't read the pushed approval of {account_id}: {error}");
                pushed
            }
        };
        let rings = self.approvals.lock().unwrap().rings(account_id, &notice.approval_id);
        let notices = if rings { vec![notice] } else { Vec::new() };
        self.emit(EngineEvent::ApprovalsChanged { account_id: account_id.to_string(), notices });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn approval(id: &str) -> Approval {
        jmap_mcp::read_approval(
            "acc",
            &json!({ "id": id, "kind": "delete", "status": "pending", "summary": format!("wants {id}"),
                     "details": { "emails": [] }, "createdAt": "2026-12-07T10:00:00Z" }),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn an_id_that_cant_be_one_is_refused_before_any_request() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        // No account "acc" exists: an id that passed would end as not found, not as invalid.
        for bad in ["", "q/1", "q 1", "../q1"] {
            assert_eq!(engine.mcp_decide("acc", bad, false).await.unwrap_err().code, ErrorCode::InvalidInput);
            assert_eq!(engine.mcp_approval("acc", bad).await.unwrap_err().code, ErrorCode::InvalidInput);
        }
        assert_ne!(engine.mcp_decide("acc", "q1", false).await.unwrap_err().code, ErrorCode::InvalidInput);
    }

    #[test]
    fn rings_once_for_each_new_approval_after_the_first_look() {
        let mut state = ApprovalState::default();
        let (q1, q2, q3) = (approval("q1"), approval("q2"), approval("q3"));
        // The first look after start only learns what waits: the list shows it.
        assert!(state.look("acc", &[&q1]).is_empty());
        let notices = state.look("acc", &[&q1, &q2]);
        assert_eq!(notices.iter().map(|n| n.approval_id.as_str()).collect::<Vec<_>>(), ["q2"]);
        assert!(state.look("acc", &[&q1, &q2]).is_empty(), "never twice");
        // A pushed request rings once, and the next look knows it.
        assert!(state.rings("acc", "q3"));
        assert!(!state.rings("acc", "q3"));
        assert!(state.look("acc", &[&q1, &q2, &q3]).is_empty());
        // Pushed before the first look (a process started by the push): the look doesn't ring again.
        let mut fresh = ApprovalState::default();
        assert!(fresh.rings("acc", "q3"));
        assert!(fresh.look("acc", &[&q3]).is_empty());
        let q4 = approval("q4");
        assert_eq!(fresh.look("acc", &[&q3, &q4]).len(), 1);
    }
}
