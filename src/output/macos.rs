//! macOS Cmd+V and Cmd+C via CGEventPost, on the key that types the letter in the current keyboard layout.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc;
use std::time::Duration;

type CGEventSourceRef = *mut c_void;
type CGEventRef = *mut c_void;

const COMBINED_SESSION_STATE: i32 = 0; // kCGEventSourceStateCombinedSessionState
const HID_EVENT_TAP: u32 = 0; // kCGHIDEventTap
const COMMAND_MASK: u64 = 0x0010_0000; // kCGEventFlagMaskCommand (NX_COMMANDMASK)
const KEY_V: u16 = 9; // kVK_ANSI_V, used when the layout lookup fails
const KEY_C: u16 = 8; // kVK_ANSI_C, used when the layout lookup fails
const CMD_STATE: u32 = 1; // cmdKey >> 8, the modifierKeyState UCKeyTranslate takes
const NO_STATE: u32 = 0;
const NO_DEAD_KEYS: u32 = 1; // kUCKeyTranslateNoDeadKeysMask
const KEY_ACTION_DOWN: u16 = 0; // kUCKeyActionDown
const KEY_CODES: u16 = 128;
const MAIN_THREAD_WAIT: Duration = Duration::from_millis(300);

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: u16,
        key_down: bool,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventSourceGetKeyboardType(source: CGEventSourceRef) -> u32;
}

#[allow(non_upper_case_globals)]
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const c_void;
}

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn UCKeyTranslate(
        layout: *const c_void,
        virtual_key: u16,
        key_action: u16,
        modifier_state: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_len: usize,
        actual_len: *mut usize,
        chars: *mut u16,
    ) -> i32;
}

#[allow(non_upper_case_globals)]
extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn pthread_main_np() -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
}

// Owns one retained CF object and releases it on drop.
struct Cf(*mut c_void);

impl Cf {
    fn new(raw: *mut c_void) -> Option<Cf> {
        if raw.is_null() {
            None
        } else {
            Some(Cf(raw))
        }
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: self.0 is a non-null object we own from a Create call, released once here.
        unsafe { CFRelease(self.0) }
    }
}

fn new_source() -> Option<Cf> {
    // SAFETY: plain value argument; returns an owned source or null.
    Cf::new(unsafe { CGEventSourceCreate(COMBINED_SESSION_STATE) })
}

// A shortcut letter and the ANSI key code used when the layout has no key for it.
#[derive(Clone, Copy)]
struct Letter {
    ch: char,
    default: u16,
    last: &'static AtomicU16,
}

const V: Letter = Letter {
    ch: 'v',
    default: KEY_V,
    last: &LAST_V_KEY,
};
const C: Letter = Letter {
    ch: 'c',
    default: KEY_C,
    last: &LAST_C_KEY,
};

// First key that types the letter: the default key wins when it does, so common layouts keep it.
fn choose_key(letter: Letter, translate: impl Fn(u16, u32) -> Option<char>) -> u16 {
    let types_it = |code: u16, state: u32| {
        translate(code, state).is_some_and(|c| c.eq_ignore_ascii_case(&letter.ch))
    };
    // The Command table first: it is what a shortcut sees, for example Dvorak-QWERTY keeps key 9.
    for state in [CMD_STATE, NO_STATE] {
        if types_it(letter.default, state) {
            return letter.default;
        }
        if let Some(code) = (0..KEY_CODES).find(|code| types_it(*code, state)) {
            return code;
        }
    }
    letter.default
}

#[cfg(test)]
fn choose_v_key(translate: impl Fn(u16, u32) -> Option<char>) -> u16 {
    choose_key(V, translate)
}

fn translate_key(layout: *const u8, keyboard_type: u32, code: u16, state: u32) -> Option<char> {
    let mut dead_keys = 0u32;
    let mut len = 0usize;
    let mut chars = [0u16; 4];
    // SAFETY: layout is a live 'uchr' blob, and every out pointer is a local of the size passed.
    let status = unsafe {
        UCKeyTranslate(
            layout.cast(),
            code,
            KEY_ACTION_DOWN,
            state,
            keyboard_type,
            NO_DEAD_KEYS,
            &mut dead_keys,
            chars.len(),
            &mut len,
            chars.as_mut_ptr(),
        )
    };
    if status != 0 || len != 1 {
        return None;
    }
    char::from_u32(u32::from(chars[0]))
}

