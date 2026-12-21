//! The Space captures the iPhone's share extension and shortcut leave in the app group
//! (ios_space.rs); apart so it is tested on every platform.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

/// As long as `Space/capture` takes (space.ts `MAX_TEXT`).
const MAX_TEXT: usize = 100_000;

/// A capture waiting in the app group; `id` names its file.
#[derive(Serialize, Debug, PartialEq)]
pub struct NativeCapture {
    pub id: String,
    pub text: String,
}

pub fn take_in(inbox: &Path) -> Vec<NativeCapture> {
    let Ok(entries) = std::fs::read_dir(inbox) else { return Vec::new() };
    // Only finished captures: `.atomic` writes land under another name first.
    let mut ids: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json") && !name.starts_with('.'))
        .collect();
    ids.sort();
    ids.into_iter()
        .filter_map(|id| {
            let text = parse(&std::fs::read_to_string(inbox.join(&id)).unwrap_or_default());
            if text.is_none() {
                // Broken or empty: nothing to keep.
                let _ = std::fs::remove_file(inbox.join(&id));
            }
            Some(NativeCapture { text: text?, id })
        })
        .collect()
}

pub fn ack_in(inbox: &Path, ids: &[String]) {
    // Only names `take` handed out: no paths.
    for id in ids.iter().filter(|id| id.ends_with(".json") && !id.contains(['/', '\\']) && !id.starts_with('.')) {
        let _ = std::fs::remove_file(inbox.join(id));
    }
}

fn parse(file: &str) -> Option<String> {
    let item = serde_json::from_str::<Value>(file).ok()?;
    let text = item["text"].as_str()?.trim().chars().take(MAX_TEXT).collect::<String>();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{NativeCapture, ack_in, take_in};

    #[test]
    fn captures_stay_until_acknowledged() {
        let dir = std::env::temp_dir().join(format!("uwumail-space-inbox-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let inbox = &dir;
        let write = |name: &str, body: &str| std::fs::write(inbox.join(name), body).unwrap();
        write("0000000000002-b.json", "{\"text\":\"Ole anrufen\"}");
        write("0000000000001-a.json", "{\"text\":\" Milch \"}");
        write("0000000000003-c.json", "not json");
        write("0000000000004-d.json", "{\"text\":\"\"}");
        write(".0000000000005-e.json.tmp", "{\"text\":\"half\"}");
        let capture = |id: &str, text: &str| NativeCapture { id: id.into(), text: text.into() };
        let first = vec![capture("0000000000001-a.json", "Milch"), capture("0000000000002-b.json", "Ole anrufen")];
        assert_eq!(take_in(inbox), first);
        // Broken and empty ones are gone; the others come again until acknowledged.
        assert!(!inbox.join("0000000000003-c.json").exists());
        assert_eq!(take_in(inbox), first);
        ack_in(inbox, &["0000000000001-a.json".into(), "../today.json".into()]);
        assert_eq!(take_in(inbox), [capture("0000000000002-b.json", "Ole anrufen")]);
        assert!(take_in(&inbox.join("missing")).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
