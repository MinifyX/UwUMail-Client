//! Adding a mailbox: `discover_settings` finds the servers for an address, `add_account` checks
//! the sign-in and keeps the mailbox, both in uwumail-core's engine. This file only carries the
//! dialog's fields there and back.
//!
//! Without `UWUMAIL_NATIVE_DATA` there is no engine and the dialog says so.

use std::cell::RefCell;
use std::sync::Arc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use uwumail_core::model::{
    Account, AccountColor, AuthKind, DiscoveredSettings, DiscoverySource, NewAccount, OAuthProvider, Protocol,
    Security, ServerSettings,
};

use crate::engine::Online;
use crate::{AccountRow, AccountSetup, AppWindow, SettingsData};

/// The name a UwUMail server gives the app password it makes for this device.
const APP_PASSWORD_NAME: &str = "UwUMail Native";

#[derive(Default)]
struct Setup {
    online: Option<Arc<Online>>,
    found: Option<DiscoveredSettings>,
}

thread_local! {
    /// The engine and what it found, for the answers that come back on Slint's event loop.
    static SETUP: RefCell<Setup> = RefCell::default();
}

fn source_name(source: DiscoverySource) -> &'static str {
    match source {
        DiscoverySource::Ispdb => "aus der Anbieterliste von Thunderbird",
        DiscoverySource::Autoconfig => "beim Anbieter",
        DiscoverySource::Microsoft => "bei Microsoft",
        DiscoverySource::Srv => "über DNS",
        DiscoverySource::Mx => "über den Mailserver der Domain",
        DiscoverySource::MailServer => "beim Mailserver der Domain",
        DiscoverySource::Guess => "geraten",
    }
}

/// The browser sign-in the found settings offer, as the button names it; "" for a password.
fn browser(found: &DiscoveredSettings) -> &'static str {
    match found.oauth {
        Some(OAuthProvider::Microsoft) => "Microsoft",
        Some(OAuthProvider::Google) => "Google",
        None if found.uwumail_login && found.jmap.is_some() => "UwUMail",
        None => "",
    }
}

/// A server as typed: the found one's security when host and port are still the same, else
/// TLS, or STARTTLS on the ports that use it.
fn server(host: &str, port: &str, found: Option<&ServerSettings>) -> Result<ServerSettings, String> {
    let host = host.trim().to_string();
    let port: u16 = port.trim().parse().map_err(|_| format!("„{}“ ist kein Port.", port.trim()))?;
    let security = match found {
        Some(found) if found.host.eq_ignore_ascii_case(&host) && found.port == port => found.security,
        _ if matches!(port, 143 | 587 | 25) => Security::Starttls,
        _ => Security::Tls,
    };
    Ok(ServerSettings { host, port, security })
}

/// The mailbox to add from what the dialog holds.
fn new_account(setup: &AccountSetup<'_>, found: Option<&DiscoveredSettings>) -> Result<NewAccount, String> {
    let email = setup.get_email().trim().to_string();
    let kind = found.map(browser).unwrap_or_default();
    let manual = setup.get_manual() && kind.is_empty();
    let imap = server(&setup.get_imap_host(), &setup.get_imap_port(), found.map(|f| &f.imap))?;
    let smtp = server(&setup.get_smtp_host(), &setup.get_smtp_port(), found.map(|f| &f.smtp))?;
    if manual && (imap.host.is_empty() || smtp.host.is_empty()) {
        return Err("Gib den IMAP- und den SMTP-Server ein.".into());
    }
    let jmap = found.and_then(|f| f.jmap.clone()).filter(|_| !manual);
    let auth = match kind {
        "Microsoft" => AuthKind::Microsoft,
        "Google" => AuthKind::Google,
        _ => AuthKind::Password,
    };
    let password = setup.get_password().to_string();
    if kind.is_empty() && password.is_empty() {
        return Err("Gib dein Passwort ein.".into());
    }
    Ok(NewAccount {
        display_name: setup.get_name().trim().to_string(),
        email,
        auth,
        password: (!password.is_empty()).then_some(password),
        imap,
        smtp,
        username: setup.get_username().trim().to_string(),
        color: AccountColor::Pink,
        protocol: if jmap.is_some() && auth == AuthKind::Password { Protocol::Jmap } else { Protocol::Imap },
        jmap_url: jmap,
        sign_in_as: None,
        account_name: None,
        app_password_name: (kind == "UwUMail").then(|| APP_PASSWORD_NAME.to_string()),
    })
}

fn row(account: &Account) -> AccountRow {
    let detail = match account.protocol {
        Protocol::Jmap => "JMAP".to_string(),
        Protocol::Imap => "IMAP".to_string(),
    };
    AccountRow {
        initials: crate::initials(&account.name).into(),
        tint: crate::avatar_color(&account.email),
        name: account.name.clone().into(),
        email: account.email.clone().into(),
        detail: detail.into(),
    }
}

/// Leaves the engine to the end of the process (see `contacts::detach`).
pub fn detach() {
    std::mem::forget(SETUP.with(|setup| setup.borrow_mut().online.take()));
}