// Must run on the main thread: Text Input Source calls assert off it on recent macOS.
fn lookup_key(keyboard_type: u32, letter: Letter) -> Option<u16> {
    // SAFETY: returns an owned input source or null.
    let layout_source = Cf::new(unsafe { TISCopyCurrentKeyboardLayoutInputSource() })?;
    // SAFETY: the source is live, and the property is a CFData borrowed from it (null when absent).
    let data =
        unsafe { TISGetInputSourceProperty(layout_source.0, kTISPropertyUnicodeKeyLayoutData) };
    if data.is_null() {
        return None;
    }
    // SAFETY: data is a live CFData owned by layout_source, which outlives the lookups below.
    let layout = unsafe { CFDataGetBytePtr(data) };
    if layout.is_null() {
        return None;
    }
    Some(choose_key(letter, |code, state| {
        translate_key(layout, keyboard_type, code, state)
    }))
}

struct LookupJob {
    keyboard_type: u32,
    letter: Letter,
    reply: mpsc::Sender<Option<u16>>,
}

extern "C" fn run_lookup(context: *mut c_void) {
    // SAFETY: context is the Box leaked by key_code for exactly this one call.
    let job = unsafe { Box::from_raw(context.cast::<LookupJob>()) };
    let _ = job.reply.send(lookup_key(job.keyboard_type, job.letter));
}

fn on_main_thread() -> bool {
    // SAFETY: no preconditions.
    unsafe { pthread_main_np() != 0 }
}

fn key_code(source: &Cf, letter: Letter) -> u16 {
    // SAFETY: source is a live CGEventSource.
    let keyboard_type = unsafe { CGEventSourceGetKeyboardType(source.0) };
    let found = if on_main_thread() {
        lookup_key(keyboard_type, letter)
    } else {
        let (reply, answer) = mpsc::channel();
        let job = Box::into_raw(Box::new(LookupJob {
            keyboard_type,
            letter,
            reply,
        }));
        // SAFETY: the main queue is a process-lifetime global; run_lookup frees the job once it runs.
        unsafe { dispatch_async_f(std::ptr::addr_of!(_dispatch_main_q), job.cast(), run_lookup) };
        answer.recv_timeout(MAIN_THREAD_WAIT).ok().flatten()
    };
    if let Some(code) = found {
        letter.last.store(code, Ordering::Relaxed);
        return code;
    }
    // A busy main thread must not turn a Dvorak shortcut into Cmd plus the wrong letter: reuse the last good answer.
    crate::diag::log("shortcut key: layout lookup failed, using the last known key");
    letter.last.load(Ordering::Relaxed)
}

// The last key that typed each letter; starts at the US key until a lookup answers.
static LAST_V_KEY: AtomicU16 = AtomicU16::new(KEY_V);
static LAST_C_KEY: AtomicU16 = AtomicU16::new(KEY_C);

fn key_event(source: &Cf, key_code: u16, key_down: bool) -> Option<Cf> {
    // SAFETY: source is a live CGEventSource; returns an owned event or null.
    let event = Cf::new(unsafe { CGEventCreateKeyboardEvent(source.0, key_code, key_down) })?;
    // SAFETY: event is a live CGEvent.
    unsafe { CGEventSetFlags(event.0, COMMAND_MASK) };
    Some(event)
}

fn post(event: &Cf) {
    // SAFETY: event is a live CGEvent; posting does not consume it.
    unsafe { CGEventPost(HID_EVENT_TAP, event.0) }
}

fn send_command(letter: Letter) -> Result<(), String> {
    let source = new_source().ok_or("could not create a keyboard event source")?;
    let code = key_code(&source, letter);
    let down = key_event(&source, code, true).ok_or("could not create the key-down event")?;
    let up = key_event(&source, code, false).ok_or("could not create the key-up event")?;
    post(&down);
    post(&up);
    Ok(())
}

