//! Android: an `android.webkit.WebView` over the NativeActivity, added and moved by the small
//! Java helper in `android/java` (views can only be touched on the UI thread, and a Runnable needs
//! Java). No JavaScript, no network, no navigation.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int};
use std::sync::OnceLock;

use jni::JavaVM;
use jni::objects::{GlobalRef, JClass, JObject, JValue};
use slint::ComponentHandle;

use super::Bounds;
use crate::AppWindow;

static APP: OnceLock<slint::android::AndroidApp> = OnceLock::new();

pub fn remember_app(app: &slint::android::AndroidApp) {
    let _ = APP.set(app.clone());
}

pub struct Host {
    vm: JavaVM,
    activity: GlobalRef,
    helper: GlobalRef,
}

pub struct View {
    vm: JavaVM,
    activity: GlobalRef,
    helper: GlobalRef,
    scale: f32,
    bounds: Cell<Bounds>,
}

const HELPER: &str = "app.uwumail.nativespike.BodyView";
const SIGNATURE: &str = "(Landroid/app/Activity;Ljava/lang/String;IIIIZ)V";

impl Host {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let app = APP.get().ok_or("android_main did not run")?;
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast())? };
        let (activity, helper) = {
            let mut env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
            // This thread's class loader only knows the system's classes; the APK's are behind
            // the activity's.
            let loader = env.call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string(HELPER)?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            (env.new_global_ref(&activity)?, env.new_global_ref(&class)?)
        };
        Ok(Host { vm, activity, helper })
    }

    pub fn create(&mut self, ui: &AppWindow, page: &str, bounds: Bounds) -> Option<Result<View, String>> {
        let view = View {
            vm: unsafe { JavaVM::from_raw(self.vm.get_java_vm_pointer()).ok()? },
            activity: self.activity.clone(),
            helper: self.helper.clone(),
            scale: ui.window().scale_factor(),
            bounds: Cell::new(bounds),
        };
        Some(view.call("show", Some(page), bounds).map(|_| view))
    }
}

impl View {
    pub fn load(&self, page: &str) {
        if let Err(err) = self.call("show", Some(page), self.bounds.get()) {
            log(&format!("body not shown: {err}"));
        }
    }

    pub fn place(&self, ui: &AppWindow, bounds: Bounds) {
        self.bounds.set(bounds);
        let _ = ui;
        if let Err(err) = self.call("show", None, bounds) {
            log(&format!("body not moved: {err}"));
        }
    }

    /// The helper takes physical pixels of the activity's window, which Slint fills.
    fn call(&self, method: &str, page: Option<&str>, (x, y, width, height, visible): Bounds) -> Result<(), String> {
        let px = |v: f32| (v * self.scale).round() as i32;
        let mut env = self.vm.attach_current_thread().map_err(|e| e.to_string())?;
        let html = match page {
            Some(page) => env.new_string(page).map_err(|e| e.to_string())?.into(),
            None => JObject::null(),
        };
        let class: &JClass = self.helper.as_obj().into();
        env.call_static_method(
            class,
            method,
            SIGNATURE,
            &[
                JValue::Object(self.activity.as_obj()),
                JValue::Object(&html),
                JValue::Int(px(x)),
                JValue::Int(px(y)),
                JValue::Int(px(width)),
                JValue::Int(px(height)),
                JValue::Bool(visible.into()),
            ],
        )
        .map(|_| ())
        .map_err(|e| {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            e.to_string()
        })
    }
}

pub fn pump() {}

/// No remote pictures here yet: the web view has no `uwuimg:` handler (they stay blocked).
pub const PICTURE_BASE: Option<&str> = None;

/// Links clicked in the page since the last call; the page's links don't reach the app here yet.
pub fn take_links() -> Vec<String> {
    Vec::new()
}

unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub fn log(text: &str) {
    let text = CString::new(text.replace('\0', " ")).unwrap_or_default();
    // ANDROID_LOG_INFO
    unsafe { __android_log_write(4, c"uwumail-native".as_ptr(), text.as_ptr()) };
}
