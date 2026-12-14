//! Attachment files: extracted on first use and cached on disk.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mail_parser::MessageParser;
use serde::Serialize;

use crate::error::{Error, Result};

/// The cache is trimmed back to this size once it grows past `CACHE_LIMIT`.
const CACHE_LIMIT: u64 = 1024 * 1024 * 1024;
const CACHE_TARGET: u64 = 800 * 1024 * 1024;

/// Extensions that run code when opened. Opening them needs an explicit confirmation.
/// Also web pages: attached login pages are a common way to steal passwords.
const DANGEROUS: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "msi",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appref-ms",
    "application",
    "msp",
    "mst",
    "scr",
    "pif",
    "cpl",
    "lnk",
    "url",
    "reg",
    "inf",
    "ins",
    "isp",
    "hta",
    "chm",
    "hlp",
    "msc",
    "scf",
    "settingcontent-ms",
    "library-ms",
    "diagcab",
    "gadget",
    "js",
    "jse",
    "vbs",
    "vbe",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "ps1",
    "ps1xml",
    "ps2",
    "psc1",
    "psd1",
    "psm1",
    "jar",
    "jnlp",
    "app",
    "dmg",
    "pkg",
    "command",
    "sh",
    "run",
    "appimage",
    "deb",
    "rpm",
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlam",
    "xll",
    "pptm",
    "potm",
    "ppam",
    "sldm",
    "one",
    "iqy",
    "slk",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "html",
    "htm",
    "xhtml",
    // XHTML and XSLT render (and script) like a web page when opened in a browser. Plain xml is
    // left out: e-invoices (XRechnung, ZUGFeRD) come as .xml every day (webmail W-44).
    "xht",
    "xsl",
    "xslt",
    "shtml",
    "mht",
    "mhtml",
    "apk",
    "apks",
    "apkm",
    "xapk",
    "aab",
    "mobileconfig",
    "ipa",
    "shortcut",
    "wf",
    "webloc",
    // svg runs script and foreignObject when opened from disk; rdp, wsb, pub and desktop start a
    // connection, run a command or launch a program.
    "svg",
    "svgz",
    "rdp",
    "wsb",
    "pub",
    "desktop",
    // Installer, theme and search-connector files that fetch or run something, add-ins and
    // Access databases that carry macros.
    "appinstaller",
    "theme",
    "themepack",
    "deskthemepack",
    "searchconnector-ms",
    "website",
    "ws",
    "xbap",
    "vsto",
    "vsix",
    "cab",
    "accde",
    "mdb",
    "mde",
    "adp",
    "ade",
    // macOS files that run a command or open another file or address when opened, and more
    // Windows formats with macros or an installer inside.
    "terminal",
    "tool",
    "fileloc",
    "inetloc",
    "xlsb",
    "ppsm",
    "msu",
    // Further formats Outlook blocks: scripts of installed interpreters, certificates (they
    // install a trusted root), shell scraps and old macro formats.
    "bas",
    "cer",
    "crt",
    "der",
    "csh",
    "ksh",
    "pl",
    "py",
    "pyc",
    "pyo",
    "pyw",
    "pyz",
    "pyzw",
    "vb",
    "vbp",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
    "ps2xml",
    "psc2",
    "psdm1",
    "shb",
    "shs",
    "xnk",
    "htc",
    "hpj",
    "grp",
    "mcf",
    "mda",
    "mdt",
    "mdw",
    "mdz",
    "prf",
    "printerexport",
    "vsmacros",
    "xla",
    "xlm",
    "ppa",
];

/// Android app packages. On Android UwUMail never hands these to the installer.
const APP_PACKAGES: &[&str] = &["apk", "apks", "apkm", "xapk", "aab"];

/// What iOS installs instead: apps, Shortcuts, and configuration profiles, which can add
/// certificates, VPNs or device management. UwUMail never hands these to the system.
const IOS_INSTALLABLE: &[&str] = &["mobileconfig", "ipa", "shortcut", "wf"];

