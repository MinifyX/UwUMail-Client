//! Prints what the engine makes of a .eml file: subject, bodies, and whether anything was lost.
use std::env;

fn main() {
    let path = env::args().nth(1).expect("usage: parse-eml <file.eml>");
    let raw = std::fs::read(&path).expect("read");
    let parsed = uumail_core::mime::parse(&raw);
    println!("subject: {:?}", parsed.subject);
    let text = parsed.text.clone().unwrap_or_default();
    let html = parsed.html.clone().unwrap_or_default();
    println!("text: {} chars, {} replacement chars", text.chars().count(), text.matches('\u{FFFD}').count());
    println!("  {}", text.chars().take(120).collect::<String>());
    println!("html: {} chars, {} replacement chars", html.chars().count(), html.matches('\u{FFFD}').count());
    println!("  {}", html.chars().take(120).collect::<String>());
    println!("attachments: {}", parsed.attachments.len());
}
