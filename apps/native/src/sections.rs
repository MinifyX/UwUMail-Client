//! What the pages beside the mail share (parcels, reports, news): the window's toast with an
//! undo of their own, opening web links and the German dates they show.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate};
use slint::{ComponentHandle, SharedString};

use crate::AppWindow;
use crate::engine::Online;

/// The window, the toast's timer and the undo its button runs.
type Toast = (slint::Weak<AppWindow>, slint::Timer, Option<Box<dyn FnOnce()>>);

thread_local! {
    static TOAST: RefCell<Option<Toast>> = const { RefCell::new(None) };
}

/// Connects the parcels, reports and news pages; demo data when there is no engine.
pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    TOAST.with(|toast| *toast.borrow_mut() = Some((ui.as_weak(), slint::Timer::default(), None)));
    crate::shipments::attach(ui, online.clone());
    crate::reports::attach(ui, online.clone());
    crate::news::attach(ui, online);
}

/// Shows `text` in the window's toast; with `undo` its button says "Rückgängig" and runs it.
pub fn toast(text: &str, error: bool, undo: Option<Box<dyn FnOnce()>>) {
    TOAST.with(|toast| {
        let mut toast = toast.borrow_mut();
        let Some((weak, timer, pending)) = toast.as_mut() else { return };
        let Some(ui) = weak.upgrade() else { return };
        ui.set_toast_text(text.into());
        ui.set_toast_action(if undo.is_some() { "Rückgängig".into() } else { SharedString::new() });
        ui.set_toast_error(error);
        *pending = undo;
        let weak = weak.clone();
        timer.start(slint::TimerMode::SingleShot, Duration::from_secs(if error { 9 } else { 5 }), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast_text(SharedString::new());
            }
        });
    });
}

/// Runs the undo of a page's toast, if the toast's button was one of theirs. `false` leaves the
/// button to the mail page.
pub fn take_undo() -> bool {
    let undo = TOAST.with(|toast| toast.borrow_mut().as_mut().and_then(|(_, _, pending)| pending.take()));
    let Some(undo) = undo else { return false };
    undo();
    TOAST.with(|toast| {
        if let Some((weak, _, _)) = toast.borrow().as_ref()
            && let Some(ui) = weak.upgrade()
        {
            ui.set_toast_text(SharedString::new());
        }
    });
    true
}

/// Opens a web address in the browser; anything else is refused.
pub fn open_link(url: &str) {
    let result = uwumail_core::links::external_url(url)
        .map_err(|err| err.to_string())
        .and_then(|url| crate::open_externally(&url));
    if let Err(err) = result {
        toast(&format!("Der Link ließ sich nicht öffnen: {err}"), true, None);
    }
}

/// `heute`, `morgen`, `gestern` or `Mo., 14. Dez.`.
pub fn day_text(day: NaiveDate, today: NaiveDate) -> String {
    match (day - today).num_days() {
        0 => "Heute".into(),
        1 => "Morgen".into(),
        -1 => "Gestern".into(),
        _ => crate::calendar::long_day(&day.format("%Y-%m-%d").to_string()),
    }
}

/// A moment as the page shows it: `Heute, 14:05`, else the day and the time.
pub fn when_text(at: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(at) else { return at.to_string() };
    let at = at.with_timezone(&Local);
    format!("{}, {}", day_text(at.date_naive(), Local::now().date_naive()), at.format("%H:%M"))
}

/// The time of a moment: `14:05`.
pub fn time_text(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map(|at| at.with_timezone(&Local).format("%H:%M").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_near_today_have_names() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert_eq!(day_text(today, today), "Heute");
        assert_eq!(day_text(today.succ_opt().unwrap(), today), "Morgen");
        assert!(day_text(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(), today).contains("20. Dezember"));
    }
}
