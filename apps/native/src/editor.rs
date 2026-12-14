//! The composer's editor: a second system web view with one `contenteditable` element, laid over
//! the composer's `editor` placeholder like the body view over the reader. Unlike the body it runs
//! a script: one of its own, admitted by a nonce in the CSP (no other script, no network, no
//! navigation). The script hands the HTML and the composer's keys (Ctrl+Enter, Ctrl+S, Escape,
//! Tab out) to Rust through wry's IPC channel; Rust sends formatting and signatures back with
//! `evaluate_script`. Whatever comes back is only text for the core: `compose::outgoing` cleans
//! it again before it is saved or sent.
//!
//! Desktop only for now (wry). On Android and iOS the composer shows without its editor; their
//! web views get the same page in a later step.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;

use crate::{AppWindow, Tokens};

/// What the editor tells the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The text changed (sent a moment after typing stops, and before every other event).
    Html(String),
    Send,
    Save,
    Close,
    /// Tab (or Shift+Tab with `back`) left the editor.
    Tab {
        back: bool,
    },
}

impl Event {
    /// The IPC messages of the page's script.
    fn parse(message: &str) -> Option<Event> {
        Some(match message {
            "send" => Event::Send,
            "save" => Event::Save,
            "close" => Event::Close,
            "tab" => Event::Tab { back: false },
            "tab-back" => Event::Tab { back: true },
            _ => Event::Html(message.strip_prefix("html:")?.to_string()),
        })
    }
}

#[derive(Clone)]
pub struct Editor(Rc<Inner>);

struct Inner {
    view: RefCell<Option<platform::View>>,
    /// A page waiting for the window (the web view is made on the first one).
    pending: RefCell<Option<String>>,
    /// Scripts sent before the page was there; they run once it is.
    queued: RefCell<Vec<String>>,
    events: Rc<RefCell<VecDeque<Event>>>,
    /// The keyboard should go into the text as soon as the page is there.
    wants_focus: std::cell::Cell<bool>,
    bounds: std::cell::Cell<crate::body::Bounds>,
    timer: slint::Timer,
}

impl Editor {
    /// `on_event` runs on the UI thread, outside the web view's own callbacks.
    pub fn new(ui: &AppWindow, on_event: impl Fn(Event) + 'static) -> Self {
        let editor = Editor(Rc::new(Inner {
            view: RefCell::new(None),
            pending: RefCell::new(None),
            queued: RefCell::new(Vec::new()),
            events: Rc::new(RefCell::new(VecDeque::new())),
            wants_focus: std::cell::Cell::new(false),
            bounds: std::cell::Cell::new((0.0, 0.0, 0.0, 0.0, false)),
            timer: slint::Timer::default(),
        }));
        // Like the body: the placeholder is followed every 10 ms (see body.rs).
        let (weak, this) = (ui.as_weak(), Rc::downgrade(&editor.0));
        editor.0.timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
            let (Some(ui), Some(inner)) = (weak.upgrade(), this.upgrade()) else { return };
            let editor = Editor(inner);
            editor.sync(&ui);
            loop {
                // Not borrowed while the handler runs: it may send scripts or open a new page.
                let next = editor.0.events.borrow_mut().pop_front();
                let Some(event) = next else { break };
                on_event(event);
            }
        });
        editor
    }

    /// Shows `html` (already clean) as the text to edit, in the window's colours.
    pub fn open(&self, ui: &AppWindow, html: &str) {
        let page = page(ui, html, &uuid::Uuid::new_v4().simple().to_string());
        self.0.queued.borrow_mut().clear();
        self.0.events.borrow_mut().clear();
        self.0.wants_focus.set(false);
        match self.0.view.borrow().as_ref() {
            Some(view) => view.load(&page),
            None => *self.0.pending.borrow_mut() = Some(page),
        }
    }

    /// Moves the keyboard into the text.
    pub fn focus(&self) {
        match self.0.view.borrow().as_ref() {
            Some(view) if view.ready() && self.0.pending.borrow().is_none() => {
                view.focus();
                view.run("uwu.focus()");
            }
            // Once the page has loaded (see `sync`).
            _ => self.0.wants_focus.set(true),
        }
    }

    /// Gives the keyboard back to the Slint window.
    pub fn leave(&self) {
        if let Some(view) = self.0.view.borrow().as_ref() {
            view.focus_parent();
        }
    }

    /// A formatting command (`document.execCommand`).
    pub fn format(&self, command: &str) {
        self.run(format!("uwu.command({})", js(command)));
    }

    /// Puts `signature` (id and clean HTML) in place of the current one, or removes it.
    pub fn signature(&self, signature: Option<(&str, &str)>, before_quote: bool) {
        self.run(match signature {
            Some((id, html)) => format!("uwu.signature({}, {}, {before_quote})", js(id), js(html)),
            None => "uwu.signature(null, '', false)".into(),
        });
    }

    fn run(&self, script: String) {
        match self.0.view.borrow().as_ref() {
            // A script before the page is there waits for it.
            Some(view) if view.ready() && self.0.pending.borrow().is_none() => view.run(&script),
            _ => self.0.queued.borrow_mut().push(script),
        }
    }

    fn sync(&self, ui: &AppWindow) {
        platform::pump();
        let bounds =
            (ui.get_editor_x(), ui.get_editor_y(), ui.get_editor_width(), ui.get_editor_height(), ui.get_editing());
        let mut view = self.0.view.borrow_mut();
        let Some(made) = view.as_ref() else {
            let Some(page) = self.0.pending.borrow().clone() else { return };
            let events = self.0.events.clone();
            let handler = move |message: &str| {
                if let Some(event) = Event::parse(message) {
                    events.borrow_mut().push_back(event);
                }
            };
            match platform::View::create(ui, &page, bounds, handler) {
                None => {}
                Some(Ok(created)) => {
                    self.0.pending.borrow_mut().take();
                    self.0.bounds.set(bounds);
                    *view = Some(created);
                    // The queued scripts wait for the page's own script: see `ready` below.
                }
                Some(Err(err)) => {
                    self.0.pending.borrow_mut().take();
                    crate::body::log(&format!("no web view for the editor: {err}"));
                }
            }
            return;
        };
        if bounds != self.0.bounds.get() {
            self.0.bounds.set(bounds);
            made.place(bounds);
        }
        // A page has loaded once its script answered; then the waiting scripts run.
        if made.ready() {
            for script in self.0.queued.borrow_mut().drain(..) {
                made.run(&script);
            }
            if self.0.wants_focus.take() {
                made.focus();
                made.run("uwu.focus()");
            }
        }
    }
}

