//! The frontmost window from the window list: bounds and layer need no permission.

use std::ffi::{c_char, c_void, CStr};

type CFTypeRef = *const c_void;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

const ON_SCREEN_ONLY: u32 = 1;
const EXCLUDE_DESKTOP: u32 = 1 << 4;
const SINT32: isize = 3;
// Smaller windows are tooltips, badges and invisible helpers, not something being typed into.
const MIN_SIDE: f64 = 100.0;

#[allow(non_upper_case_globals)]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGWindowLayer: CFTypeRef;
    static kCGWindowBounds: CFTypeRef;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CFTypeRef, rect: *mut CGRect) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> bool;
    fn CFRelease(cf: CFTypeRef);
}

fn int_value(dict: CFTypeRef, key: CFTypeRef) -> Option<i32> {
    let mut out = 0i32;
    // SAFETY: `dict` is a live window dictionary; the value, if present, is a CFNumber.
    let ok = unsafe {
        let number = CFDictionaryGetValue(dict, key);
        !number.is_null() && CFNumberGetValue(number, SINT32, (&mut out as *mut i32).cast())
    };
    ok.then_some(out)
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

// A no-argument message that returns an object or pointer; null in gives null out.
unsafe fn send(receiver: *mut c_void, selector: &CStr) -> *mut c_void {
    if receiver.is_null() {
        return std::ptr::null_mut();
    }
    type Msg = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    // SAFETY: objc_msgSend called with the exact signature of these getters (self, _cmd) -> id.
    unsafe {
        let msg: Msg = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        msg(receiver, sel_registerName(selector.as_ptr()))
    }
}

/// The frontmost app's name from NSWorkspace ("Slack"); needs no permission.
pub fn app_name() -> Option<String> {
    // SAFETY: each getter returns an autoreleased object or null, read inside our own pool before it drains.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let workspace = send(objc_getClass(c"NSWorkspace".as_ptr()), c"sharedWorkspace");
        let app = send(workspace, c"frontmostApplication");
        let text = send(send(app, c"localizedName"), c"UTF8String") as *const c_char;
        let name = (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
        objc_autoreleasePoolPop(pool);
        name.filter(|n| !n.trim().is_empty())
    }
}

/// The frontmost app's bundle id from NSWorkspace ("com.apple.Terminal"), the same in every language.
pub fn bundle_id() -> Option<String> {
    // SAFETY: each getter returns an autoreleased object or null, read inside our own pool before it drains.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let workspace = send(objc_getClass(c"NSWorkspace".as_ptr()), c"sharedWorkspace");
        let app = send(workspace, c"frontmostApplication");
        let text = send(send(app, c"bundleIdentifier"), c"UTF8String") as *const c_char;
        let id = (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
        objc_autoreleasePoolPop(pool);
        id
    }
}

/// The list runs front to back, so the first normal-layer window is the focused one.
pub fn window_centre() -> Option<(f64, f64)> {
    // SAFETY: the copied array is released below and only read while alive.
    let list = unsafe { CGWindowListCopyWindowInfo(ON_SCREEN_ONLY | EXCLUDE_DESKTOP, 0) };
    if list.is_null() {
        return None;
    }
    let mut windows = Vec::new();
    // SAFETY: indexes stay below the array's count; entries are window dictionaries.
    unsafe {
        for i in 0..CFArrayGetCount(list) {
            let window = CFArrayGetValueAtIndex(list, i);
            let bounds = CFDictionaryGetValue(window, kCGWindowBounds);
            let mut r = CGRect::default();
            if !bounds.is_null() && CGRectMakeWithDictionaryRepresentation(bounds, &mut r) {
                windows.push((int_value(window, kCGWindowLayer), r));
            }
        }
        CFRelease(list);
    }
    first_focusable(&windows)
}

// Our own windows count (setup's Try it box); the pill and live text float above layer 0.
fn first_focusable(windows: &[(Option<i32>, CGRect)]) -> Option<(f64, f64)> {
    windows
        .iter()
        .find(|(layer, r)| *layer == Some(0) && r.w >= MIN_SIDE && r.h >= MIN_SIDE)
        .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect { x, y, w, h }
    }

    #[test]
    fn own_setup_window_in_front_is_the_focus() {
        // Pill floating, setup on the built-in screen, Terminal on the screen to its left.
        let windows = [
            (Some(3), rect(646.0, 900.0, 220.0, 44.0)),
            (Some(0), rect(376.0, 218.0, 760.0, 581.0)),
            (Some(0), rect(-1360.0, -68.0, 1357.0, 729.0)),
        ];
        assert_eq!(first_focusable(&windows), Some((756.0, 508.5)));
    }

    #[test]
    fn small_and_floating_windows_never_count() {
        let windows = [
            (Some(24), rect(0.0, 0.0, 1512.0, 33.0)),
            (Some(0), rect(10.0, 10.0, 80.0, 400.0)),
            (Some(0), rect(-1360.0, -68.0, 1360.0, 738.0)),
        ];
        assert_eq!(first_focusable(&windows), Some((-680.0, 301.0)));
        assert_eq!(first_focusable(&[]), None);
    }

    #[test]
    fn app_name_reads_repeatedly_from_a_plain_thread() {
        // The controller thread has no run loop or outer pool, like this one.
        let names = std::thread::spawn(|| (0..300).map(|_| app_name()).collect::<Vec<_>>())
            .join()
            .expect("app_name must not panic off the main thread");
        assert_eq!(names.len(), 300);
        assert!(names.iter().flatten().all(|n| !n.trim().is_empty()));
    }
}
