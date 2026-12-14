//! The mail body: the system's web view (WebKitGTK, WKWebView, WebView2 through wry) as a child
//! window laid over the reader pane's `body` placeholder. JavaScript is off, the page may load
//! nothing from the network (CSP), and it never navigates away.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use crate::{AppWindow, Tokens};

#[derive(Clone)]
pub struct Body(Rc<Inner>);

struct Inner {
    view: RefCell<Option<WebView>>,
    context: RefCell<WebContext>,
    pending: RefCell<Option<String>>,
    bounds: Cell<(f32, f32, f32, f32, bool)>,
    timer: slint::Timer,
}

/// Remote images, fonts, frames and scripts stay out even if the sanitizer let something through.
const CSP: &str = "default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'; font-src data:";

impl Body {
    pub fn new(ui: &AppWindow) -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(target_os = "linux")]
        gtk::init()?;
        let body = Body(Rc::new(Inner {
            view: RefCell::new(None),
            context: RefCell::new(WebContext::new(data_directory())),
            pending: RefCell::new(None),
            bounds: Cell::new((0.0, 0.0, 0.0, 0.0, false)),
            timer: slint::Timer::default(),
        }));
        // shortcut: GTK is pumped from a Slint timer (10 ms); a real client would integrate the
        // GLib main context with winit's event loop instead of polling.
        let (weak, this) = (ui.as_weak(), Rc::downgrade(&body.0));
        body.0.timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
            #[cfg(target_os = "linux")]
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
            if let (Some(ui), Some(inner)) = (weak.upgrade(), this.upgrade()) {
                Body(inner).sync(&ui);
            }
        });
        Ok(body)
    }

    pub fn show(&self, ui: &AppWindow, html: &str) {
        let page = page(ui, html);
        match self.0.view.borrow().as_ref() {
            Some(view) => {
                if let Err(err) = view.load_html(&page) {
                    eprintln!("uwumail-native: body not shown: {err}");
                }
            }
            None => *self.0.pending.borrow_mut() = Some(page),
        }
    }

    /// Makes the web view once the window exists and a mail is waiting, then keeps it over the
    /// placeholder.
    fn sync(&self, ui: &AppWindow) {
        let reading = ui.get_reading();
        let bounds = (ui.get_body_x(), ui.get_body_y(), ui.get_body_width(), ui.get_body_height(), reading);
        let mut view = self.0.view.borrow_mut();
        if view.is_none() {
            // Only once there is a mail to show: the web view's own processes (seven for WebView2)
            // cost more memory than the whole Slint interface.
            let Some(html) = self.0.pending.borrow().clone() else { return };
            // slint::Window::window_handle() kept answering NotSupported on X11 (Slint 1.19), so the
            // winit window itself is the parent; `None` until winit has made it.
            let mut context = self.0.context.borrow_mut();
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_html(html)
                .with_javascript_disabled()
                .with_devtools(false)
                .with_incognito(true)
                .with_focused(false)
                .with_visible(reading)
                .with_bounds(rect(bounds))
                .with_navigation_handler(|url| {
                    // Only the page itself; links would open in the browser in a real client.
                    let own = url == "about:blank" || url.starts_with("data:");
                    if !own {
                        eprintln!("uwumail-native: blocked navigation to {url}");
                    }
                    own
                });
            let Some(built) = ui.window().with_winit_window(|window| builder.build_as_child(window)) else { return };
            match built {
                Ok(built) => {
                    self.0.pending.borrow_mut().take();
                    *view = Some(built);
                }
                Err(err) => {
                    eprintln!("uwumail-native: no web view for the body: {err}");
                    return;
                }
            }
            self.0.bounds.set(bounds);
            return;
        }
        if bounds != self.0.bounds.get() {
            self.0.bounds.set(bounds);
            if let Some(view) = view.as_ref() {
                let _ = view.set_bounds(rect(bounds));
                let _ = view.set_visible(reading);
            }
        }
    }
}

/// WebView2 keeps its profile in a folder; by default that is `<exe>.WebView2` next to the binary,
/// which fails under Program Files. The other platforms' web views write nothing in incognito.
fn data_directory() -> Option<std::path::PathBuf> {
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

fn rect((x, y, width, height, _): (f32, f32, f32, f32, bool)) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(width.max(1.0), height.max(1.0)).into() }
}

fn hex(color: slint::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.red(), color.green(), color.blue())
}

/// The sanitized HTML from the core in a page with the reader's colours and the CSP. The title is
/// what screen readers announce for the web view (WebView2 would otherwise read out the data: URL).
fn page(ui: &AppWindow, html: &str) -> String {
    let tokens = ui.global::<Tokens>();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">\
         <title>Nachrichtentext</title>\
         <style>html{{color-scheme:light dark}}body{{margin:0;font:16px/1.55 \"UwU Sans\",system-ui,sans-serif;\
         color:{ink};background:{surface};overflow-wrap:break-word}}a{{color:{link}}}img{{max-width:100%}}</style>\
         </head><body>{html}</body></html>",
        ink = hex(tokens.get_ink()),
        surface = hex(tokens.get_surface()),
        link = hex(tokens.get_accent_ink()),
    )
}