/// A Rust string as a JavaScript string literal.
fn js(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "''".into())
}

fn hex(color: slint::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.red(), color.green(), color.blue())
}

/// The editable page. Pictures only from the mail itself (`data:`, `cid:`), no fonts or frames
/// from anywhere, one script: this one.
fn page(ui: &AppWindow, html: &str, nonce: &str) -> String {
    let tokens = ui.global::<Tokens>();
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'nonce-{nonce}'; \
         img-src data: cid:; style-src 'unsafe-inline'; font-src data:\">\
         <title>Nachrichtentext</title>\
         <style>html,body{{height:100%;margin:0}}html{{color-scheme:light dark}}\
         body{{font:16px/1.55 \"UwU Sans\",system-ui,sans-serif;color:{ink};background:{surface};overflow-wrap:break-word}}\
         #e{{box-sizing:border-box;min-height:100%;padding:12px 14px;outline:none;caret-color:{accent}}}\
         #e p{{margin:0 0 .6em}}a{{color:{link}}}img{{max-width:100%}}\
         blockquote{{margin:0 0 0 4px;padding-left:12px;border-left:3px solid {hairline};color:{muted}}}\
         [data-uwu-signature]{{color:{muted}}}</style></head>\
         <body><div id=\"e\" contenteditable=\"true\" role=\"textbox\" aria-multiline=\"true\" \
         aria-label=\"Nachrichtentext\" spellcheck=\"true\">{html}</div>\
         <script nonce=\"{nonce}\">{SCRIPT}</script></body></html>",
        ink = hex(tokens.get_ink()),
        surface = hex(tokens.get_surface()),
        accent = hex(tokens.get_accent()),
        link = hex(tokens.get_accent_ink()),
        hairline = hex(tokens.get_hairline()),
        muted = hex(tokens.get_muted()),
    )
}

