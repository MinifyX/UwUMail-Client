//! Desktop: wry (WebKitGTK, WKWebView, WebView2) as a child window of winit's window.
//!
//! Remote pictures come from the app (`uwuimg:`, `http://uwuimg.localhost` on Windows), fetched by
//! `uwumail_core::mail_images::MailImages` on a small Tokio runtime, never by the web view from the
//! sender. Clicked links and attachment links never navigate: they are handed to the app.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Response, StatusCode};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

use super::Bounds;
use crate::AppWindow;

/// Where remote pictures are asked for, as the page spells it on this platform.
#[cfg(windows)]
pub const PICTURE_BASE: Option<&str> = Some("http://uwuimg.localhost/picture");
#[cfg(not(windows))]
pub const PICTURE_BASE: Option<&str> = Some("uwuimg://picture");

pub struct Host {
    context: WebContext,
}

pub struct View(WebView);

type Links = (Mutex<Sender<String>>, Mutex<Receiver<String>>);

/// Links clicked in the page, for the app's next look (`take_links`).
fn links() -> &'static Links {
    static LINKS: OnceLock<Links> = OnceLock::new();
    LINKS.get_or_init(|| {
        let (sender, receiver) = channel();
        (Mutex::new(sender), Mutex::new(receiver))
    })
}

fn clicked(url: String) {
    if let Ok(sender) = links().0.lock() {
        let _ = sender.send(url);
    }
}

pub fn take_links() -> Vec<String> {
    links().1.lock().map(|receiver| receiver.try_iter().collect()).unwrap_or_default()
}

fn not_found() -> Response<Vec<u8>> {
    Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap_or_default()
}

fn picture_response(picture: Option<super::Picture>) -> Response<Vec<u8>> {
    let Some((kind, bytes)) = picture else { return not_found() };
    let mut response = Response::builder().header("Content-Type", kind);
    for (name, value) in super::PICTURE_HEADERS {
        response = response.header(name, value);
    }
    response.body(bytes.to_vec()).unwrap_or_else(|_| not_found())
}

impl Host {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(target_os = "linux")]
        gtk::init()?;
        Ok(Host { context: WebContext::new(data_directory()) })
    }

    /// `None` until winit has made the window.
    pub fn create(&mut self, ui: &AppWindow, page: &str, bounds: Bounds) -> Option<Result<View, String>> {
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_html(page)
            .with_javascript_disabled()
            .with_devtools(false)
            .with_incognito(true)
            .with_focused(false)
            .with_visible(bounds.4)
            .with_bounds(rect(bounds))
            .with_asynchronous_custom_protocol("uwuimg".into(), |_, request, responder| {
                let query = request.uri().query().unwrap_or_default().to_owned();
                super::fetch_picture(query, move |picture| responder.respond(picture_response(picture)));
            })
            .with_navigation_handler(|url| {
                // Only the page itself; a link goes to the app, which checks it and asks.
                let own = url == "about:blank" || url.starts_with("data:");
                if !own {
                    clicked(url);
                }
                own
            })
            .with_new_window_req_handler(|url, _| {
                clicked(url);
                NewWindowResponse::Deny
            });
        // slint::Window::window_handle() kept answering NotSupported on X11 (Slint 1.19), so the
        // winit window itself is the parent.
        let built = ui.window().with_winit_window(|window| builder.build_as_child(window))?;
        Some(built.map(View).map_err(|err| err.to_string()))
    }
}

impl View {
    pub fn load(&self, page: &str) {
        if let Err(err) = self.0.load_html(page) {
            log(&format!("body not shown: {err}"));
        }
    }

    pub fn place(&self, _ui: &AppWindow, bounds: Bounds) {
        let _ = self.0.set_bounds(rect(bounds));
        let _ = self.0.set_visible(bounds.4);
    }
}

pub fn pump() {
    #[cfg(target_os = "linux")]
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
}

pub fn log(text: &str) {
    eprintln!("uwumail-native: {text}");
}

/// WebView2 keeps its profile in a folder; by default that is `<exe>.WebView2` next to the binary,
/// which fails under Program Files. The other platforms' web views write nothing in incognito.
pub fn data_directory() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|dir| std::path::Path::new(&dir).join("app.uwumail.native").join("WebView2"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn rect((x, y, width, height, _): Bounds) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(width.max(1.0), height.max(1.0)).into() }
}