pub fn send_paste() -> Result<(), String> {
    send_command(V)
}

pub fn send_copy() -> Result<(), String> {
    send_command(C)
}

const KEY_RETURN: u16 = 0x24; // kVK_Return

fn return_event(source: &Cf, key_down: bool) -> Option<Cf> {
    // SAFETY: source is a live CGEventSource; returns an owned event or null.
    let event = Cf::new(unsafe { CGEventCreateKeyboardEvent(source.0, KEY_RETURN, key_down) })?;
    // Zero flags: a modifier still held would turn Return into Cmd+Return or Shift+Return.
    // SAFETY: event is a live CGEvent.
    unsafe { CGEventSetFlags(event.0, 0) };
    Some(event)
}

pub fn send_enter() -> Result<(), String> {
    let source = new_source().ok_or("could not create a keyboard event source")?;
    let down = return_event(&source, true).ok_or("could not create the Return key-down event")?;
    let up = return_event(&source, false).ok_or("could not create the Return key-up event")?;
    post(&down);
    post(&up);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Builds the events without posting, so no keystroke ever reaches the focused app.
    #[test]
    fn paste_events_build_without_posting() {
        let source = new_source().expect("event source");
        for key in [KEY_V, KEY_C] {
            assert!(key_event(&source, key, true).is_some());
            assert!(key_event(&source, key, false).is_some());
        }
    }

    #[test]
    fn copy_follows_the_layout_like_paste() {
        // Dvorak puts "c" on ANSI key 34 (the I key); QWERTY keeps key 8.
        assert_eq!(choose_key(C, layout(&[(8, 'j', 'j'), (34, 'c', 'c')])), 34);
        assert_eq!(choose_key(C, layout(&[(8, 'c', 'c'), (9, 'v', 'v')])), 8);
    }

    // A tiny layout as (key code, unmodified char, Command char) rows.
    fn layout(rows: &'static [(u16, char, char)]) -> impl Fn(u16, u32) -> Option<char> {
        move |code, state| {
            rows.iter()
                .find(|(c, _, _)| *c == code)
                .map(|(_, plain, cmd)| if state == CMD_STATE { *cmd } else { *plain })
        }
    }

    #[test]
    fn qwerty_and_azerty_keep_the_default_key() {
        assert_eq!(choose_v_key(layout(&[(9, 'v', 'v'), (11, 'b', 'b')])), 9);
    }

    #[test]
    fn dvorak_moves_v_to_its_own_key() {
        assert_eq!(choose_v_key(layout(&[(9, 'k', 'k'), (47, 'v', 'v')])), 47);
    }

    #[test]
    fn a_command_table_that_stays_qwerty_keeps_key_9() {
        // Dvorak with Command mapped back to QWERTY: shortcuts still want the physical V.
        assert_eq!(choose_v_key(layout(&[(9, 'k', 'v'), (47, 'v', '.')])), 9);
    }

    #[test]
    fn upper_case_output_still_counts() {
        assert_eq!(choose_v_key(layout(&[(9, 'x', 'x'), (30, 'V', 'V')])), 30);
    }

    #[test]
    fn a_layout_without_v_falls_back_to_key_9() {
        assert_eq!(
            choose_v_key(layout(&[
                (9, '\u{43c}', '\u{43c}'),
                (11, '\u{438}', '\u{438}')
            ])),
            9
        );
        assert_eq!(choose_v_key(|_, _| None), 9);
    }

    #[test]
    fn the_real_layout_lookup_runs_off_the_main_thread_without_crashing() {
        let source = new_source().expect("event source");
        // Under cargo test this is a worker thread with no main queue, so it times out into the default.
        for letter in [V, C] {
            assert!(key_code(&source, letter) < KEY_CODES);
        }
    }

    #[test]
    fn return_events_build_without_posting() {
        let source = new_source().expect("event source");
        assert!(return_event(&source, true).is_some());
        assert!(return_event(&source, false).is_some());
    }
}
