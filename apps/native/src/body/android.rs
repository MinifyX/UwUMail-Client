//! Android: an `android.webkit.WebView` over the NativeActivity, added and moved by the small
//! Java helper in `android/java` (views can only be touched on the UI thread, and a Runnable needs
//! Java). No JavaScript, no network, no navigation: a tapped link comes here (`take_links`) and
//! the app checks it; remote pictures, once allowed, are `uwuimg:` addresses the helper's
//! `shouldInterceptRequest` asks this library for (`picture`).

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jbyteArray;
use jni::{JNIEnv, JavaVM, NativeMethod};
use slint::ComponentHandle;

use super::Bounds;
use crate::AppWindow;

static APP: OnceLock<slint::android::AndroidApp> = OnceLock::new();

pub fn remember_app(app: &slint::android::AndroidApp) {
    let _ = APP.set(app.clone());
}

/// The activity's internal data folder (`Context.getFilesDir()`).
pub fn files_dir() -> Option<std::path::PathBuf> {
    APP.get()?.internal_data_path()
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

const HELPER: &str = "app.uwumail.BodyView";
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
            let class = JClass::from(class);
            env.register_native_methods(
                &class,
                &[
                    NativeMethod {
                        name: "picture".into(),
                        sig: "(Ljava/lang/String;)[B".into(),
                        fn_ptr: picture as *mut c_void,
                    },
                    NativeMethod {
                        name: "link".into(),
                        sig: "(Ljava/lang/String;)V".into(),
                        fn_ptr: link as *mut c_void,
                    },
                ],
            )?;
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

/// Remote pictures, once allowed, are asked for here (answered by `picture`). An https address on
/// a reserved name that never resolves: WebView hands requests of its own schemes only (not
/// `uwuimg:`) to `shouldInterceptRequest`.
pub const PICTURE_BASE: Option<&str> = Some("https://uwuimg.invalid/picture");

/// Links tapped in the page, from the UI thread to the app's.
static LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Links tapped in the page since the last call.
pub fn take_links() -> Vec<String> {
    LINKS.lock().map(|mut links| std::mem::take(&mut *links)).unwrap_or_default()
}

/// `BodyView.link(String)`, on the UI thread.
extern "system" fn link(mut env: JNIEnv, _class: JClass, url: JString) {
    if let Ok(url) = env.get_string(&url).map(String::from)
        && let Ok(mut links) = LINKS.lock()
    {
        links.push(url);
    }
}

/// `BodyView.picture(String)`, on WebView's loader thread: the picture's type, a newline and its
/// bytes, or null. It waits for the fetch (the thread is there for that).
extern "system" fn picture(mut env: JNIEnv, _class: JClass, query: JString) -> jbyteArray {
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let query: String = env.get_string(&query).ok()?.into();
        let (kind, bytes) = super::picture_now(&query)?;
        let mut answer = Vec::with_capacity(kind.len() + 1 + bytes.len());
        answer.extend_from_slice(kind.as_bytes());
        answer.push(b'\n');
        answer.extend_from_slice(&bytes);
        env.byte_array_from_slice(&answer).ok()
    }));
    match found {
        Ok(Some(array)) => array.into_raw(),
        _ => std::ptr::null_mut(),
    }
}

/// Hands a web or mail address to the system (`Intent.ACTION_VIEW`).
pub fn open_url(url: &str) -> Result<(), String> {
    let app = APP.get().ok_or("android_main did not run")?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let loader = env
        .call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .and_then(|l| l.l())
        .map_err(|e| e.to_string())?;
    let name = env.new_string(HELPER).map_err(|e| e.to_string())?;
    let class: JClass = env
        .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])
        .and_then(|c| c.l())
        .map_err(|e| e.to_string())?
        .into();
    let address = env.new_string(url).map_err(|e| e.to_string())?;
    let opened = env
        .call_static_method(
            &class,
            "openUrl",
            "(Landroid/app/Activity;Ljava/lang/String;)Z",
            &[JValue::Object(&activity), JValue::Object(&address)],
        )
        .and_then(|v| v.z())
        .map_err(|e| {
            let _ = env.exception_clear();
            e.to_string()
        })?;
    if opened { Ok(()) } else { Err("keine App für diese Adresse".into()) }
}

unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub fn log(text: &str) {
    let text = CString::new(text.replace('\0', " ")).unwrap_or_default();
    // ANDROID_LOG_INFO
    unsafe { __android_log_write(4, c"uwumail-native".as_ptr(), text.as_ptr()) };
}