/// Characters that reverse how text is displayed, e.g. to show `rechnung\u{202E}fdp.exe` as "rechnungexe.pdf".
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Characters that show nothing and could hide part of a name: zero-width space, word joiner and
/// the invisible operators, the byte order mark. Joiners inside emoji stay.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}

/// An attachment name as it should be shown and stored: no invisible direction tricks or hidden
/// characters, and no line breaks or other control characters that could make a warning dialog
/// say something else.
pub fn clean_display_name(name: &str) -> String {
    name.chars()
        .filter(|c| !is_bidi_control(*c) && !is_invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn extension(filename: &str) -> Option<String> {
    let name = clean_display_name(filename);
    // Every kind of space, not just ASCII: `safe_filename` trims them all before the file is
    // written, so "tool.exe" + a no-break space lands on disk as tool.exe.
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase())
}

pub fn is_app_package(filename: &str) -> bool {
    extension(filename).is_some_and(|ext| APP_PACKAGES.contains(&ext.as_str()))
}

pub fn is_ios_installable(filename: &str) -> bool {
    extension(filename).is_some_and(|ext| IOS_INSTALLABLE.contains(&ext.as_str()))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentFile {
    pub path: PathBuf,
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    pub dangerous: bool,
}

pub fn is_dangerous(filename: &str) -> bool {
    // Windows ignores trailing dots and spaces, so "tool.exe. " still runs as tool.exe. What
    // decides in the end is the name the file gets on disk, so that one is checked too.
    let dangerous = |name: &str| extension(name).is_some_and(|ext| DANGEROUS.contains(&ext.as_str()));
    dangerous(filename) || dangerous(&safe_filename(&clean_display_name(filename)))
}

/// A file from the device as an attachment of a new mail: its name without the folders, its
/// type by its extension (`application/octet-stream` when unknown) and its content.
pub fn outgoing_file(name: &str, bytes: &[u8]) -> crate::model::OutgoingAttachment {
    use base64::Engine as _;
    let filename = name.rsplit(['/', '\\']).next().unwrap_or(name).to_string();
    crate::model::OutgoingAttachment {
        mime_type: mime_type_for(&filename).to_string(),
        size: bytes.len() as u64,
        source: crate::model::AttachmentSource::Base64 {
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        },
        filename,
    }
}

/// The media type a file of this name usually has.
pub fn mime_type_for(filename: &str) -> &'static str {
    match extension(filename).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("heic") => "image/heic",
        Some("svg") => "image/svg+xml",
        Some("txt") => "text/plain",
        Some("md") => "text/markdown",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("ics") => "text/calendar",
        Some("vcf") => "text/vcard",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("zip") => "application/zip",
        Some("eml") => "message/rfc822",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("ppt") => "application/vnd.ms-powerpoint",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        Some("ods") => "application/vnd.oasis.opendocument.spreadsheet",
        Some("odp") => "application/vnd.oasis.opendocument.presentation",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// A file name that is safe on every OS: no paths, no reserved names, not too long.
pub fn safe_filename(name: &str) -> String {
    // Windows drops dots and spaces at the end of a name, so they go here already, however they
    // alternate: "a.exe. ." would otherwise be written as "a.exe. " and land as a.exe.
    let edge = |c: char| c == '.' || c.is_whitespace();
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect::<String>()
        .trim_start_matches(edge)
        .trim_end_matches(edge)
        .to_string();
    let cleaned = if cleaned.is_empty() { "attachment".to_string() } else { cleaned };
    let cleaned = if is_reserved_name(&cleaned) { format!("_{cleaned}") } else { cleaned };
    if cleaned.chars().count() <= MAX_NAME_CHARS && cleaned.len() <= MAX_NAME_BYTES {
        return cleaned;
    }
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((stem, ext)) if ext.len() <= 10 => (stem.to_string(), format!(".{ext}")),
        _ => (cleaned.clone(), String::new()),
    };
    // At most so many characters and bytes (a file system takes 255 bytes, and the cache puts the
    // attachment's number in front), cut between characters.
    let mut short = String::new();
    for c in stem.chars().take(MAX_NAME_CHARS - ext.chars().count()) {
        if short.len() + c.len_utf8() + ext.len() > MAX_NAME_BYTES {
            break;
        }
        short.push(c);
    }
    let short = short.trim_end_matches(edge);
    let short = if short.is_empty() { "attachment" } else { short };
    format!("{short}{ext}")
}

/// Longest file name, in characters and in UTF-8 bytes.
const MAX_NAME_CHARS: usize = 150;
const MAX_NAME_BYTES: usize = 200;

/// Names Windows keeps for devices, also with an extension or with spaces after them
/// (`CON.txt`, `nul .tar.gz`), including `COM¹`–`COM³`, `LPT¹`–`LPT³`, `CONIN$` and `CONOUT$`.
fn is_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            let mut chars = n.chars();
            matches!((chars.next(), chars.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
        })
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT")
}

