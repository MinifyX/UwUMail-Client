//! Desktop: wry (WebKitGTK, WKWebView, WebView2) as a child window of winit's window.

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use super::Bounds;
use crate::AppWindow;

pub struct Host {
    context: WebContext,
}

pub struct View(WebView);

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
            .with_navigation_handler(|url| {
                // Only the page itself; links would open in the browser in a real client.
                let own = url == "about:blank" || url.starts_with("data:");
                if !own {
                    log(&format!("blocked navigation to {url}"));
                }
                own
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
