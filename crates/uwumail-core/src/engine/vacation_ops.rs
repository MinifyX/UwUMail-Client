//! Out-of-office replies of every mailbox at one place (see `crate::vacation`): JMAP accounts
//! whose server keeps one (own and shared), Microsoft 365 work accounts and their shared
//! mailboxes over EWS. Everything else says why not, so the page can tell the person.

use serde::{Deserialize, Serialize};

use super::*;
use crate::vacation::{self, Vacation};

/// How long the overview waits for one mailbox: a slow server mustn't hold up the others.
const VACATION_WAIT: Duration = Duration::from_secs(8);

/// Where a mailbox keeps its out-of-office reply, or why UwUMail can't set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VacationSupport {
    /// JMAP `VacationResponse`.
    Jmap,
    /// Exchange over EWS.
    Exchange,
    /// A JMAP server that doesn't keep one for this mailbox (or a read-only share).
    NotOffered,
    /// A personal Microsoft account: its reply is set on outlook.com.
    MicrosoftPersonal,
    /// Gmail: set in Gmail's settings.
    Google,
    /// IMAP has no out-of-office reply: set at the provider.
    Imap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountVacation {
    pub account_id: String,
    pub support: VacationSupport,
    /// The reply as the server keeps it; `None` where unsupported or unreachable.
    pub vacation: Option<Vacation>,
    /// Why it couldn't be read right now.
    pub error: Option<String>,
}

enum Target {
    Jmap(Arc<JmapClient>),
    Exchange { email: String, token: String },
    None(VacationSupport),
}

impl Engine {
    async fn vacation_target(&self, record: &AccountRecord) -> Result<Target> {
        if record.protocol == Protocol::Jmap {
            let client = self.inner.jmap_client(&record.id).await?;
            return Ok(if client.session.vacation {
                Target::Jmap(client)
            } else {
                Target::None(VacationSupport::NotOffered)
            });
        }
        match record.auth {
            AuthKind::Google => Ok(Target::None(VacationSupport::Google)),
            AuthKind::Password => Ok(Target::None(VacationSupport::Imap)),
            AuthKind::Microsoft => {
                if crate::shared::is_personal_address(&record.email) {
                    return Ok(Target::None(VacationSupport::MicrosoftPersonal));
                }
                let token = self.microsoft_token(record).await?;
                if crate::shared::token_owner(&token).is_personal() {
                    return Ok(Target::None(VacationSupport::MicrosoftPersonal));
                }
                Ok(Target::Exchange { email: record.email.clone(), token })
            }
        }
    }

    async fn read_vacation(&self, record: &AccountRecord) -> AccountVacation {
        let mut answer = AccountVacation {
            account_id: record.id.clone(),
            support: VacationSupport::NotOffered,
            vacation: None,
            error: None,
        };
        let read = async {
            let found: (VacationSupport, Option<Vacation>) = match self.vacation_target(record).await? {
                Target::Jmap(client) => {
                    let id = client.session.account_id.clone();
                    (VacationSupport::Jmap, Some(vacation::jmap_load(&client, &id).await?))
                }
                Target::Exchange { email, token } => {
                    let body =
                        vacation::ews_call(vacation::EWS_URL, &email, &token, vacation::ews_get_body(&email)).await?;
                    (VacationSupport::Exchange, Some(vacation::ews_parse_get(&body)?))
                }
                Target::None(support) => (support, None),
            };
            Ok::<_, Error>(found)
        };
        match tokio::time::timeout(VACATION_WAIT, read).await {
            Ok(Ok((support, found))) => {
                answer.support = support;
                answer.vacation = found;
            }
            Ok(Err(error)) => {
                answer.support = self.vacation_kind(record);
                answer.error = Some(error.message);
            }
            Err(_) => {
                answer.support = self.vacation_kind(record);
                answer.error = Some("The mail server took too long to answer.".into());
            }
        }
        answer
    }

    /// What a mailbox would most likely support, when asking it failed.
    fn vacation_kind(&self, record: &AccountRecord) -> VacationSupport {
        match (record.protocol, record.auth) {
            (Protocol::Jmap, _) => VacationSupport::Jmap,
            (_, AuthKind::Microsoft) => VacationSupport::Exchange,
            (_, AuthKind::Google) => VacationSupport::Google,
            _ => VacationSupport::Imap,
        }
    }

    /// The out-of-office reply of every mailbox, in the sidebar's order, all asked at once.
    pub async fn vacations(&self) -> Result<Vec<AccountVacation>> {
        let records = self.inner.store.accounts()?;
        Ok(futures::future::join_all(records.iter().map(|record| self.read_vacation(record))).await)
    }

    /// Sets a mailbox's out-of-office reply and returns it as the server keeps it now.
    pub async fn save_vacation(&self, account_id: &str, wanted: &Vacation) -> Result<AccountVacation> {
        let record = self.inner.store.account(account_id)?;
        let wanted = vacation::checked(wanted)?;
        let (support, saved) = match self.vacation_target(&record).await? {
            Target::Jmap(client) => {
                let id = client.session.account_id.clone();
                let plain = Vacation { external: None, ..wanted };
                (VacationSupport::Jmap, vacation::jmap_save(&client, &id, &plain).await?)
            }
            Target::Exchange { email, token } => {
                let set = vacation::ews_set_body(&email, &Vacation { subject: None, ..wanted })?;
                vacation::ews_check_set(&vacation::ews_call(vacation::EWS_URL, &email, &token, set).await?)?;
                let body =
                    vacation::ews_call(vacation::EWS_URL, &email, &token, vacation::ews_get_body(&email)).await?;
                (VacationSupport::Exchange, vacation::ews_parse_get(&body)?)
            }
            Target::None(_) => {
                return Err(Error::not_supported("UwUMail can't set the out-of-office reply of this mailbox."));
            }
        };
        Ok(AccountVacation { account_id: account_id.to_string(), support, vacation: Some(saved), error: None })
    }
}