/// Marks a file as downloaded from the internet, like a browser or Outlook does. On Windows that is
/// the "Mark of the Web": SmartScreen then warns before a program from it runs, and Office opens
/// documents in Protected View with their macros blocked. On macOS it is the quarantine attribute:
/// Gatekeeper then checks a program before it first runs, also one Archive Utility unpacks from the
/// file, which passes the attribute on. Best effort: file systems without alternate data streams or
/// extended attributes (FAT, some network drives) don't keep the mark. Does nothing on other systems.
pub fn mark_from_internet(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        if let Err(error) = std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::debug!("Couldn't mark a file as downloaded: {error}");
        }
    }
    #[cfg(target_os = "macos")]
    if let Err(error) = quarantine::set(path) {
        tracing::debug!("Couldn't mark a file as downloaded: {error}");
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// macOS' `com.apple.quarantine` extended attribute.
#[cfg(target_os = "macos")]
mod quarantine {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NAME: &std::ffi::CStr = c"com.apple.quarantine";

    unsafe extern "C" {
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }

    fn c_path(path: &Path) -> std::io::Result<CString> {
        CString::new(path.as_os_str().as_bytes()).map_err(std::io::Error::other)
    }

    /// `flags;time;agent;`: flag 0x1 is "downloaded"; the missing 0x40 means nobody has opened it
    /// yet, so Gatekeeper asks. The time is seconds since 1970 in hex.
    pub fn set(path: &Path) -> std::io::Result<()> {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        let value = format!("0081;{seconds:08x};UwUMail;");
        let path = c_path(path)?;
        // SAFETY: both names are NUL-terminated and outlive the call; `value` is `value.len()` bytes.
        let result = unsafe { setxattr(path.as_ptr(), NAME.as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
        if result == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }

    /// The attribute's value, if the file has one.
    #[cfg(test)]
    pub fn get(path: &Path) -> Option<String> {
        unsafe extern "C" {
            fn getxattr(
                path: *const c_char,
                name: *const c_char,
                value: *mut c_void,
                size: usize,
                position: u32,
                options: c_int,
            ) -> isize;
        }
        let path = c_path(path).ok()?;
        let mut buffer = vec![0u8; 256];
        // SAFETY: the buffer is writable for its whole length, which is what is passed.
        let read = unsafe { getxattr(path.as_ptr(), NAME.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len(), 0, 0) };
        buffer.truncate(usize::try_from(read).ok()?);
        String::from_utf8(buffer).ok()
    }
}

/// Splits `"<message id>:<index>"`.
pub fn parse_id(id: &str) -> Result<(String, usize)> {
    let (message, index) = id.rsplit_once(':').ok_or_else(|| Error::invalid("Invalid attachment id."))?;
    let index = index.parse().map_err(|_| Error::invalid("Invalid attachment id."))?;
    Ok((message.to_string(), index))
}

pub struct AttachmentCache {
    dir: PathBuf,
}

impl AttachmentCache {
    pub fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("attachments") }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn folder(&self, message_id: &str) -> PathBuf {
        self.dir.join(safe_filename(message_id))
    }

    /// The cached file, if it was extracted before.
    pub fn cached(&self, message_id: &str, index: usize) -> Option<PathBuf> {
        let prefix = format!("{index}-");
        std::fs::read_dir(self.folder(message_id))
            .ok()?
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .map(|entry| entry.path())
    }

    /// Extracts attachment `index` from a raw message into the cache.
    pub fn store_from_raw(&self, message_id: &str, index: usize, raw: &[u8]) -> Result<AttachmentFile> {
        let message =
            MessageParser::default().parse(raw).ok_or_else(|| Error::internal("The message couldn't be read."))?;
        // Numbered like the list: a winmail.dat part stands for what it holds.
        let decoded = crate::tnef::decode(&message);
        let part = crate::tnef::attachment_parts(&message, &decoded)
            .into_iter()
            .nth(index)
            .ok_or_else(|| Error::not_found("This attachment no longer exists."))?;
        let filename = part.filename;
        let mime_type = part.mime_type;
        let folder = self.folder(message_id);
        std::fs::create_dir_all(&folder).map_err(|e| Error::internal(format!("Couldn't create the cache: {e}")))?;
        let path = folder.join(format!("{index}-{}", safe_filename(&filename)));
        let contents = part.data.as_ref();
        std::fs::write(&path, contents).map_err(|e| Error::internal(format!("Couldn't save the attachment: {e}")))?;
        mark_from_internet(&path);
        self.trim();
        Ok(AttachmentFile {
            dangerous: is_dangerous(&filename),
            size: contents.len() as u64,
            path,
            filename,
            mime_type,
        })
    }

    /// Writes a whole message as a file next to its attachments, e.g. to save it somewhere else.
    pub fn store_message(&self, message_id: &str, filename: &str, raw: &[u8]) -> Result<PathBuf> {
        let folder = self.folder(message_id);
        std::fs::create_dir_all(&folder).map_err(|e| Error::internal(format!("Couldn't create the cache: {e}")))?;
        // Attachment files start with their index; this can't be mistaken for one.
        let path = folder.join(format!("message-{}", safe_filename(filename)));
        std::fs::write(&path, raw).map_err(|e| Error::internal(format!("Couldn't write the message: {e}")))?;
        mark_from_internet(&path);
        self.trim();
        Ok(path)
    }

    pub fn remove_message(&self, message_id: &str) {
        let _ = std::fs::remove_dir_all(self.folder(message_id));
    }

    /// Deletes the least recently written files once the cache is over its limit.
    fn trim(&self) {
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let Ok(folders) = std::fs::read_dir(&self.dir) else { return };
        for folder in folders.filter_map(|entry| entry.ok()) {
            let Ok(entries) = std::fs::read_dir(folder.path()) else { continue };
            for entry in entries.filter_map(|entry| entry.ok()) {
                if let Ok(meta) = entry.metadata() {
                    files.push((entry.path(), meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
                }
            }
        }
        for path in files_to_evict(&mut files, CACHE_LIMIT, CACHE_TARGET) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Oldest files first until the total drops to `target`, but only once it exceeds `limit`.
fn files_to_evict(files: &mut [(PathBuf, u64, SystemTime)], limit: u64, target: u64) -> Vec<PathBuf> {
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= limit {
        return Vec::new();
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    let mut evict = Vec::new();
    for (path, size, _) in files.iter() {
        if total <= target {
            break;
        }
        total -= size;
        evict.push(path.clone());
    }
    evict
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn files_from_the_device_become_attachments() {
        let file = outgoing_file("C:\\Users\\mini\\Rechnung März.PDF", b"%PDF");
        assert_eq!(
            (file.filename.as_str(), file.mime_type.as_str(), file.size),
            ("Rechnung März.PDF", "application/pdf", 4)
        );
        let crate::model::AttachmentSource::Base64 { data } = &file.source;
        assert_eq!(data, "JVBERg==");
        assert_eq!(outgoing_file("/home/mini/notizen", b"").mime_type, "application/octet-stream");
        assert_eq!(
            mime_type_for("Folien.pptx"),
            "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        );
    }

    #[test]
    fn recognizes_dangerous_files() {
        assert!(is_dangerous("rechnung.pdf.exe"));
        assert!(is_dangerous("Update.PS1"));
        assert!(is_dangerous("angebot.docm"));
        assert!(!is_dangerous("angebot.pdf"));
        assert!(!is_dangerous("README"));
        assert!(is_dangerous("tool.exe. "), "Windows drops trailing dots and spaces");
        assert!(is_dangerous("login.html"));
        assert!(is_dangerous("rechnung\u{202E}fdp.exe"));
        assert_eq!(clean_display_name("rechnung\u{202E}fdp.exe"), "rechnungfdp.exe");
        assert_eq!(clean_display_name("bild.png\n\nGeprüft ✓"), "bild.png  Geprüft ✓");
        assert!(is_dangerous("Update.APK") && is_app_package("Update.APK"));
        assert!(is_app_package("game.xapk. ") && !is_app_package("apk.pdf"));
        // A profile can add certificates, a VPN or device management to an iPhone.
        assert!(is_dangerous("wlan.mobileconfig") && is_ios_installable("wlan.mobileconfig"));
        assert!(is_ios_installable("UwUMail.ipa") && !is_ios_installable("urlaub.jpg"));
        // macOS runs a command or opens another file or address from these.
        for name in ["Einstellungen.terminal", "skript.tool", "rechnung.fileloc", "link.inetloc"] {
            assert!(is_dangerous(name), "{name}");
        }
        for name in ["tabelle.xlsb", "folien.ppsm", "patch.msu"] {
            assert!(is_dangerous(name), "{name}");
        }
    }

    #[test]
    fn flags_a_name_whose_only_dot_is_first_and_more_lure_formats() {
        assert!(is_dangerous(".exe"));
        assert!(is_dangerous("\u{202E}.exe"));
        assert!(is_dangerous("\u{200E}.html"));
        assert_eq!(clean_display_name("rechnung.pdf\u{200B}\u{2060}\u{FEFF}.exe"), "rechnung.pdf.exe");
        // Emoji sequences keep their joiner.
        assert_eq!(
            clean_display_name("familie\u{1F468}\u{200D}\u{1F467}.jpg"),
            "familie\u{1F468}\u{200D}\u{1F467}.jpg"
        );
        // XHTML and XSLT open as web pages; plain xml (e-invoices) doesn't warn.
        for name in ["seite.xht", "rechnung.XSL", "style.xslt"] {
            assert!(is_dangerous(name), "{name}");
        }
        assert!(!is_dangerous("xrechnung.xml"));
        assert!(!is_dangerous(".pdf"));
        for name in ["login.svg", "logo.SVGZ", "remote.rdp", "sandbox.wsb", "flyer.pub", "start.desktop"] {
            assert!(is_dangerous(name), "{name}");
        }
        for name in ["setup.appinstaller", "dark.themepack", "shared.searchconnector-ms", "addin.vsto", "db.accde"] {
            assert!(is_dangerous(name), "{name}");
        }
    }

    #[test]
    fn sees_through_unicode_spaces_at_the_end_of_a_name() {
        // These spaces are trimmed before the file is written, so the file on disk is an .exe.
        for name in ["invoice.exe\u{a0}", "invoice.exe.\u{3000}", "invoice.exe\u{2002}\u{202f}", "invoice.exe\u{2028}"]
        {
            assert!(is_dangerous(name), "{name:?}");
            assert!(safe_filename(&clean_display_name(name)).ends_with(".exe"), "{name:?}");
        }
        assert!(is_app_package("game.apk\u{a0}"));
        assert!(!is_dangerous("invoice.exe\u{a0}.pdf"));
    }

    #[test]
    fn makes_file_names_safe() {
        assert_eq!(safe_filename("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_filename("a:b*c?.txt"), "a_b_c_.txt");
        assert_eq!(safe_filename("CON.txt"), "_CON.txt");
        assert_eq!(safe_filename("  "), "attachment");
        let long = format!("{}.pdf", "x".repeat(300));
        let safe = safe_filename(&long);
        assert!(safe.ends_with(".pdf") && safe.chars().count() == 150);
    }

    #[test]
    fn file_names_windows_would_change_or_refuse() {
        for (name, safe) in [
            ("nul .txt", "_nul .txt"),
            ("COM¹.log", "_COM¹.log"),
            ("lpt9", "_lpt9"),
            ("conout$.txt", "_conout$.txt"),
            ("COM10.txt", "COM10.txt"),
            ("tool.exe. .", "tool.exe"),
            (". .hidden. ", "hidden"),
        ] {
            assert_eq!(safe_filename(name), safe, "{name:?}");
        }
        // Four bytes a character: the name still fits a file system's 255 bytes with its number.
        let wide = safe_filename(&format!("{}.pdf", "😀".repeat(150)));
        assert!(wide.ends_with(".pdf") && wide.len() <= MAX_NAME_BYTES, "{}", wide.len());
        let unicode = safe_filename(&"ä".repeat(160));
        assert!(unicode.len() <= MAX_NAME_BYTES && unicode.chars().all(|c| c == 'ä'));
        for name in ["setup.py", "root.cer", "macro.xla", "run.pyw", "\u{061C}.exe"] {
            assert!(is_dangerous(name), "{name}");
        }
    }

    #[test]
    fn parses_attachment_ids() {
        assert_eq!(parse_id("3f2a-uuid:2").unwrap(), ("3f2a-uuid".to_string(), 2));
        assert!(parse_id("nope").is_err());
    }

    #[test]
    fn extracts_and_caches_attachments() {
        let raw = "From: a@b.example\r\nSubject: Hi\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nHallo\r\n\
--x\r\nContent-Type: text/plain; name=\"notiz.txt\"\r\nContent-Disposition: attachment; filename=\"notiz.txt\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nSGFsbG8gZGEh\r\n--x--\r\n";
        let dir = tempfile::tempdir().unwrap();
        let cache = AttachmentCache::new(dir.path());
        assert!(cache.cached("m1", 0).is_none());
        let file = cache.store_from_raw("m1", 0, raw.as_bytes()).unwrap();
        assert_eq!(file.filename, "notiz.txt");
        assert_eq!(std::fs::read_to_string(&file.path).unwrap(), "Hallo da!");
        assert_eq!(cache.cached("m1", 0), Some(file.path.clone()));
        assert!(cache.store_from_raw("m1", 5, raw.as_bytes()).is_err());
        #[cfg(windows)]
        {
            let mut stream = file.path.as_os_str().to_os_string();
            stream.push(":Zone.Identifier");
            let mark = std::fs::read_to_string(stream).expect("the attachment carries the mark of the web");
            assert!(mark.contains("ZoneId=3"), "{mark}");
        }
        #[cfg(target_os = "macos")]
        {
            let mark = quarantine::get(&file.path).expect("the attachment carries the quarantine attribute");
            assert!(mark.starts_with("0081;") && mark.ends_with(";UwUMail;"), "{mark}");
        }
    }

    #[test]
    fn opens_what_a_winmail_dat_holds_by_its_number_in_the_list() {
        use uwumail_tnef::builder::mime_with_winmail;
        let dir = tempfile::tempdir().unwrap();
        let cache = AttachmentCache::new(dir.path());
        let raw = mime_with_winmail(crate::tnef::tests::HEADERS, Some(""), &crate::tnef::tests::note());
        let pdf = cache.store_from_raw("m1", 0, &raw).unwrap();
        assert_eq!((pdf.filename.as_str(), pdf.mime_type.as_str()), ("Quartalsbericht 2026.pdf", "application/pdf"));
        assert_eq!(std::fs::read(&pdf.path).unwrap(), b"%PDF-1.7 fake");
        let picture = cache.store_from_raw("m1", 1, &raw).unwrap();
        assert!(std::fs::read(&picture.path).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(cache.store_from_raw("m1", 2, &raw).unwrap().mime_type, "message/rfc822");
        assert!(cache.store_from_raw("m1", 3, &raw).is_err());
    }

    #[test]
    fn evicts_oldest_files_only_over_the_limit() {
        let t = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let mut files = vec![("new".into(), 40, t(3)), ("old".into(), 40, t(1)), ("mid".into(), 40, t(2))];
        assert!(files_to_evict(&mut files, 200, 100).is_empty());
        assert_eq!(files_to_evict(&mut files, 100, 50), vec![PathBuf::from("old"), PathBuf::from("mid")]);
    }
}
