//! iOS: a WKWebView added to the UIView winit renders into. No JavaScript, no website data kept,
//! and a navigation delegate that lets only the page itself load.
//!
//! objc2-web-kit 0.3 only binds WKWebView for macOS, so the WebKit calls go through `msg_send!`.

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSString, NSURL};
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
}

/// WKNavigationActionPolicy.
const ALLOW: isize = 1;
const CANCEL: isize = 0;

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
            // loadHTMLString(_, baseURL: nil) loads about:blank; links would open in Safari in a
            // real client.
            let url: Option<String> = unsafe {
                let request: Option<Retained<AnyObject>> = msg_send![action, request];
                let url: Option<Retained<NSURL>> = request.and_then(|r| msg_send![&*r, URL]);
                url.and_then(|u| u.absoluteString()).map(|s| s.to_string())
            };
            let own = url.as_deref().is_none_or(|url| url.starts_with("about:"));
            if !own {
                log(&format!("blocked navigation to {}", url.unwrap_or_default()));
            }
            handler.call((if own { ALLOW } else { CANCEL },));
        }
    }
);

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
        let web: Retained<UIView> = unsafe {
            let config: Retained<AnyObject> = msg_send![config_class, new];
            let store: Retained<AnyObject> = msg_send![store_class, nonPersistentDataStore];
            let _: () = msg_send![&*config, setWebsiteDataStore: &*store];
            let preferences: Retained<AnyObject> = msg_send![&*config, defaultWebpagePreferences];
            let _: () = msg_send![&*preferences, setAllowsContentJavaScript: false];
            let web: Retained<UIView> =
                msg_send![msg_send![web_class, alloc], initWithFrame: rect(bounds), configuration: &*config];
            let _: () = msg_send![&*web, setNavigationDelegate: &*delegate];
            web
        };
        let _ = mtm;
        web.setHidden(!bounds.4);
        // Next to winit's view, not inside it: AccessKit hands VoiceOver its own elements for that
        // view, so a subview would be invisible to VoiceOver. winit's view fills the window, so
        // the coordinates stay the same.
        match parent.superview() {
            Some(window) => window.addSubview(&web),
            None => parent.addSubview(&web),
        }
        let view = View { web, _delegate: delegate };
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

pub fn pump() {}

/// No remote pictures here yet: the web view has no `uwuimg:` handler (they stay blocked).
pub const PICTURE_BASE: Option<&str> = None;

/// Links clicked in the page since the last call; the page's links don't reach the app here yet.
pub fn take_links() -> Vec<String> {
    Vec::new()
}

pub fn log(text: &str) {
    eprintln!("uwumail-native: {text}");
}

/// Slint's logical pixels are UIKit points.
fn rect((x, y, width, height, _): Bounds) -> CGRect {
    CGRect::new(CGPoint::new(x.into(), y.into()), CGSize::new(width.max(1.0).into(), height.max(1.0).into()))
}
