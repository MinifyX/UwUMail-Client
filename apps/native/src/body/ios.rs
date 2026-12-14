//! iOS: a WKWebView next to the UIView winit renders into. No JavaScript, no website data kept,
//! and a navigation delegate that lets only the page itself load: a tapped link goes to the app
//! (`take_links`), which checks it and opens it in Safari. Remote pictures, once allowed, are
//! `uwuimg:` addresses served by a WKURLSchemeHandler from the app's picture fetcher.
//!
//! objc2-web-kit 0.3 only binds WKWebView for macOS, so the WebKit calls go through `msg_send!`.

use std::cell::RefCell;
use std::collections::HashSet;

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSDictionary, NSHTTPURLResponse, NSString, NSURL};
use objc2_ui_kit::UIView;
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::Bounds;
use crate::AppWindow;

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

pub struct Host;

pub struct View {
    web: Retained<UIView>,
    // The web view holds its delegate weakly.
    _delegate: Retained<Navigation>,
    _pictures: Retained<PictureScheme>,
}

/// WKNavigationActionPolicy.
const ALLOW: isize = 1;
const CANCEL: isize = 0;
/// WKNavigationTypeLinkActivated.
const LINK_ACTIVATED: isize = 0;

thread_local! {
    /// Links tapped in the page, for the app's next look (main thread only).
    static LINKS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Picture tasks waiting for their answer. WebKit takes back the ones it stops (`stop`), and
    /// answering one of those would raise.
    static PENDING: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

/// Pictures fetched, waiting for the main thread (`pump`) to hand them to WebKit.
static ANSWERS: std::sync::Mutex<Vec<(Task, Option<super::Picture>)>> = std::sync::Mutex::new(Vec::new());

/// A WKURLSchemeTask on its way through the picture runtime and back. Only touched on the main
/// thread: it travels to a runtime thread and back without being used there.
struct Task(Retained<AnyObject>);
// SAFETY: see above; the object is only messaged on the main thread (`pump`).
unsafe impl Send for Task {}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "UwUMailBodyNavigation"]
    struct Navigation;

    unsafe impl NSObjectProtocol for Navigation {}

    impl Navigation {
        // WKNavigationDelegate; WebKit asks with respondsToSelector:, conformance is not needed.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _web: &AnyObject, action: &AnyObject, handler: &DynBlock<dyn Fn(isize)>) {
            // loadHTMLString(_, baseURL: nil) loads about:blank; everything else stays out, and a
            // tapped link goes to the app.
            let (url, kind): (Option<String>, isize) = unsafe {
                let request: Option<Retained<AnyObject>> = msg_send![action, request];
                let url: Option<Retained<NSURL>> = request.and_then(|r| msg_send![&*r, URL]);
                (url.and_then(|u| u.absoluteString()).map(|s| s.to_string()), msg_send![action, navigationType])
            };
            let own = url.as_deref().is_none_or(|url| url.starts_with("about:"));
            match url {
                Some(url) if !own && kind == LINK_ACTIVATED => LINKS.with(|links| links.borrow_mut().push(url)),
                Some(url) if !own => log(&format!("blocked navigation to {url}")),
                _ => {}
            }
            handler.call((if own { ALLOW } else { CANCEL },));
        }
    }
);

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "UwUMailPictureScheme"]
    struct PictureScheme;

    unsafe impl NSObjectProtocol for PictureScheme {}

    impl PictureScheme {
        // WKURLSchemeHandler for `uwuimg:`: the picture comes from the app's fetcher, the answer
        // goes back on the main thread.
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _web: &AnyObject, task: &AnyObject) {
            let query: String = unsafe {
                let request: Option<Retained<AnyObject>> = msg_send![task, request];
                let url: Option<Retained<NSURL>> = request.and_then(|r| msg_send![&*r, URL]);
                url.and_then(|u| u.query()).map(|q| q.to_string()).unwrap_or_default()
            };
            // SAFETY: WebKit hands a live task object; it is kept until answered or stopped.
            let Some(task) = (unsafe { Retained::retain(task as *const AnyObject as *mut AnyObject) }) else { return };
            PENDING.with(|pending| pending.borrow_mut().insert(&*task as *const AnyObject as usize));
            let task = Task(task);
            super::fetch_picture(query, move |picture| {
                if let Ok(mut answers) = ANSWERS.lock() {
                    answers.push((task, picture));
                }
            });
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _web: &AnyObject, task: &AnyObject) {
            PENDING.with(|pending| pending.borrow_mut().remove(&(task as *const AnyObject as usize)));
        }
    }
);

impl PictureScheme {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// Answers a picture task with the picture or a 404, unless WebKit stopped it meanwhile.
fn answer(Task(task): Task, picture: Option<super::Picture>) {
    let key = &*task as *const AnyObject as usize;
    // The task is still retained here, so its address cannot belong to another one yet.
    if !PENDING.with(|pending| pending.borrow_mut().remove(&key)) {
        return;
    }
    unsafe {
        let request: Option<Retained<AnyObject>> = msg_send![&*task, request];
        let Some(url): Option<Retained<NSURL>> = request.and_then(|r| msg_send![&*r, URL]) else { return };
        let (status, kind, bytes) = match &picture {
            Some((kind, bytes)) => (200, *kind, bytes.as_slice()),
            None => (404, "text/plain", &[][..]),
        };
        let mut names = vec![NSString::from_str("Content-Type")];
        let mut values = vec![NSString::from_str(kind)];
        for (name, value) in super::PICTURE_HEADERS {
            names.push(NSString::from_str(name));
            values.push(NSString::from_str(value));
        }
        let names: Vec<&NSString> = names.iter().map(|n| &**n).collect();
        let values: Vec<&NSString> = values.iter().map(|v| &**v).collect();
        let headers = NSDictionary::from_slices(&names, &values);
        let Some(response) = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
            NSHTTPURLResponse::alloc(),
            &url,
            status,
            Some(&NSString::from_str("HTTP/1.1")),
            Some(&headers),
        ) else {
            return;
        };
        let data = NSData::with_bytes(bytes);
        let _: () = msg_send![&*task, didReceiveResponse: &*response];
        let _: () = msg_send![&*task, didReceiveData: &*data];
        let _: () = msg_send![&*task, didFinish];
    }
}

