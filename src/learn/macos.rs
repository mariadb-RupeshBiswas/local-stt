//! The focused text box through macOS Accessibility, which local-stt already holds to paste.
//! Read only: nothing is typed, and no app's accessibility is switched on, so no app changes how it behaves.

use super::watch::{Look, TextBox};
use std::ffi::{c_char, c_void};

type CFTypeRef = *const c_void;

const AX_OK: i32 = 0;
// A box with no subrole answers with one of these; any other failure (a busy app) counts as a password field.
const AX_NO_VALUE: i32 = -25212;
const AX_UNSUPPORTED: i32 = -25205;
const UTF8: u32 = 0x0800_0100;
const SINT64: isize = 4;
// A longer box is a document; copying it every second would cost the app it belongs to.
const MAX_CHARS: i64 = 20_000;
// Set on each element, never process-wide, so the notes' own Accessibility reads keep their timeout.
const TIMEOUT_SECONDS: f32 = 0.4;
// Only boxes people type into; a password field is AXSecureTextField and never matches.
const TEXT_ROLES: [&str; 3] = ["AXTextArea", "AXTextField", "AXComboBox"];
// Terminal.app's name is translated in some languages, so it is also known by its bundle id.
const TERMINAL_APP: &str = "com.apple.Terminal";
// A terminal's box is its whole scrollback, which may hold anything the shell printed.
const TERMINALS: [&str; 9] = [
    "Terminal",
    "iTerm2",
    "Warp",
    "Ghostty",
    "WezTerm",
    "Alacritty",
    "kitty",
    "Hyper",
    "Tabby",
];

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        attribute: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: bool,
    ) -> CFTypeRef;
    fn CFStringGetCString(s: CFTypeRef, buf: *mut c_char, size: isize, encoding: u32) -> bool;
    fn CFStringGetLength(s: CFTypeRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> bool;
    fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> bool;
    fn CFRelease(cf: CFTypeRef);
}

/// A retained Core Foundation value, released once.
struct Owned(CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came back retained from a Create or Copy call and is released exactly once.
            unsafe { CFRelease(self.0) }
        }
    }
}

fn cfstr(s: &str) -> Owned {
    // SAFETY: the bytes are valid UTF-8 of the given length; the result is owned and released by Owned.
    Owned(unsafe {
        CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, false)
    })
}

fn attribute(element: &Owned, name: &str) -> Option<Owned> {
    let key = cfstr(name);
    let mut out: CFTypeRef = std::ptr::null();
    // SAFETY: element is a live AXUIElement; on success `out` is a retained value we own.
    let rc = unsafe { AXUIElementCopyAttributeValue(element.0, key.0, &mut out) };
    (rc == AX_OK && !out.is_null()).then_some(Owned(out))
}

// An element from another app, answering within the timeout or not at all.
fn element(parent: &Owned, name: &str) -> Option<Owned> {
    let found = attribute(parent, name)?;
    // SAFETY: found is a live AXUIElement we own; the timeout applies to it alone.
    unsafe { AXUIElementSetMessagingTimeout(found.0, TIMEOUT_SECONDS) };
    Some(found)
}

fn string(value: &Owned) -> Option<String> {
    // SAFETY: the type is checked before the value is read as a string; the buffer holds the longest UTF-8 form plus NUL.
    unsafe {
        if CFGetTypeID(value.0) != CFStringGetTypeID() {
            return None;
        }
        let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(value.0), UTF8) + 1;
        let mut buf = vec![0u8; usize::try_from(size).ok()?];
        if !CFStringGetCString(value.0, buf.as_mut_ptr().cast(), size, UTF8) {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        buf.truncate(end);
        String::from_utf8(buf).ok()
    }
}

fn number(value: &Owned) -> Option<i64> {
    let mut out: i64 = 0;
    // SAFETY: the type is checked before the value is read as a 64-bit number into a local.
    let read = unsafe {
        CFGetTypeID(value.0) == CFNumberGetTypeID()
            && CFNumberGetValue(value.0, SINT64, (&mut out as *mut i64).cast())
    };
    read.then_some(out)
}

fn pid(element: &Owned) -> Option<i32> {
    let mut out = 0;
    // SAFETY: element is a live AXUIElement; the pid is written into a local.
    let rc = unsafe { AXUIElementGetPid(element.0, &mut out) };
    (rc == AX_OK).then_some(out)
}

/// The text box that had keyboard focus when the paste went in.
pub struct Focused {
    system: Owned,
    app_pid: i32,
    app: Owned,
    element: Owned,
}

