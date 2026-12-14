//! The mail body: the system's web view laid over the reader pane's `body` placeholder, as a child
//! of the Slint window. WebKitGTK, WKWebView (macOS) and WebView2 come through wry; on iOS it is a
//! WKWebView added to winit's UIView, on Android an `android.webkit.WebView` that a small Java
//! helper adds over the NativeActivity. JavaScript is off, the page may load nothing from the
//! network (CSP) but the app's own picture address once the reader allowed pictures, and it never
//! navigates away: a click on a link reaches the app (`on_link`), which checks it first.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;

use crate::{AppWindow, Tokens};

#[cfg_attr(target_os = "android", path = "body/android.rs")]
#[cfg_attr(target_os = "ios", path = "body/ios.rs")]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), path = "body/desktop.rs")]
mod platform;

#[cfg(target_os = "android")]
pub use platform::remember_app;
// The composer's editor keeps its web view profile in the same folder.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) use platform::data_directory;

/// Where the web view goes, in logical pixels of the window, and whether it is shown.
pub type Bounds = (f32, f32, f32, f32, bool);

/// What a click on a link in the page goes to.
type LinkHook = Box<dyn Fn(String)>;

#[derive(Clone)]
pub struct Body(Rc<Inner>);

struct Inner {
    host: RefCell<platform::Host>,
    view: RefCell<Option<platform::View>>,
    pending: RefCell<Option<String>>,
    bounds: Cell<Bounds>,
    timer: slint::Timer,
    on_link: RefCell<Option<LinkHook>>,
}

/// Remote images, fonts, frames and scripts stay out even if the sanitizer let something through.
pub const CSP: &str = "default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'; font-src data:";

/// The page's policy: [`CSP`], and with `pictures` the app's picture address too: its origin for
/// an http(s) address (Windows, Android), its scheme for `uwuimg:` (a source like `uwuimg:/` is
/// no valid source expression).
pub fn csp(pictures: bool) -> String {
    match (pictures, platform::PICTURE_BASE) {
        (true, Some(base)) => {
            let source = match base.split_once("://") {
                Some((scheme, _)) if !scheme.starts_with("http") => format!("{scheme}:"),
                _ => base.split("/picture").next().unwrap_or(base).to_string(),
            };
            CSP.replace("img-src data: cid:", &format!("img-src data: cid: {source}"))
        }
        _ => CSP.to_string(),
    }
}

/// Opens a web or mail address in the system's browser or mail app (iOS, Android).
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn open_url(url: &str) -> Result<(), String> {
    platform::open_url(url)
}

/// The app's address of a remote picture (`uwuimg:`), for `reader::page`.
pub fn picture_address(url: &str) -> String {
    let base = platform::PICTURE_BASE.unwrap_or("uwuimg://picture");
    format!("{base}?url={}", percent_encode(url))
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The largest remote picture handed to the page (as in the Tauri app).
const MAX_PICTURE: usize = 10 * 1024 * 1024;

type Pictures = (tokio::runtime::Runtime, std::sync::Arc<uwumail_core::mail_images::MailImages>);

/// The runtime and fetcher behind the picture address, made on the first picture. Remote pictures
/// come from the app (`uwumail_core::mail_images`, public addresses only, sizes capped), never
/// from the web view straight from the sender.
fn pictures() -> Option<&'static Pictures> {
    static PICTURES: std::sync::OnceLock<Option<Pictures>> = std::sync::OnceLock::new();
    PICTURES
        .get_or_init(|| {
            // The fetcher waits up to 15 s for the app to say which proxy it wants, then gives up;
            // the native app has no proxy setting yet, so it says: none.
            if let Err(err) = uwumail_core::tls::set_privacy_proxy("") {
                log(&format!("no picture proxy setting: {err}"));
            }
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().ok()?;
            let images = runtime.block_on(async { uwumail_core::mail_images::MailImages::new() }).ok()?;
            Some((runtime, std::sync::Arc::new(images)))
        })
        .as_ref()
}

/// A remote picture for the page: its type and bytes, `None` when the address is not one of ours,
/// not public, nothing answered or it is no picture of a sensible size.
pub type Picture = (&'static str, std::sync::Arc<Vec<u8>>);

/// Fetches the picture a page asked for with `query` (the picture address's query) and hands it to
/// `done` on a thread of the picture runtime.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn fetch_picture(query: String, done: impl FnOnce(Option<Picture>) + Send + 'static) {
    let Some((runtime, images)) = pictures() else { return done(None) };
    let images = images.clone();
    runtime.spawn(async move { done(picture(&images, &query).await) });
}

/// [`fetch_picture`], waiting for it (on a thread that may block, like Android's loader thread).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn picture_now(query: &str) -> Option<Picture> {
    let (runtime, images) = pictures()?;
    runtime.block_on(picture(images, query))
}

async fn picture(images: &uwumail_core::mail_images::MailImages, query: &str) -> Option<Picture> {
    let (_, url) = uwumail_core::mail_images::picture_request(query)?;
    let bytes = images.get(&url).await?;
    (bytes.len() <= MAX_PICTURE).then(|| (picture_type(&bytes), bytes))
}