/// The page's script. `html:` carries the text a quarter second after typing stops, and before
/// every key it hands over, so Rust always has the latest text first. Tab leaves the editor (no
/// keyboard trap); a dropped file does nothing yet (attachments come later).
const SCRIPT: &str = r#"(() => {
const e = document.getElementById("e");
const post = (m) => window.ipc.postMessage(m);
let timer = 0;
const flush = () => { clearTimeout(timer); post("html:" + e.innerHTML); };
e.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(flush, 250); });
e.addEventListener("blur", flush);
document.addEventListener("keydown", (ev) => {
  const mod = ev.ctrlKey || ev.metaKey;
  let say = null;
  if (mod && ev.key === "Enter") say = "send";
  else if (mod && (ev.key === "s" || ev.key === "S")) say = "save";
  else if (ev.key === "Escape") say = "close";
  else if (ev.key === "Tab" && !mod && !ev.altKey) say = ev.shiftKey ? "tab-back" : "tab";
  if (!say) return;
  ev.preventDefault();
  flush();
  post(say);
});
document.addEventListener("dragover", (ev) => ev.preventDefault());
document.addEventListener("drop", (ev) => { if (ev.dataTransfer && ev.dataTransfer.files.length) ev.preventDefault(); });
const mark = "data-uwu-signature";
window.uwu = {
  focus() { e.focus(); },
  command(name) { e.focus(); document.execCommand(name, false, null); flush(); },
  signature(id, markup, beforeQuote) {
    const current = e.querySelector("[" + mark + "]");
    if (id === null) { if (current) current.remove(); flush(); return; }
    const block = document.createElement("div");
    block.setAttribute(mark, id);
    block.innerHTML = markup;
    if (current) current.replaceWith(block);
    else if (beforeQuote && e.firstElementChild) e.firstElementChild.after(block);
    else {
      if (!e.lastElementChild || e.textContent.trim()) e.append(document.createElement("p"));
      e.lastElementChild.replaceChildren(document.createElement("br"));
      e.append(block);
    }
    flush();
  },
};
post("ready");
})();"#;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod platform {
    use std::cell::Cell;
    use std::rc::Rc;

    use slint::ComponentHandle;
    use slint::winit_030::WinitWindowAccessor;
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::{Rect, WebContext, WebView, WebViewBuilder};

    use crate::AppWindow;
    use crate::body::Bounds;

    pub struct View {
        view: WebView,
        ready: Rc<Cell<bool>>,
        // Kept alive as long as the view.
        _context: WebContext,
    }

    impl View {
        /// `None` until winit has made the window.
        pub fn create(
            ui: &AppWindow,
            page: &str,
            bounds: Bounds,
            on_message: impl Fn(&str) + 'static,
        ) -> Option<Result<View, String>> {
            let ready = Rc::new(Cell::new(false));
            let mut context = WebContext::new(crate::body::data_directory());
            let seen = ready.clone();
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_html(page)
                .with_devtools(false)
                .with_incognito(true)
                .with_focused(false)
                .with_visible(bounds.4)
                .with_bounds(rect(bounds))
                .with_ipc_handler(move |request| {
                    let body = request.body();
                    if body == "ready" {
                        seen.set(true);
                    } else {
                        on_message(body);
                    }
                })
                .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:"))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
            let built = ui.window().with_winit_window(|window| builder.build_as_child(window))?;
            Some(built.map(|view| View { view, ready, _context: context }).map_err(|err| err.to_string()))
        }

        pub fn load(&self, page: &str) {
            self.ready.set(false);
            if let Err(err) = self.view.load_html(page) {
                crate::body::log(&format!("editor not shown: {err}"));
            }
        }

        pub fn ready(&self) -> bool {
            self.ready.get()
        }

        pub fn run(&self, script: &str) {
            if let Err(err) = self.view.evaluate_script(script) {
                crate::body::log(&format!("editor script failed: {err}"));
            }
        }

        pub fn focus(&self) {
            let _ = self.view.focus();
        }

        pub fn focus_parent(&self) {
            let _ = self.view.focus_parent();
        }

        pub fn place(&self, bounds: Bounds) {
            let _ = self.view.set_bounds(rect(bounds));
            let _ = self.view.set_visible(bounds.4);
        }
    }

    pub fn pump() {}

    fn rect((x, y, width, height, _): Bounds) -> Rect {
        Rect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new(width.max(1.0), height.max(1.0)).into(),
        }
    }
}

/// Android and iOS: no editor yet (see the module's comment).
#[cfg(any(target_os = "android", target_os = "ios"))]
mod platform {
    use crate::AppWindow;
    use crate::body::Bounds;

    pub struct View;

    impl View {
        pub fn create(_: &AppWindow, _: &str, _: Bounds, _: impl Fn(&str) + 'static) -> Option<Result<View, String>> {
            Some(Err("the editor is not built for this platform yet".into()))
        }
        pub fn load(&self, _: &str) {}
        pub fn ready(&self) -> bool {
            false
        }
        pub fn run(&self, _: &str) {}
        pub fn focus(&self) {}
        pub fn focus_parent(&self) {}
        pub fn place(&self, _: Bounds) {}
    }

    pub fn pump() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_script_speaks_in_events() {
        assert_eq!(Event::parse("html:<p>Hi</p>"), Some(Event::Html("<p>Hi</p>".into())));
        assert_eq!(Event::parse("html:"), Some(Event::Html(String::new())));
        assert_eq!(Event::parse("send"), Some(Event::Send));
        assert_eq!(Event::parse("tab-back"), Some(Event::Tab { back: true }));
        assert_eq!(Event::parse("something else"), None);
        assert_eq!(js("a\"b</script>"), "\"a\\\"b</script>\"");
    }
}
