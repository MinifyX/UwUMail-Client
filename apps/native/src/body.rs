//! The mail body: the system's web view laid over the reader pane's `body` placeholder, as a child
//! of the Slint window. WebKitGTK, WKWebView (macOS) and WebView2 come through wry; on iOS it is a
//! WKWebView added to winit's UIView, on Android an `android.webkit.WebView` that a small Java
//! helper adds over the NativeActivity. JavaScript is off, the page may load nothing from the
//! network (CSP), and it never navigates away.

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

#[derive(Clone)]
pub struct Body(Rc<Inner>);

struct Inner {
    host: RefCell<platform::Host>,
    view: RefCell<Option<platform::View>>,
    pending: RefCell<Option<String>>,
    bounds: Cell<Bounds>,
    timer: slint::Timer,
}

/// Remote images, fonts, frames and scripts stay out even if the sanitizer let something through.
pub const CSP: &str = "default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'; font-src data:";

impl Body {
    pub fn new(ui: &AppWindow) -> Result<Self, Box<dyn std::error::Error>> {
        let body = Body(Rc::new(Inner {
            host: RefCell::new(platform::Host::new()?),
            view: RefCell::new(None),
            pending: RefCell::new(None),
            bounds: Cell::new((0.0, 0.0, 0.0, 0.0, false)),
            timer: slint::Timer::default(),
        }));
        // shortcut: the placeholder's position is polled every 10 ms (and GTK pumped on Linux);
        // a real client would react to layout changes and integrate the platform's main loop.
        let (weak, this) = (ui.as_weak(), Rc::downgrade(&body.0));
        body.0.timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
            platform::pump();
            if let (Some(ui), Some(inner)) = (weak.upgrade(), this.upgrade()) {
                Body(inner).sync(&ui);
            }
        });
        Ok(body)
    }

    pub fn show(&self, ui: &AppWindow, html: &str) {
        let page = page(ui, html);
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
fn page(ui: &AppWindow, html: &str) -> String {
    let tokens = ui.global::<Tokens>();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">\
         <title>Nachrichtentext</title>\
         <style>html{{color-scheme:light dark;-webkit-text-size-adjust:100%}}body{{margin:0;font:16px/1.55 \"UwU Sans\",system-ui,sans-serif;\
         color:{ink};background:{surface};overflow-wrap:break-word}}a{{color:{link}}}img{{max-width:100%}}</style>\
         </head><body>{html}</body></html>",
        ink = hex(tokens.get_ink()),
        surface = hex(tokens.get_surface()),
        link = hex(tokens.get_accent_ink()),
    )
}