/// Connects the dialog to the engine.
pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    SETUP.with(|setup| *setup.borrow_mut() = Setup { online, found: None });
    let setup = ui.global::<AccountSetup>();

    setup.on_start({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = ui.global::<AccountSetup>();
            SETUP.with(|setup| setup.borrow_mut().found = None);
            for set in [AccountSetup::set_email, AccountSetup::set_password, AccountSetup::set_error] {
                set(&s, SharedString::new());
            }
            s.set_step(0);
            s.set_busy(false);
            s.set_manual(false);
        }
    });
    setup.on_back({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = ui.global::<AccountSetup>();
            s.set_step(0);
            s.set_error(SharedString::new());
        }
    });
    setup.on_next({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = ui.global::<AccountSetup>();
            let email = s.get_email().trim().to_string();
            if !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
                s.set_error("Gib eine E-Mail-Adresse wie name@example.com ein.".into());
                return;
            }
            let Some(online) = SETUP.with(|setup| setup.borrow().online.clone()) else {
                s.set_error(
                    "Ohne Datenordner (UWUMAIL_NATIVE_DATA) richtet diese Vorschau keine Postfächer ein.".into(),
                );
                return;
            };
            s.set_busy(true);
            s.set_error(SharedString::new());
            let engine = online.engine.clone();
            let weak = weak.clone();
            let done = move |found: Result<DiscoveredSettings, String>| {
                let Some(ui) = weak.upgrade() else { return };
                let s = ui.global::<AccountSetup>();
                s.set_busy(false);
                s.set_step(1);
                s.set_password(SharedString::new());
                match found {
                    Ok(found) => {
                        let name = found.provider_name.clone().unwrap_or_else(|| found.imap.host.clone());
                        s.set_found(format!("{name}, {} gefunden.", source_name(found.source)).into());
                        s.set_browser(browser(&found).into());
                        s.set_warning(found.via_mx.clone().unwrap_or_default().into());
                        s.set_username(found.username.clone().into());
                        s.set_imap_host(found.imap.host.clone().into());
                        s.set_imap_port(found.imap.port.to_string().into());
                        s.set_smtp_host(found.smtp.host.clone().into());
                        s.set_smtp_port(found.smtp.port.to_string().into());
                        s.set_manual(false);
                        SETUP.with(|setup| setup.borrow_mut().found = Some(found));
                    }
                    Err(problem) => {
                        s.set_found(SharedString::new());
                        s.set_browser(SharedString::new());
                        s.set_warning(SharedString::new());
                        s.set_username(s.get_email());
                        s.set_imap_port("993".into());
                        s.set_smtp_port("465".into());
                        s.set_manual(true);
                        s.set_error(format!("Keine Server gefunden ({problem}). Gib sie selbst ein.").into());
                        SETUP.with(|setup| setup.borrow_mut().found = None);
                    }
                }
            };
            online.run(async move { engine.discover_settings(&email).await.map_err(|e| e.to_string()) }, done);
        }
    });
    setup.on_add({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = ui.global::<AccountSetup>();
            if s.get_busy() {
                return;
            }
            let made = SETUP.with(|setup| {
                let setup = setup.borrow();
                Some((setup.online.clone()?, new_account(&s, setup.found.as_ref())))
            });
            let Some((online, made)) = made else { return };
            let account = match made {
                Ok(account) => account,
                Err(problem) => {
                    s.set_error(problem.into());
                    return;
                }
            };
            s.set_busy(true);
            s.set_error(SharedString::new());
            let engine = online.engine.clone();
            let weak = weak.clone();
            online.run(async move { engine.add_account(account).await.map_err(|e| e.to_string()) }, move |added| {
                let Some(ui) = weak.upgrade() else { return };
                let s = ui.global::<AccountSetup>();
                s.set_busy(false);
                match added {
                    Ok(account) => {
                        let data = ui.global::<SettingsData>();
                        let mut rows: Vec<AccountRow> = data.get_accounts().iter().collect();
                        rows.push(row(&account));
                        data.set_accounts(ModelRc::new(VecModel::from(rows)));
                        s.set_password(SharedString::new());
                        s.set_added(s.get_added() + 1);
                    }
                    Err(problem) => s.set_error(format!("Das Postfach wurde nicht hinzugefügt: {problem}").into()),
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_server_keeps_the_found_security_only_while_unchanged() {
        let found = ServerSettings { host: "mail.example.com".into(), port: 1143, security: Security::Starttls };
        assert_eq!(server(" Mail.example.com ", "1143", Some(&found)).unwrap().security, Security::Starttls);
        assert_eq!(server("other.example.com", "1143", Some(&found)).unwrap().security, Security::Tls);
        assert_eq!(server("smtp.example.com", "587", None).unwrap().security, Security::Starttls);
        assert_eq!(server("imap.example.com", "993", None).unwrap().security, Security::Tls);
        assert!(server("imap.example.com", "neun", None).is_err());
    }
}