/// The focused text box; None without Accessibility, in a terminal, or when focus is not in a box people type into.
pub fn focused() -> Option<Focused> {
    // SAFETY: plain calls with no arguments; the system-wide element is owned and released by Owned.
    let system = unsafe {
        if !AXIsProcessTrusted() {
            return None;
        }
        Owned(AXUIElementCreateSystemWide())
    };
    if system.0.is_null() {
        return None;
    }
    let app = element(&system, "AXFocusedApplication")?;
    let app_pid = pid(&app)?;
    // local-stt's own window (Settings, the Words list) is never watched.
    if u32::try_from(app_pid).ok() == Some(std::process::id()) {
        return None;
    }
    // The app's name comes from the system, not the app, so a busy terminal cannot slip past; no name, no watch.
    let name = crate::focus::app_name()?;
    let terminal_app = crate::focus::bundle_id().as_deref() == Some(TERMINAL_APP);
    if terminal_app || TERMINALS.contains(&name.as_str()) {
        return None;
    }
    let focused = element(&app, "AXFocusedUIElement")?;
    let role = attribute(&focused, "AXRole").and_then(|r| string(&r))?;
    if !TEXT_ROLES.contains(&role.as_str()) || maybe_password(&focused) {
        return None;
    }
    Some(Focused {
        system,
        app_pid,
        app,
        element: focused,
    })
}

// True unless the box is known not to be a password field: an app too busy to say counts as one.
fn maybe_password(element: &Owned) -> bool {
    let key = cfstr("AXSubrole");
    let mut out: CFTypeRef = std::ptr::null();
    // SAFETY: element is a live AXUIElement; on success `out` is a retained value we own.
    let rc = unsafe { AXUIElementCopyAttributeValue(element.0, key.0, &mut out) };
    if rc == AX_NO_VALUE || rc == AX_UNSUPPORTED {
        return false;
    }
    if rc != AX_OK || out.is_null() {
        return true;
    }
    string(&Owned(out)).is_none_or(|subrole| subrole == "AXSecureTextField")
}

impl Focused {
    // Still the same app in front and the same box in it.
    fn still_focused(&self) -> bool {
        let front = attribute(&self.system, "AXFocusedApplication").and_then(|a| pid(&a));
        if front != Some(self.app_pid) {
            return false;
        }
        let Some(now) = element(&self.app, "AXFocusedUIElement") else {
            return false;
        };
        // SAFETY: both are live AXUIElements; CFEqual compares the elements they name.
        unsafe { CFEqual(now.0, self.element.0) }
    }
}

impl TextBox for Focused {
    fn look(&mut self) -> Look {
        if !self.still_focused() {
            return Look::Gone;
        }
        // A "show password" switch can turn a box into a password field, so this is checked every time.
        if maybe_password(&self.element) {
            return Look::Gone;
        }
        let length = attribute(&self.element, "AXNumberOfCharacters").and_then(|n| number(&n));
        if length.is_some_and(|n| n > MAX_CHARS) {
            return Look::Gone;
        }
        match attribute(&self.element, "AXValue").and_then(|v| string(&v)) {
            Some(text) if text.chars().count() as i64 <= MAX_CHARS => Look::Text(text),
            _ => Look::Gone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // How the focused box answers, never its text: cargo test --lib learn::macos -- --ignored --nocapture
    #[test]
    #[ignore = "reads the focused app's Accessibility tree; run by hand"]
    fn probe_the_focused_box() {
        let wait = std::env::var("LOCAL_STT_PROBE_WAIT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        std::thread::sleep(std::time::Duration::from_secs(wait));
        #[link(name = "AppKit", kind = "framework")]
        extern "C" {
            fn NSApplicationLoad() -> bool;
        }
        // SAFETY: a plain call; without a window server connection, as the app has, AX answers -25204.
        unsafe { NSApplicationLoad() };
        // SAFETY: a plain call; the system-wide element is owned and released by Owned.
        let system = unsafe { Owned(AXUIElementCreateSystemWide()) };
        let app = element(&system, "AXFocusedApplication");
        let target = app.as_ref().and_then(|a| element(a, "AXFocusedUIElement"));
        let role = target
            .as_ref()
            .and_then(|f| attribute(f, "AXRole"))
            .and_then(|r| string(&r));
        let subrole_rc = target.as_ref().map(|f| {
            let key = cfstr("AXSubrole");
            let mut out: CFTypeRef = std::ptr::null();
            // SAFETY: f is a live AXUIElement; a value that comes back is released by Owned.
            let rc = unsafe { AXUIElementCopyAttributeValue(f.0, key.0, &mut out) };
            drop(Owned(out));
            rc
        });
        let chars = target
            .as_ref()
            .and_then(|f| attribute(f, "AXNumberOfCharacters"))
            .and_then(|n| number(&n));
        // SAFETY: a plain call with no arguments.
        let trusted = unsafe { AXIsProcessTrusted() };
        println!(
            "trusted={trusted} app={:?} bundle={:?} role={role:?} subrole_rc={subrole_rc:?} password={:?} chars={chars:?} watched={}",
            crate::focus::app_name(),
            crate::focus::bundle_id(),
            target.as_ref().map(maybe_password),
            focused().is_some(),
        );
    }
}
