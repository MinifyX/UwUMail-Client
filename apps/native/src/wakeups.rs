//! When snoozed mail on a server comes back. The engine moves it into the Snoozed folder
//! ([`Engine::snooze_messages`]) and back ([`Engine::unsnooze`]); the time it is due is kept here,
//! in a file of the app's data folder, so it outlasts a restart.
//!
//! The engine works on a copy of the database whose ids can differ at the next start, so a wake-up
//! names the mail by what the server keeps: the mailbox's address, the Message-ID and the path of
//! the folder it came from (as the desktop's `snooze:<id>` does).
//!
//! shortcut: the wake-ups stay on this device (the desktop syncs `snooze:<id>` through UwUMail
//! servers); write them there too once the native app has the settings sync.

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uwumail_core::{Engine, Error, Result, SnoozedMessage, UnsnoozeOutcome};

/// The file in the app's data folder.
pub const FILE: &str = "native-snoozes.json";

/// One read-change-write of the file at a time (snoozing and waking run on the engine's threads).
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wakeup {
    /// The mailbox, by its lower-case address.
    pub account: String,
    /// The Message-ID header without angle brackets.
    pub message_id: String,
    /// The path of the folder it came from (on JMAP the server's mailbox id); empty for the inbox.
    pub folder: String,
    /// When it comes back (Unix seconds).
    pub until: i64,
}

fn load(file: &Path) -> Result<Vec<Wakeup>> {
    match std::fs::read(file) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|err| Error::internal(format!("{}: {err}", file.display())))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err.into()),
    }
}

fn save(file: &Path, wakeups: &[Wakeup]) -> Result<()> {
    let json = serde_json::to_vec_pretty(wakeups).map_err(|err| Error::internal(err.to_string()))?;
    // Written next to it first, so a crash halfway leaves the old file.
    let partial = file.with_extension("json.partial");
    std::fs::write(&partial, json)?;
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// Changes the file under the lock.
fn change(file: &Path, edit: impl FnOnce(&mut Vec<Wakeup>)) -> Result<()> {
    let _held = FILE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut wakeups = load(file)?;
    edit(&mut wakeups);
    save(file, &wakeups)
}

/// Snoozes mail on its server until `until`: into the Snoozed folder, and a wake-up for each.
/// Mail snoozed again keeps one wake-up, the new one.
pub async fn snooze(engine: &Engine, file: &Path, ids: &[String], until: i64) -> Result<()> {
    let snoozed = engine.snooze_messages(ids).await?;
    let added = describe(engine, &snoozed, until)?;
    change(file, |wakeups| {
        wakeups.retain(|w| !added.iter().any(|a| a.account == w.account && a.message_id == w.message_id));
        wakeups.extend(added);
    })
}

fn describe(engine: &Engine, snoozed: &[SnoozedMessage], until: i64) -> Result<Vec<Wakeup>> {
    let accounts = engine.list_accounts()?;
    let mut wakeups = Vec::with_capacity(snoozed.len());
    for message in snoozed {
        let Some(account) = accounts.iter().find(|a| a.id == message.account_id) else { continue };
        let folder = match &message.folder_id {
            Some(id) => engine
                .list_folders(Some(&account.id))?
                .into_iter()
                .find(|f| &f.id == id)
                .map(|f| f.path)
                .unwrap_or_default(),
            None => String::new(),
        };
        wakeups.push(Wakeup {
            account: account.email.to_lowercase(),
            message_id: message.header_id.clone(),
            folder,
            until,
        });
    }
    Ok(wakeups)
}

/// Brings back the mail that is due at `now`; answers how much came back. Wake-ups of mail that
/// is gone from the Snoozed folder (brought back elsewhere, or the snooze was taken back) end;
/// those whose mailbox isn't known or synced yet, or whose server didn't answer, wait for the next turn.
pub async fn wake(engine: &Engine, file: &Path, now: i64) -> Result<usize> {
    let due: Vec<Wakeup> = {
        let _held = FILE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        load(file)?.into_iter().filter(|w| w.until <= now).collect()
    };
    if due.is_empty() {
        return Ok(0);
    }
    let accounts = engine.list_accounts()?;
    let (mut ended, mut back) = (Vec::new(), 0);
    for wakeup in due {
        let Some(account) = accounts.iter().find(|a| a.email.eq_ignore_ascii_case(&wakeup.account)) else { continue };
        let folder = engine.list_folders(Some(&account.id))?.into_iter().find(|f| f.path == wakeup.folder);
        match engine.unsnooze(&account.id, &wakeup.message_id, folder.as_ref().map(|f| f.id.as_str())).await {
            Ok(UnsnoozeOutcome::Moved) => {
                back += 1;
                ended.push(wakeup);
            }
            Ok(UnsnoozeOutcome::Gone) => ended.push(wakeup),
            Ok(UnsnoozeOutcome::Waiting) => {}
            Err(err) => crate::body::log(&format!("unsnooze: {err}")),
        }
    }
    change(file, |wakeups| wakeups.retain(|w| !ended.contains(w)))?;
    Ok(back)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_keeps_wakeups_and_a_missing_one_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        assert!(load(&file).unwrap().is_empty());
        let one = Wakeup {
            account: "mini@example.com".into(),
            message_id: "a@example.com".into(),
            folder: String::new(),
            until: 5,
        };
        change(&file, |w| w.push(one.clone())).unwrap();
        assert_eq!(load(&file).unwrap(), vec![one]);
        std::fs::write(&file, b"not json").unwrap();
        assert!(change(&file, |w| w.clear()).is_err(), "a broken file isn't written over");
    }
}
