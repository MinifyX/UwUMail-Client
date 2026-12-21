//! Space on the iPhone (plan space, phase 4): the files the app shares with its widget, the
//! shortcut "In Space erfassen" and the share extension (apple/Prm/SpaceStore.swift), and
//! dictation with the phone's own speech recognition (apple/PrmApp/SpaceDictation.swift).
//!
//! Everything lives in `space/` of the app group:
//! - `captures.jsonl`: texts the share extension and the shortcut saved, one `{"text"}` per line,
//!   taken by the page, which keeps them until the server has them (`Space/capture`);
//! - `today.json`: the page's snapshot of today's tasks, read by the widget.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, sync_channel};

use serde_json::Value;
use uwumail_core::Error;

/// As long as `Space/capture` takes (space.ts `MAX_TEXT`).
const MAX_TEXT: usize = 100_000;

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

/// The captures saved since the last call, oldest first, handed out once.
pub fn take() -> Result<Vec<String>, Error> {
    let Some(dir) = dir() else { return Ok(Vec::new()) };
    // Moved aside first, so a capture saved meanwhile lands in a fresh file.
    let taking = dir.join("captures.taking");
    // A file left from a take that didn't finish goes first.
    if !taking.exists() && std::fs::rename(dir.join("captures.jsonl"), &taking).is_err() {
        return Ok(Vec::new());
    }
    let texts = parse(&std::fs::read_to_string(&taking).unwrap_or_default());
    std::fs::remove_file(taking)?;
    Ok(texts)
}

fn parse(lines: &str) -> Vec<String> {
    lines
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|item| item["text"].as_str().map(|text| text.trim().chars().take(MAX_TEXT).collect::<String>()))
        .filter(|text| !text.is_empty())
        .collect()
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
    // SAFETY: a Swift function without arguments (SpaceDictation.swift).
    unsafe { uwu_space_widgets_reload() };
    Ok(())
}

pub fn dictation_available(language: &str) -> bool {
    let Ok(language) = CString::new(language) else { return false };
    // SAFETY: the string lives across the call (SpaceDictation.swift).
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

/// Listens until `dictate_stop` or a pause; the text, or `None` when nothing was understood.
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

#[cfg(test)]
mod tests {
    #[test]
    fn captures_skip_broken_and_empty_lines() {
        let lines = "{\"text\":\" Milch \"}\nnot json\n{\"text\":\"\"}\n{\"other\":1}\n{\"text\":\"Ole anrufen\"}\n";
        assert_eq!(super::parse(lines), ["Milch", "Ole anrufen"]);
    }
}