/// The type a picture is served with: what its bytes are, never anything that runs as a page.
pub fn picture_type(bytes: &[u8]) -> &'static str {
    match uwumail_core::pictures::sniff_image(bytes) {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

/// The headers every picture is served with: kept privately, never sniffed into something else,
/// and an SVG opened on its own runs nothing. (Android's Java helper spells them out itself.)
#[cfg_attr(target_os = "android", allow(dead_code))]
pub const PICTURE_HEADERS: [(&str, &str); 3] = [
    ("Cache-Control", "private, max-age=86400"),
    ("X-Content-Type-Options", "nosniff"),
    ("Content-Security-Policy", "default-src 'none'; sandbox"),
];

/// Whether remote pictures can be shown here at all.
pub fn pictures_supported() -> bool {
    platform::PICTURE_BASE.is_some()
}

impl Body {
    pub fn new(ui: &AppWindow) -> Result<Self, Box<dyn std::error::Error>> {
        let body = Body(Rc::new(Inner {
            host: RefCell::new(platform::Host::new()?),
            view: RefCell::new(None),
            pending: RefCell::new(None),
            bounds: Cell::new((0.0, 0.0, 0.0, 0.0, false)),
            timer: slint::Timer::default(),
            on_link: RefCell::new(None),
        }));
        // shortcut: the placeholder's position is polled every 10 ms (and GTK pumped on Linux);
        // a real client would react to layout changes and integrate the platform's main loop.
        let (weak, this) = (ui.as_weak(), Rc::downgrade(&body.0));
        body.0.timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
            platform::pump();
            if let (Some(ui), Some(inner)) = (weak.upgrade(), this.upgrade()) {
                for url in platform::take_links() {
                    if let Some(on_link) = inner.on_link.borrow().as_ref() {
                        on_link(url);
                    }
                }
                Body(inner).sync(&ui);
            }
        });
        Ok(body)
    }

    /// What happens when a link in the page is clicked (with its address).
    pub fn on_link(&self, handler: impl Fn(String) + 'static) {
        *self.0.on_link.borrow_mut() = Some(Box::new(handler));
    }

    /// Shows a page body (`reader::page`); `pictures`: its remote pictures may load from the app.
    pub fn show(&self, ui: &AppWindow, html: &str, pictures: bool) {
        let page = page(ui, html, pictures);
        match self.0.view.borrow().as_ref() {
            Some(view) => view.load(&page),
            None => *self.0.pending.borrow_mut() = Some(page),
        }
    }

    /// Makes the web view once the window exists and a mail is waiting, then keeps it over the
    /// placeholder.
    fn sync(&self, ui: &AppWindow) {
        let bounds = (ui.get_body_x(), ui.get_body_y(), ui.get_body_width(), ui.get_body_height(), ui.get_reading());
        let mut view = self.0.view.borrow_mut();
        let Some(view) = view.as_ref() else {
            // Only once there is a mail to show: the web view's own processes cost more memory
            // than the whole Slint interface.
            let Some(page) = self.0.pending.borrow().clone() else { return };
            match self.0.host.borrow_mut().create(ui, &page, bounds) {
                None => {}
                Some(Ok(made)) => {
                    self.0.pending.borrow_mut().take();
                    self.0.bounds.set(bounds);
                    *view = Some(made);
                }
                Some(Err(err)) => {
                    // Not again every 10 ms.
                    self.0.pending.borrow_mut().take();
                    log(&format!("no web view for the body: {err}"));
                }
            }
            return;
        };
        if bounds != self.0.bounds.get() {
            self.0.bounds.set(bounds);
            view.place(ui, bounds);
        }
    }
}

pub fn log(text: &str) {
    platform::log(text);
}

fn hex(color: slint::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.red(), color.green(), color.blue())
}

/// The sanitized HTML from the core in a page with the reader's colours and the CSP. The title is
/// what screen readers announce for the web view (WebView2 would otherwise read out the data: URL).
fn page(ui: &AppWindow, html: &str, pictures: bool) -> String {
    let tokens = ui.global::<Tokens>();
    let (ink, muted, hairline, link) =
        (hex(tokens.get_ink()), hex(tokens.get_muted()), hex(tokens.get_hairline()), hex(tokens.get_accent_ink()));
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">\
         <title>Nachrichtentext</title>\
         <style>html{{color-scheme:light dark;-webkit-text-size-adjust:100%}}body{{margin:0;font:16px/1.55 \"UwU Sans\",system-ui,sans-serif;\
         color:{ink};background:{surface};overflow-wrap:break-word}}a{{color:{link}}}img{{max-width:100%}}{reader}</style>\
         </head><body>{html}</body></html>",
        csp = csp(pictures),
        surface = hex(tokens.get_surface()),
        reader = crate::reader::styles(&ink, &muted, &hairline, &link),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_open_the_policy_for_the_app_only() {
        assert_eq!(csp(false), CSP);
        assert_eq!(picture_type(b"\x89PNG\r\n\x1a\n...."), "image/png");
        assert_eq!(picture_type(b"<html>"), "application/octet-stream");
        if pictures_supported() {
            let open = csp(true);
            assert!(open.contains("uwuimg"), "{open}");
            assert!(!open.contains("uwuimg:/ "), "{open}");
            assert!(!open.contains("https:"), "{open}");
            assert!(
                picture_address("https://example.com/a b.png").ends_with("?url=https%3A%2F%2Fexample.com%2Fa%20b.png")
            );
        }
    }
}
