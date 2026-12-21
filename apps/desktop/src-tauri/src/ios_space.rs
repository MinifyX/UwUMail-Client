//! Space on the iPhone (plan space, phase 4): the files the app shares with its widget, the
//! shortcut "In Space erfassen" and the share extension (apple/Prm/SpaceStore.swift), and
//! dictation with the phone's own speech recognition (apple/PrmApp/SpaceCapture.swift).
//!
//! Everything lives in `space/` of the app group:
//! - `inbox/<time>-<uuid>.json`: one `{"text"}` file per capture the share extension or the
//!   shortcut saved. The page takes them, keeps them until the server has them (`Space/capture`)
//!   and only then acknowledges them, which deletes the files;
//! - `today.json`: the page's snapshot of today's tasks, read by the widget.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, sync_channel};

use serde_json::Value;
use uwumail_core::Error;

use crate::space_inbox::{NativeCapture, ack_in, take_in};

unsafe extern "C" {
    fn uwu_space_widgets_reload();
    fn uwu_dictation_available(language: *const c_char) -> bool;
    fn uwu_dictate(
        language: *const c_char,
        context: *mut c_void,
        done: extern "C" fn(context: *mut c_void, text: *const c_char),
    );
    fn uwu_dictate_stop();
}

fn dir() -> Option<PathBuf> {
    let dir = crate::apple_push::shared_dir()?.join("space");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The captures waiting, oldest first. They stay until `ack`, so a page that goes away before it
/// kept them gets them again.
pub fn take() -> Result<Vec<NativeCapture>, Error> {
    Ok(dir().map(|dir| take_in(&dir.join("inbox"))).unwrap_or_default())
}

/// Deletes the captures the page has kept.
pub fn ack(ids: &[String]) -> Result<(), Error> {
    if let Some(dir) = dir() {
        ack_in(&dir.join("inbox"), ids);
    }
    Ok(())
}

/// Today's tasks for the widget; `None` (no Space) clears them.
pub fn sync(today: Option<Value>) -> Result<(), Error> {
    let dir = dir().ok_or_else(|| Error::internal("No app group"))?;
    let file = dir.join("today.json");
    match today {
        Some(today) => {
            let temp = dir.join("today.json.tmp");
            std::fs::write(&temp, serde_json::to_vec(&today)?)?;
            std::fs::rename(temp, file)?;
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
    // SAFETY: a Swift function without arguments (PrmApp/SpaceCapture.swift).
    unsafe { uwu_space_widgets_reload() };
    Ok(())
}

pub fn dictation_available(language: &str) -> bool {
    let Ok(language) = CString::new(language) else { return false };
    // SAFETY: the string lives across the call (PrmApp/SpaceCapture.swift).
    unsafe { uwu_dictation_available(language.as_ptr()) }
}

extern "C" fn dictated(context: *mut c_void, text: *const c_char) {
    // SAFETY: `context` is the sender `dictate` leaked; Swift calls this exactly once.
    let sender = unsafe { Box::from_raw(context.cast::<SyncSender<Option<String>>>()) };
    let text = (!text.is_null())
        // SAFETY: Swift hands a NUL-terminated string that lives for this call.
        .then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned());
    let _ = sender.send(text);
}

/// Listens until `dictate_stop`; the text, or `None` when nothing was understood.
pub async fn dictate(language: String) -> Result<Option<String>, Error> {
    let language = CString::new(language).map_err(|_| Error::invalid("That isn't a language."))?;
    let (sender, receiver) = sync_channel(1);
    let context = Box::into_raw(Box::new(sender)).cast::<c_void>();
    // SAFETY: Swift calls `dictated` exactly once with `context`, which owns the sender.
    unsafe { uwu_dictate(language.as_ptr(), context, dictated) };
    tauri::async_runtime::spawn_blocking(move || receiver.recv().ok().flatten())
        .await
        .map_err(|e| Error::internal(format!("Dictation failed: {e}")))
}

pub fn dictate_stop() {
    // SAFETY: a Swift function without arguments.
    unsafe { uwu_dictate_stop() };
}
