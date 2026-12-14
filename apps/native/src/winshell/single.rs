//! One UwUMail at a time. The first start owns a named mutex and a hidden message-only window; a
//! second one finds that window, hands it its arguments with `WM_COPYDATA` (as
//! tauri-plugin-single-instance does for the Tauri app) and quits. Both live in the session's
//! `Local\` namespace, so other users signed in on the same PC never meet.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW, GetMessageW,
    HWND_MESSAGE, MSG, RegisterClassW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, TranslateMessage, WM_COPYDATA, WNDCLASSW,
};

use super::Signal;

const MUTEX: &str = "Local\\app.uwumail.native.instance";
/// The class of the hidden window that takes the arguments of later starts.
const CLASS: &str = "UwUMailNativeInstance";
/// Marks a message as UwUMail's arguments.
const KIND: usize = 0x5577_554d;
/// Far more than any start arguments; a chatty sender can't make the first UwUMail read more.
const MAX_BYTES: u32 = 64 * 1024;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// `true` when this is the only UwUMail (it then listens for later starts); `false` when another
/// one took `args` and this start is over.
pub fn claim(args: &[String]) -> bool {
    let name = wide(MUTEX);
    // SAFETY: a NUL-terminated name; the handle is kept open (leaked) for as long as UwUMail runs,
    // which is what holds the name.
    let first = unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !(mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS)
    };
    if first {
        listen();
        return true;
    }
    // The first one may still be starting: its window comes a moment after its mutex.
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if hand_over(args) {
            return false;
        }
        if Instant::now() > until {
            // Rather a second window than a start that does nothing at all.
            crate::body::log("another UwUMail runs but didn't answer");
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The arguments as UTF-16, separated by NUL.
fn encode(args: &[String]) -> Vec<u16> {
    args.join("\0").encode_utf16().collect()
}

fn decode(units: &[u16]) -> Vec<String> {
    String::from_utf16_lossy(units).split('\0').map(String::from).collect()
}

fn hand_over(args: &[String]) -> bool {
    let class = wide(CLASS);
    // SAFETY: plain Win32 calls with live, NUL-terminated strings and a buffer that outlives the
    // synchronous SendMessage.
    unsafe {
        let window = FindWindowExW(HWND_MESSAGE, std::ptr::null_mut(), class.as_ptr(), std::ptr::null());
        if window.is_null() {
            return false;
        }
        // The first UwUMail may bring its window to the front: it was asked by the person.
        AllowSetForegroundWindow(ASFW_ANY);
        let text = encode(args);
        let data = COPYDATASTRUCT {
            dwData: KIND,
            cbData: (text.len() * 2).min(MAX_BYTES as usize) as u32,
            lpData: text.as_ptr() as *mut _,
        };
        let mut result = 0usize;
        SendMessageTimeoutW(window, WM_COPYDATA, 0, &raw const data as LPARAM, SMTO_ABORTIFHUNG, 5000, &mut result) != 0
            && result == 1
    }
}

/// A thread with the hidden window that takes later starts' arguments.
fn listen() {
    std::thread::Builder::new()
        .name("uwumail-instance".into())
        .spawn(|| {
            let class = wide(CLASS);
            // SAFETY: the class and window are made and pumped on this thread only; the strings
            // live for the whole thread.
            unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let mut description: WNDCLASSW = std::mem::zeroed();
                description.lpfnWndProc = Some(on_message);
                description.hInstance = instance;
                description.lpszClassName = class.as_ptr();
                RegisterClassW(&description);
                let window = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if window.is_null() {
                    crate::body::log("no window for later starts");
                    return;
                }
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        })
        .map(drop)
        .unwrap_or_else(|err| crate::body::log(&format!("no listener for later starts: {err}")));
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_COPYDATA && lparam != 0 {
        // SAFETY: for WM_COPYDATA, lparam points at a COPYDATASTRUCT valid during this call.
        let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
        if data.dwData != KIND || data.cbData > MAX_BYTES || data.lpData.is_null() {
            return 0;
        }
        // SAFETY: cbData bytes at lpData, checked above; whole UTF-16 units only.
        let units = unsafe { std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2) };
        super::send(Signal::Started(decode(units)));
        return 1;
    }
    // SAFETY: everything else as Windows would.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_survive_the_trip() {
        let args = vec!["C:\\UwUMail.exe".to_string(), "mailto:nyu@example.org?subject=Hallo%20W%C3%BCrfel".into()];
        assert_eq!(decode(&encode(&args)), args);
        assert_eq!(decode(&encode(&["a".into(), String::new(), "c".into()])), ["a", "", "c"]);
    }
}