impl Navigation {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

impl Host {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Host)
    }

    /// `None` until winit has made its view.
    pub fn create(&mut self, ui: &AppWindow, page: &str, bounds: Bounds) -> Option<Result<View, String>> {
        let mtm = MainThreadMarker::new()?;
        let parent = ui
            .window()
            .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
                RawWindowHandle::UiKit(handle) => unsafe { Retained::retain(handle.ui_view.as_ptr().cast::<UIView>()) },
                _ => None,
            })
            .flatten()?;
        let (Some(web_class), Some(config_class), Some(store_class)) = (
            AnyClass::get(c"WKWebView"),
            AnyClass::get(c"WKWebViewConfiguration"),
            AnyClass::get(c"WKWebsiteDataStore"),
        ) else {
            return Some(Err("WebKit is missing".into()));
        };
        let delegate = Navigation::new(mtm);
        let pictures = PictureScheme::new(mtm);
        let web: Retained<UIView> = unsafe {
            let config: Retained<AnyObject> = msg_send![config_class, new];
            let store: Retained<AnyObject> = msg_send![store_class, nonPersistentDataStore];
            let _: () = msg_send![&*config, setWebsiteDataStore: &*store];
            let scheme = NSString::from_str("uwuimg");
            let _: () = msg_send![&*config, setURLSchemeHandler: &*pictures, forURLScheme: &*scheme];
            let preferences: Retained<AnyObject> = msg_send![&*config, defaultWebpagePreferences];
            let _: () = msg_send![&*preferences, setAllowsContentJavaScript: false];
            let web: Retained<UIView> =
                msg_send![msg_send![web_class, alloc], initWithFrame: rect(bounds), configuration: &*config];
            let _: () = msg_send![&*web, setNavigationDelegate: &*delegate];
            // See-through until the page draws: otherwise WebKit shows black while it loads (a
            // mail opened from a notification, whose body is still on its way).
            web.setOpaque(false);
            web.setBackgroundColor(Some(&objc2_ui_kit::UIColor::clearColor()));
            web
        };
        web.setHidden(!bounds.4);
        // Next to winit's view, not inside it: AccessKit hands VoiceOver its own elements for that
        // view, so a subview would be invisible to VoiceOver. winit's view fills the window, so
        // the coordinates stay the same.
        match parent.superview() {
            Some(window) => window.addSubview(&web),
            None => parent.addSubview(&web),
        }
        let view = View { web, _delegate: delegate, _pictures: pictures };
        view.load(page);
        Some(Ok(view))
    }
}

impl View {
    pub fn load(&self, page: &str) {
        let html = NSString::from_str(page);
        let base: Option<&NSURL> = None;
        let _: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.web, loadHTMLString: &*html, baseURL: base] };
    }

    pub fn place(&self, _ui: &AppWindow, bounds: Bounds) {
        self.web.setFrame(rect(bounds));
        self.web.setHidden(!bounds.4);
    }
}

/// Answers the picture tasks whose pictures came (on the main thread, from the body's timer).
pub fn pump() {
    let ready = ANSWERS.lock().map(|mut answers| std::mem::take(&mut *answers)).unwrap_or_default();
    for (task, picture) in ready {
        answer(task, picture);
    }
}

/// Remote pictures, once allowed, are asked for here (served by `PictureScheme`).
pub const PICTURE_BASE: Option<&str> = Some("uwuimg://picture");

/// Links tapped in the page since the last call.
pub fn take_links() -> Vec<String> {
    LINKS.with(|links| std::mem::take(&mut *links.borrow_mut()))
}

/// Hands a web or mail address to the system (Safari, Mail or whatever the user chose).
pub fn open_url(url: &str) -> Result<(), String> {
    let address = NSURL::URLWithString(&NSString::from_str(url)).ok_or("keine gültige Adresse")?;
    let app_class = AnyClass::get(c"UIApplication").ok_or("UIKit fehlt")?;
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![app_class, sharedApplication];
        let app = app.ok_or("keine App")?;
        let options = NSDictionary::<NSString, AnyObject>::new();
        let done: Option<&DynBlock<dyn Fn(Bool)>> = None;
        let _: () = msg_send![&*app, openURL: &*address, options: &*options, completionHandler: done];
    }
    Ok(())
}

pub fn log(text: &str) {
    eprintln!("uwumail-native: {text}");
}

/// Slint's logical pixels are UIKit points.
fn rect((x, y, width, height, _): Bounds) -> CGRect {
    CGRect::new(CGPoint::new(x.into(), y.into()), CGSize::new(width.max(1.0).into(), height.max(1.0).into()))
}
