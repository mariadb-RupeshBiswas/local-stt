//! Configurable push-to-talk combo: pure matcher plus OS hooks. Owned by Task 4.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mod clash;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod windows;

pub use clash::Clash;

#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
use windows as os;

#[cfg(not(any(target_os = "macos", windows)))]
mod os {
    use super::{Core, HotkeyEvent};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};

    pub struct Guard;

    pub fn spawn(_core: Arc<Mutex<Core>>, _tx: Sender<HotkeyEvent>) -> Result<Guard, String> {
        Err("global hotkeys are only supported on macOS and Windows".into())
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
    Fn,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Vec<Modifier>,
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyEvent {
    Pressed,
    Released,
    /// Another key cut into the held push-to-talk combo; ends it like Released but never counts as a tap.
    Interrupted,
    /// The hands-free combo went down: start listening, or stop if already listening.
    Toggle,
    /// The edit-selection combo went down or up.
    EditPressed,
    EditReleased,
    Cancel,
    Captured(Combo),
}

/// Name the OS hooks give the Esc key when they report a key event.
const ESCAPE_KEY: &str = "Escape";

pub struct KeyState {
    pub modifiers: BTreeSet<Modifier>,
    pub key: Option<String>,
    pub escape: bool,
}

impl KeyState {
    #[cfg(target_os = "macos")]
    fn nothing_held() -> KeyState {
        KeyState {
            modifiers: BTreeSet::new(),
            key: None,
            escape: false,
        }
    }
}

// Pairs of (modifiers that must all be present, key) that the OS owns.
const REFUSED: &[(&[Modifier], &str)] = &[
    (&[Modifier::Meta], "Q"),
    (&[Modifier::Meta], "W"),
    (&[Modifier::Meta], "Tab"),
    (&[Modifier::Meta], "Space"),
    (&[Modifier::Meta], "H"),
    (&[Modifier::Meta], "M"),
    (&[Modifier::Alt], "Tab"),
    (&[Modifier::Alt], "F4"),
    (&[Modifier::Ctrl, Modifier::Alt], "Delete"),
    (&[Modifier::Ctrl, Modifier::Shift], "Escape"),
    (&[Modifier::Ctrl], "Escape"),
];

// Display order: Apple style, Fn first.
const DISPLAY_ORDER: [Modifier; 5] = [
    Modifier::Fn,
    Modifier::Ctrl,
    Modifier::Alt,
    Modifier::Shift,
    Modifier::Meta,
];

pub struct Matcher {
    modifiers: BTreeSet<Modifier>,
    key: Option<String>,
    held: bool,
    // After an interrupted press, ignore the combo until the modifiers are let go.
    latched: bool,
}

impl Matcher {
    pub fn new(combo: Combo) -> Matcher {
        Matcher {
            modifiers: combo.modifiers.into_iter().collect(),
            key: combo.key,
            held: false,
            latched: false,
        }
    }

    pub fn set_combo(&mut self, combo: Combo) {
        self.modifiers = combo.modifiers.into_iter().collect();
        self.key = combo.key;
        self.reset();
    }

    fn reset(&mut self) {
        self.held = false;
        self.latched = false;
    }

    pub fn update(&mut self, state: &KeyState) -> Option<HotkeyEvent> {
        let modifiers_ok = state.modifiers == self.modifiers;
        let hit = modifiers_ok && !state.escape && state.key == self.key;
        if !self.held {
            if !modifiers_ok {
                self.latched = false;
            }
            if hit && !self.latched {
                self.held = true;
                return Some(HotkeyEvent::Pressed);
            }
            return None;
        }
        if state.escape {
            self.held = false;
            self.latched = modifiers_ok;
            return Some(HotkeyEvent::Cancel);
        }
        if hit {
            return None;
        }
        self.held = false;
        // Letting go of the combo key alone is a normal release, anything else is interference.
        let key_let_go = self.key.is_some() && state.key.is_none();
        self.latched = modifiers_ok && !key_let_go;
        Some(HotkeyEvent::Released)
    }
}

// Modifiers and key seen since the first key went down, sent once everything is up.
#[derive(Default)]
struct Peak {
    modifiers: BTreeSet<Modifier>,
    key: Option<String>,
}

// Push-to-talk, hands-free and edit matchers plus one-shot capture mode, shared between the hook thread and `Hook`.
pub(crate) struct Core {
    matcher: Matcher,
    toggle: Option<Matcher>,
    edit: Option<Matcher>,
    capture: Option<Peak>,
    escape_down: bool,
    keys_up: bool,
    // Set by the app while a recording runs; Esc then cancels it and must not reach the focused app.
    recording: Arc<AtomicBool>,
    // True from a swallowed Esc key-down until its key-up, so the pair is never split.
    esc_swallowed: bool,
    // The hands-free or edit key from its swallowed key-down to its key-up, so auto-repeat never leaks.
    swallowed_key: Option<String>,
}

impl Core {
    fn new(combo: Combo) -> Core {
        Core {
            matcher: Matcher::new(combo),
            toggle: None,
            edit: None,
            capture: None,
            escape_down: false,
            keys_up: true,
            recording: Arc::new(AtomicBool::new(false)),
            esc_swallowed: false,
            swallowed_key: None,
        }
    }

    fn set_capture(&mut self, on: bool) {
        self.capture = on.then(Peak::default);
        self.matcher.reset();
        if let Some(t) = self.toggle.as_mut() {
            t.reset();
        }
        if let Some(e) = self.edit.as_mut() {
            e.reset();
        }
    }

    /// The key that completes the hands-free or edit combo must not also type into the focused app
    /// (it would replace the selection); every other key, and that key without the exact modifiers, passes through.
    fn swallows(&self, event_key: &str, modifiers: &BTreeSet<Modifier>) -> bool {
        if self.capture.is_some() {
            return false;
        }
        [self.toggle.as_ref(), self.edit.as_ref()]
            .into_iter()
            .flatten()
            .any(|t| t.key.as_deref() == Some(event_key) && *modifiers == t.modifiers)
    }

    /// `swallows`, plus every repeat and the key-up of a key whose key-down was held back,
    /// even when a modifier was let go first.
    fn swallows_latched(&mut self, event_key: &str, state: &KeyState) -> bool {
        let down = state.key.as_deref() == Some(event_key);
        if let Some(latched) = self.swallowed_key.as_deref() {
            if latched == event_key {
                if !down {
                    self.swallowed_key = None;
                }
                return true;
            }
            // Another key's event with nothing held means the latched key-up was missed.
            if state.key.is_none() {
                self.swallowed_key = None;
            }
        }
        let hit = self.swallows(event_key, &state.modifiers);
        if hit && down {
            self.swallowed_key = Some(event_key.to_string());
        }
        hit
    }

    /// Esc with a system chord held (Cmd+Opt+Esc Force Quit, Ctrl+Shift+Esc Task Manager) must reach the OS,
    /// unless those modifiers are one of our own shortcuts held down.
    fn is_system_chord(&self, modifiers: &BTreeSet<Modifier>) -> bool {
        let system = modifiers.contains(&Modifier::Meta)
            || (modifiers.contains(&Modifier::Ctrl) && modifiers.contains(&Modifier::Shift));
        let ours = [
            Some(&self.matcher),
            self.toggle.as_ref(),
            self.edit.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|m| m.modifiers == *modifiers);
        system && !ours
    }

    /// Esc that cancels a recording is held back from the focused app; Esc at any other time passes.
    fn swallows_escape(&mut self, event_key: &str, escape_down: bool) -> bool {
        if event_key != ESCAPE_KEY {
            // Esc is up by now, so a key-up lost to a UAC prompt cannot swallow the next Esc.
            if !escape_down {
                self.esc_swallowed = false;
            }
            return false;
        }
        if !escape_down {
            return std::mem::take(&mut self.esc_swallowed);
        }
        if self.capture.is_some() {
            self.esc_swallowed = false;
            return false;
        }
        if self.esc_swallowed || self.recording.load(Ordering::SeqCst) {
            self.esc_swallowed = true;
            return true;
        }
        false
    }

    fn set_toggle(&mut self, combo: Option<Combo>) {
        self.toggle = combo.map(Matcher::new);
    }

    fn set_edit(&mut self, combo: Option<Combo>) {
        self.edit = combo.map(Matcher::new);
    }

    #[cfg(test)]
    fn feed(&mut self, state: &KeyState) -> Option<HotkeyEvent> {
        self.feed_all(state).into_iter().next()
    }

    // Hands-free and edit events go first, so a push-to-talk hold that grows into one is converted, not ended.
    fn feed_all(&mut self, state: &KeyState) -> Vec<HotkeyEvent> {
        self.keys_up = state.modifiers.is_empty() && state.key.is_none();
        if self.capture.is_some() {
            return self.capture(state).into_iter().collect();
        }
        let mut events = Vec::new();
        if let Some(t) = self.toggle.as_mut() {
            if t.update(state) == Some(HotkeyEvent::Pressed) {
                events.push(HotkeyEvent::Toggle);
            }
        }
        if let Some(e) = self.edit.as_mut() {
            match e.update(state) {
                Some(HotkeyEvent::Pressed) => events.push(HotkeyEvent::EditPressed),
                Some(HotkeyEvent::Released) => events.push(HotkeyEvent::EditReleased),
                _ => {}
            }
        }
        match self.matcher.update(state) {
            Some(HotkeyEvent::Cancel) | None => {}
            // latched after a release means the combo's modifiers are still down: another key cut in.
            Some(HotkeyEvent::Released) if self.matcher.latched => {
                events.push(HotkeyEvent::Interrupted)
            }
            Some(event) => events.push(event),
        }
        // Esc cancels any recording, including hands-free when no combo is held.
        let escape_pressed = state.escape && !self.escape_down;
        self.escape_down = state.escape;
        if escape_pressed {
            events.push(HotkeyEvent::Cancel);
        }
        events
    }

    fn capture(&mut self, state: &KeyState) -> Option<HotkeyEvent> {
        let peak = self.capture.as_mut()?;
        if state.escape {
            self.capture = None;
            return Some(HotkeyEvent::Cancel);
        }
        if state.modifiers.is_empty() && state.key.is_none() {
            if peak.modifiers.is_empty() && peak.key.is_none() {
                return None;
            }
            let combo = Combo {
                modifiers: peak.modifiers.iter().copied().collect(),
                key: peak.key.take(),
            };
            self.capture = None;
            return Some(HotkeyEvent::Captured(combo));
        }
        peak.modifiers.extend(state.modifiers.iter().copied());
        if state.key.is_some() {
            peak.key = state.key.clone();
        }
        None
    }
}

fn lock(core: &Mutex<Core>) -> MutexGuard<'_, Core> {
    core.lock().unwrap_or_else(PoisonError::into_inner)
}

// Called from the OS hook threads: match under the lock, send after releasing it.
// Returns true when the OS should drop this key event (the hands-free key, and Esc while recording).
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(crate) fn dispatch(
    core: &Mutex<Core>,
    tx: &Sender<HotkeyEvent>,
    state: &KeyState,
    event_key: Option<&str>,
) -> bool {
    let (events, swallow) = {
        let mut guard = lock(core);
        let events = guard.feed_all(state);
        let swallow = match event_key {
            Some(k) => {
                let held_back = guard.swallows_latched(k, state);
                let chord_down = state.escape && guard.is_system_chord(&state.modifiers);
                // A chord's Esc passes; the key-up still runs so a latched pair is never split.
                let esc = if chord_down {
                    guard.esc_swallowed = false;
                    false
                } else {
                    guard.swallows_escape(k, state.escape)
                };
                held_back || esc
            }
            None => {
                // A reset or modifier change with Esc up means a lost key-up must not linger.
                if !state.escape {
                    guard.esc_swallowed = false;
                }
                if state.key.is_none() {
                    guard.swallowed_key = None;
                }
                false
            }
        };
        (events, swallow)
    };
    for event in events {
        let _ = tx.send(event);
    }
    swallow
}

pub struct Hook {
    core: Arc<Mutex<Core>>,
    recording: Arc<AtomicBool>,
    _guard: os::Guard,
}

impl Hook {
    /// Tell the hook a recording is running, so Esc cancels it without also reaching the focused app.
    pub fn set_recording(&self, on: bool) {
        self.recording.store(on, Ordering::SeqCst);
    }

    pub fn set_combo(&self, combo: Combo) {
        lock(&self.core).matcher.set_combo(combo);
    }

    pub fn set_capture(&self, on: bool) {
        lock(&self.core).set_capture(on);
    }

    pub fn set_toggle(&self, combo: Option<Combo>) {
        lock(&self.core).set_toggle(combo);
    }

    pub fn set_edit(&self, combo: Option<Combo>) {
        lock(&self.core).set_edit(combo);
    }

    /// True when the last key event left no key or modifier down, so a synthetic Cmd+C goes out clean.
    pub fn keys_up(&self) -> bool {
        lock(&self.core).keys_up
    }
}

pub fn default_combo() -> Combo {
    if cfg!(target_os = "macos") {
        Combo {
            modifiers: vec![Modifier::Fn, Modifier::Shift],
            key: None,
        }
    } else {
        Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: None,
        }
    }
}

/// True when both combos use the same keys, whatever order the modifiers were listed in.
pub fn same(a: &Combo, b: &Combo) -> bool {
    let left: BTreeSet<Modifier> = a.modifiers.iter().copied().collect();
    let right: BTreeSet<Modifier> = b.modifiers.iter().copied().collect();
    left == right && a.key == b.key
}

/// True when pressing `b` passes through `a`: `a` is a modifier-only combo whose modifiers are all in `b`
/// (so `a` fires first), and the two are not the same combo.
pub fn leads_into(a: &Combo, b: &Combo) -> bool {
    let left: BTreeSet<Modifier> = a.modifiers.iter().copied().collect();
    let right: BTreeSet<Modifier> = b.modifiers.iter().copied().collect();
    a.key.is_none() && left.is_subset(&right) && !same(a, b)
}

/// Hands-free default: the push-to-talk combo plus Space.
pub fn default_toggle_combo() -> Combo {
    let mut combo = default_combo();
    combo.key = Some("Space".into());
    combo
}

fn is_known_key(key: &str) -> bool {
    match key.as_bytes() {
        b"Space" | [b'A'..=b'Z'] | [b'0'..=b'9'] => true,
        [b'F', digits @ ..] if digits.first().is_some_and(|d| (b'1'..=b'9').contains(d)) => {
            digits.iter().all(u8::is_ascii_digit) && matches!(key[1..].parse::<u8>(), Ok(1..=24))
        }
        _ => false,
    }
}

pub fn validate(c: &Combo) -> Result<(), String> {
    let modifiers: BTreeSet<Modifier> = c.modifiers.iter().copied().collect();
    if modifiers.is_empty() {
        return Err("Add at least one modifier (Ctrl, Alt, Shift, Cmd/Win or Fn).".into());
    }
    if cfg!(windows) && modifiers.contains(&Modifier::Fn) {
        return Err("Windows cannot see the Fn key, pick another modifier.".into());
    }
    let Some(key) = c.key.as_deref() else {
        if modifiers.len() < 2 {
            return Err(
                "A single modifier fires while typing, add a second modifier or a key.".into(),
            );
        }
        return Ok(());
    };
    for (needed, refused_key) in REFUSED {
        if key == *refused_key && needed.iter().all(|m| modifiers.contains(m)) {
            return Err(format!(
                "{} is a system shortcut, pick another combo.",
                display(c)
            ));
        }
    }
    if key == "Escape" {
        return Err("Esc cancels a recording, so it cannot be part of the hotkey.".into());
    }
    if !is_known_key(key) {
        return Err(format!(
            "Key \"{key}\" is not supported, use Space, A-Z, 0-9 or F1-F24."
        ));
    }
    Ok(())
}

pub fn display(c: &Combo) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for m in DISPLAY_ORDER {
        if !c.modifiers.contains(&m) {
            continue;
        }
        parts.push(match m {
            Modifier::Fn => "Fn",
            Modifier::Ctrl => "Ctrl",
            Modifier::Alt => "Alt",
            Modifier::Shift => "Shift",
            Modifier::Meta if cfg!(target_os = "macos") => "Cmd",
            Modifier::Meta => "Win",
        });
    }
    if let Some(key) = c.key.as_deref() {
        parts.push(key);
    }
    parts.join(" + ")
}

pub fn start(combo: Combo, tx: Sender<HotkeyEvent>) -> Result<Hook, String> {
    let core = Arc::new(Mutex::new(Core::new(combo)));
    let recording = Arc::clone(&lock(&core).recording);
    let guard = os::spawn(Arc::clone(&core), tx)?;
    Ok(Hook {
        core,
        recording,
        _guard: guard,
    })
}

#[cfg(target_os = "macos")]
pub fn accessibility_ok(prompt: bool) -> bool {
    macos::accessibility_ok(prompt)
}

#[cfg(not(target_os = "macos"))]
pub fn accessibility_ok(_prompt: bool) -> bool {
    true
}

/// Which of local-stt's shortcuts this computer's system shortcuts also use.
pub fn shortcut_clashes(hold: &Combo, toggle: Option<&Combo>) -> Vec<Clash> {
    #[cfg(target_os = "macos")]
    let taken = clash::apply_mac_overrides(clash::mac_defaults(), &macos::symbolic_overrides());
    #[cfg(windows)]
    let taken = clash::windows_defaults();
    #[cfg(not(any(target_os = "macos", windows)))]
    let taken = Vec::new();
    clash::clashes(hold, toggle, &taken)
}

pub fn uses_fn(c: &Combo) -> bool {
    c.modifiers.contains(&Modifier::Fn)
}

/// macOS: whether pressing Fn (the Globe key) switches the keyboard language, which breaks Fn shortcuts.
#[cfg(target_os = "macos")]
pub fn globe_switches_input() -> bool {
    let out = crate::proc::command("/usr/bin/defaults")
        .args(["export", "com.apple.HIToolbox", "-"])
        .output();
    out.is_ok_and(|o| o.status.success() && globe_switches(&String::from_utf8_lossy(&o.stdout)))
}

#[cfg(not(target_os = "macos"))]
pub fn globe_switches_input() -> bool {
    false
}

// "Press Globe key to" is AppleFnUsageType (1 = Change Input Source); unset, macOS switches once two sources are on.
#[cfg(any(target_os = "macos", test))]
fn globe_switches(plist: &str) -> bool {
    let usage = plist
        .split_once("<key>AppleFnUsageType</key>")
        .and_then(|(_, rest)| rest.trim_start().strip_prefix("<integer>"))
        .and_then(|rest| rest.split_once("</integer>"))
        .and_then(|(n, _)| n.trim().parse::<i64>().ok());
    let enabled = plist
        .split_once("<key>AppleEnabledInputSources</key>")
        .and_then(|(_, rest)| rest.split_once("</array>"))
        .map_or("", |(list, _)| list);
    let layouts = enabled.matches("<string>Keyboard Layout</string>").count();
    let input_modes = enabled.matches("<string>Input Mode</string>").count();
    match usage {
        Some(v) => v == 1,
        None => layouts + input_modes >= 2,
    }
}

#[cfg(test)]
mod dual_tests {
    use super::*;
    fn st(m: &[Modifier], key: Option<&str>, esc: bool) -> KeyState {
        KeyState {
            modifiers: m.iter().copied().collect(),
            key: key.map(String::from),
            escape: esc,
        }
    }
    fn core() -> Core {
        let mut c = Core::new(Combo {
            modifiers: vec![Modifier::Fn, Modifier::Shift],
            key: None,
        });
        c.set_toggle(Some(Combo {
            modifiers: vec![Modifier::Fn, Modifier::Shift],
            key: Some("Space".into()),
        }));
        c
    }
    const FS: &[Modifier] = &[Modifier::Fn, Modifier::Shift];

    #[test]
    fn hold_then_space_emits_toggle_before_release() {
        let mut c = core();
        assert_eq!(c.feed_all(&st(FS, None, false)), vec![HotkeyEvent::Pressed]);
        assert_eq!(
            c.feed_all(&st(FS, Some("Space"), false)),
            vec![HotkeyEvent::Toggle, HotkeyEvent::Interrupted]
        );
        // Letting go of Space while still holding Fn+Shift must not start a new hold.
        assert!(c.feed_all(&st(FS, None, false)).is_empty());
        assert!(c.feed_all(&st(&[], None, false)).is_empty());
    }

    #[test]
    fn a_clean_release_is_released_and_a_cut_in_key_is_interrupted() {
        let mut c = core();
        c.feed_all(&st(FS, None, false));
        assert_eq!(
            c.feed_all(&st(&[], None, false)),
            vec![HotkeyEvent::Released]
        );
        c.feed_all(&st(FS, None, false));
        assert_eq!(
            c.feed_all(&st(FS, Some("Up"), false)),
            vec![HotkeyEvent::Interrupted]
        );
    }

    #[test]
    fn second_press_of_hands_free_combo_toggles_again() {
        let mut c = core();
        c.feed_all(&st(FS, None, false));
        c.feed_all(&st(FS, Some("Space"), false));
        c.feed_all(&st(&[], None, false));
        assert_eq!(c.feed_all(&st(FS, None, false)), vec![HotkeyEvent::Pressed]);
        assert_eq!(
            c.feed_all(&st(FS, Some("Space"), false)),
            vec![HotkeyEvent::Toggle, HotkeyEvent::Interrupted]
        );
    }

    #[test]
    fn only_the_hands_free_key_with_its_modifiers_is_swallowed() {
        let c = core();
        let fs: BTreeSet<Modifier> = FS.iter().copied().collect();
        assert!(c.swallows("Space", &fs));
        assert!(!c.swallows("Space", &BTreeSet::new()));
        assert!(!c.swallows("Space", &[Modifier::Shift].into_iter().collect()));
        assert!(!c.swallows("A", &fs));
    }

    #[test]
    fn nothing_is_swallowed_while_capturing_or_without_a_toggle() {
        let mut c = core();
        let fs: BTreeSet<Modifier> = FS.iter().copied().collect();
        c.set_capture(true);
        assert!(!c.swallows("Space", &fs));
        let mut c = core();
        c.set_toggle(None);
        assert!(!c.swallows("Space", &fs));
    }

    #[test]
    fn escape_passes_when_no_recording_runs() {
        let mut c = core();
        assert!(!c.swallows_escape("Escape", true));
        assert!(!c.swallows_escape("Escape", false));
    }

    #[test]
    fn escape_is_held_back_for_the_whole_press_while_recording() {
        let mut c = core();
        c.recording.store(true, Ordering::SeqCst);
        assert!(c.swallows_escape("Escape", true));
        // Auto-repeat, and a recording that ended mid-press, still swallow the same press.
        c.recording.store(false, Ordering::SeqCst);
        assert!(c.swallows_escape("Escape", true));
        assert!(c.swallows_escape("Escape", false));
        // The next press is a normal Esc again.
        assert!(!c.swallows_escape("Escape", true));
        assert!(!c.swallows_escape("Escape", false));
    }

    #[test]
    fn an_esc_up_for_a_passed_down_is_not_swallowed() {
        let mut c = core();
        assert!(!c.swallows_escape("Escape", true));
        c.recording.store(true, Ordering::SeqCst);
        assert!(!c.swallows_escape("Escape", false));
    }

    #[test]
    fn escape_passes_during_shortcut_capture_and_other_keys_are_untouched() {
        let mut c = core();
        c.recording.store(true, Ordering::SeqCst);
        c.set_capture(true);
        assert!(!c.swallows_escape("Escape", true));
        assert!(!c.swallows_escape("Escape", false));
        c.set_capture(false);
        assert!(!c.swallows_escape("A", true));
        assert!(!c.swallows_escape("Space", true));
        assert!(!c.swallows_escape("Other", false));
    }

    #[test]
    fn dispatch_swallows_escape_only_while_recording() {
        let c = Mutex::new(core());
        let (tx, rx) = std::sync::mpsc::channel();
        let flag = Arc::clone(&lock(&c).recording);
        assert!(!dispatch(&c, &tx, &st(&[], None, true), Some("Escape")));
        assert!(!dispatch(&c, &tx, &st(&[], None, false), Some("Escape")));
        flag.store(true, Ordering::SeqCst);
        assert!(dispatch(&c, &tx, &st(&[], None, true), Some("Escape")));
        assert!(dispatch(&c, &tx, &st(&[], None, false), Some("Escape")));
        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Cancel, HotkeyEvent::Cancel]);
    }

    #[test]
    fn a_reset_with_esc_up_clears_a_lost_key_up() {
        let c = Mutex::new(core());
        let (tx, _rx) = std::sync::mpsc::channel();
        lock(&c).recording.store(true, Ordering::SeqCst);
        assert!(dispatch(&c, &tx, &st(&[], None, true), Some("Escape")));
        lock(&c).recording.store(false, Ordering::SeqCst);
        dispatch(&c, &tx, &st(&[], None, false), None);
        assert!(!dispatch(&c, &tx, &st(&[], None, true), Some("Escape")));
    }

    #[test]
    fn escape_alone_cancels_hands_free() {
        let mut c = core();
        assert_eq!(c.feed_all(&st(&[], None, true)), vec![HotkeyEvent::Cancel]);
        assert!(c.feed_all(&st(&[], None, true)).is_empty());
        assert!(c.feed_all(&st(&[], None, false)).is_empty());
    }

    #[test]
    fn no_toggle_configured_means_no_toggle_events() {
        let mut c = core();
        c.set_toggle(None);
        c.feed_all(&st(FS, None, false));
        assert_eq!(
            c.feed_all(&st(FS, Some("Space"), false)),
            vec![HotkeyEvent::Interrupted]
        );
    }

    const E: Option<&str> = Some("E");

    fn edit_core() -> Core {
        let mut c = core();
        c.set_edit(Some(Combo {
            modifiers: FS.to_vec(),
            key: Some("E".into()),
        }));
        c
    }

    #[test]
    fn a_hold_that_grows_into_the_edit_combo_says_edit_before_release() {
        let mut c = edit_core();
        assert_eq!(c.feed_all(&st(FS, None, false)), vec![HotkeyEvent::Pressed]);
        assert_eq!(
            c.feed_all(&st(FS, E, false)),
            vec![HotkeyEvent::EditPressed, HotkeyEvent::Interrupted]
        );
        assert_eq!(
            c.feed_all(&st(FS, None, false)),
            vec![HotkeyEvent::EditReleased],
            "edit key up with the modifiers still down starts no new hold"
        );
        assert!(c.feed_all(&st(&[], None, false)).is_empty());
        assert!(c.keys_up);
    }

    #[test]
    fn the_edit_key_is_swallowed_only_with_its_modifiers() {
        let c = edit_core();
        let fs: BTreeSet<Modifier> = FS.iter().copied().collect();
        assert!(c.swallows("E", &fs));
        assert!(!c.swallows("E", &BTreeSet::new()));
        assert!(c.swallows("Space", &fs), "hands-free key still held back");
        let mut c = core();
        c.set_edit(None);
        assert!(!c.swallows("E", &fs));
    }

    fn dispatch_events(c: &mut Core, state: &KeyState, key: &str) -> bool {
        let (tx, _rx) = std::sync::mpsc::channel();
        let core = Mutex::new(std::mem::replace(c, Core::new(fn_shift_combo())));
        let held_back = dispatch(&core, &tx, state, Some(key));
        *c = core.into_inner().unwrap();
        held_back
    }

    fn fn_shift_combo() -> Combo {
        Combo {
            modifiers: FS.to_vec(),
            key: None,
        }
    }

    #[test]
    fn edit_key_repeats_and_key_up_stay_held_back_after_a_modifier_is_let_go() {
        let mut c = edit_core();
        assert!(dispatch_events(&mut c, &st(FS, E, false), "E"), "key-down");
        let shift_only = [Modifier::Shift];
        assert!(
            dispatch_events(&mut c, &st(&shift_only, E, false), "E"),
            "a repeat after Fn went up"
        );
        assert!(
            dispatch_events(&mut c, &st(&shift_only, None, false), "E"),
            "its key-up"
        );
        assert!(
            !dispatch_events(&mut c, &st(&shift_only, E, false), "E"),
            "a fresh E without the combo types normally"
        );
    }

    #[test]
    fn a_lost_key_up_does_not_hold_the_key_back_forever() {
        let mut c = edit_core();
        assert!(dispatch_events(&mut c, &st(FS, E, false), "E"));
        assert!(!dispatch_events(&mut c, &st(&[], None, false), "A"));
        assert!(!dispatch_events(&mut c, &st(&[], E, false), "E"));
    }

    #[test]
    fn esc_with_a_system_chord_reaches_the_os_but_our_own_hold_does_not_count() {
        let mut c = edit_core();
        let force_quit = [Modifier::Meta, Modifier::Alt];
        let task_manager = [Modifier::Ctrl, Modifier::Shift];
        let set: BTreeSet<Modifier> = force_quit.into_iter().collect();
        assert!(c.is_system_chord(&set));
        assert!(c.is_system_chord(&task_manager.into_iter().collect()));
        assert!(!c.is_system_chord(&BTreeSet::new()));
        assert!(
            !c.is_system_chord(&FS.iter().copied().collect()),
            "our hold, Esc cancels it"
        );
        c.recording.store(true, Ordering::SeqCst);
        assert!(!dispatch_events(
            &mut c,
            &st(&force_quit, None, true),
            "Escape"
        ));
        assert!(
            dispatch_events(&mut c, &st(&[], None, true), "Escape"),
            "bare Esc still cancels"
        );
    }

    #[test]
    fn a_modifier_only_combo_leads_into_a_longer_one() {
        let ctrl_alt = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: None,
        };
        let ctrl_alt_e = Combo {
            key: Some("E".into()),
            ..ctrl_alt.clone()
        };
        let three = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt, Modifier::Shift],
            key: None,
        };
        assert!(leads_into(&ctrl_alt, &ctrl_alt_e));
        assert!(leads_into(&ctrl_alt, &three));
        assert!(!leads_into(&three, &ctrl_alt));
        assert!(
            !leads_into(&ctrl_alt_e, &ctrl_alt),
            "a keyed combo fires only on its key"
        );
        assert!(
            !leads_into(&ctrl_alt, &ctrl_alt),
            "identical combos are a different check"
        );
    }

    #[test]
    fn no_edit_combo_means_no_edit_events() {
        let mut c = core();
        c.feed_all(&st(FS, None, false));
        assert_eq!(
            c.feed_all(&st(FS, E, false)),
            vec![HotkeyEvent::Interrupted]
        );
        assert!(!c.keys_up);
    }

    #[test]
    fn a_lost_esc_key_up_does_not_swallow_the_next_esc() {
        let mut c = core();
        c.recording.store(true, Ordering::SeqCst);
        assert!(c.swallows_escape("Escape", true));
        c.recording.store(false, Ordering::SeqCst);
        // The key-up never arrives; another key goes by with Esc up.
        assert!(!c.swallows_escape("A", false));
        assert!(!c.swallows_escape("Escape", true));
    }

    #[test]
    fn same_ignores_modifier_order() {
        let a = Combo {
            modifiers: vec![Modifier::Fn, Modifier::Shift],
            key: None,
        };
        let b = Combo {
            modifiers: vec![Modifier::Shift, Modifier::Fn],
            key: None,
        };
        assert!(same(&a, &b));
        assert!(!same(&a, &default_toggle_combo()) || cfg!(windows));
    }

    #[test]
    fn default_toggle_is_valid_and_differs_from_hold() {
        assert!(validate(&default_toggle_combo()).is_ok());
        assert_ne!(default_toggle_combo(), default_combo());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    fn st(m: &[Modifier], key: Option<&str>, esc: bool) -> KeyState {
        KeyState {
            modifiers: m.iter().copied().collect::<BTreeSet<_>>(),
            key: key.map(String::from),
            escape: esc,
        }
    }
    fn fn_shift() -> Combo {
        Combo {
            modifiers: vec![Modifier::Fn, Modifier::Shift],
            key: None,
        }
    }

    #[test]
    fn press_and_release_modifier_only() {
        let mut m = Matcher::new(fn_shift());
        assert_eq!(m.update(&st(&[Modifier::Fn], None, false)), None);
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], None, false)),
            Some(HotkeyEvent::Pressed)
        );
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], None, false)),
            None
        );
        assert_eq!(
            m.update(&st(&[Modifier::Fn], None, false)),
            Some(HotkeyEvent::Released)
        );
    }
    #[test]
    fn extra_modifier_does_not_match() {
        let mut m = Matcher::new(fn_shift());
        assert_eq!(
            m.update(&st(
                &[Modifier::Fn, Modifier::Shift, Modifier::Meta],
                None,
                false
            )),
            None
        );
    }
    #[test]
    fn typing_a_letter_while_held_releases() {
        let mut m = Matcher::new(fn_shift());
        m.update(&st(&[Modifier::Fn, Modifier::Shift], None, false));
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], Some("A"), false)),
            Some(HotkeyEvent::Released)
        );
    }
    #[test]
    fn combo_with_key() {
        let c = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: Some("Space".into()),
        };
        let mut m = Matcher::new(c);
        assert_eq!(
            m.update(&st(&[Modifier::Ctrl, Modifier::Alt], None, false)),
            None
        );
        assert_eq!(
            m.update(&st(&[Modifier::Ctrl, Modifier::Alt], Some("Space"), false)),
            Some(HotkeyEvent::Pressed)
        );
        assert_eq!(
            m.update(&st(&[Modifier::Ctrl, Modifier::Alt], None, false)),
            Some(HotkeyEvent::Released)
        );
    }
    #[test]
    fn escape_while_held_cancels() {
        let mut m = Matcher::new(fn_shift());
        m.update(&st(&[Modifier::Fn, Modifier::Shift], None, false));
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], None, true)),
            Some(HotkeyEvent::Cancel)
        );
        assert_eq!(m.update(&st(&[], None, false)), None);
    }
    #[test]
    fn validate_rules() {
        // Windows hooks cannot see Fn, so Fn combos are refused there by design.
        assert_eq!(validate(&fn_shift()).is_ok(), !cfg!(windows));
        assert!(validate(&default_combo()).is_ok());
        assert!(validate(&Combo {
            modifiers: vec![],
            key: Some("A".into())
        })
        .is_err());
        assert!(validate(&Combo {
            modifiers: vec![Modifier::Meta],
            key: Some("Q".into())
        })
        .is_err());
        assert!(validate(&Combo {
            modifiers: vec![Modifier::Meta],
            key: Some("Tab".into())
        })
        .is_err());
        assert!(validate(&Combo {
            modifiers: vec![Modifier::Alt],
            key: Some("F4".into())
        })
        .is_err());
        assert!(validate(&Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: Some("Delete".into())
        })
        .is_err());
        assert!(validate(&Combo {
            modifiers: vec![Modifier::Shift],
            key: None
        })
        .is_err());
    }
    #[test]
    fn display_is_readable() {
        assert_eq!(display(&fn_shift()), "Fn + Shift");
        assert_eq!(
            display(&Combo {
                modifiers: vec![Modifier::Alt, Modifier::Ctrl],
                key: Some("Space".into())
            }),
            "Ctrl + Alt + Space"
        );
    }
    #[test]
    fn combo_json_roundtrip() {
        let c = fn_shift();
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Combo>(&s).unwrap(), c);
    }

    #[test]
    fn letter_released_while_modifiers_held_does_not_repress() {
        let mut m = Matcher::new(fn_shift());
        let both = [Modifier::Fn, Modifier::Shift];
        m.update(&st(&both, None, false));
        assert_eq!(
            m.update(&st(&both, Some("A"), false)),
            Some(HotkeyEvent::Released)
        );
        assert_eq!(m.update(&st(&both, None, false)), None);
        assert_eq!(m.update(&st(&[Modifier::Fn], None, false)), None);
        assert_eq!(
            m.update(&st(&both, None, false)),
            Some(HotkeyEvent::Pressed)
        );
    }

    #[test]
    fn escape_released_while_modifiers_held_does_not_repress() {
        let mut m = Matcher::new(fn_shift());
        let both = [Modifier::Fn, Modifier::Shift];
        m.update(&st(&both, None, false));
        assert_eq!(m.update(&st(&both, None, true)), Some(HotkeyEvent::Cancel));
        assert_eq!(m.update(&st(&both, None, false)), None);
    }

    #[test]
    fn key_combo_can_be_tapped_repeatedly_while_modifiers_stay_down() {
        let mods = [Modifier::Ctrl, Modifier::Alt];
        let mut m = Matcher::new(Combo {
            modifiers: mods.to_vec(),
            key: Some("Space".into()),
        });
        assert_eq!(
            m.update(&st(&mods, Some("Space"), false)),
            Some(HotkeyEvent::Pressed)
        );
        assert_eq!(
            m.update(&st(&mods, None, false)),
            Some(HotkeyEvent::Released)
        );
        assert_eq!(
            m.update(&st(&mods, Some("Space"), false)),
            Some(HotkeyEvent::Pressed)
        );
    }

    #[test]
    fn escape_without_a_hold_is_ignored() {
        let mut m = Matcher::new(fn_shift());
        assert_eq!(m.update(&st(&[], None, true)), None);
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], None, true)),
            None
        );
    }

    #[test]
    fn set_combo_switches_the_trigger() {
        let mut m = Matcher::new(fn_shift());
        m.set_combo(Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: None,
        });
        assert_eq!(
            m.update(&st(&[Modifier::Fn, Modifier::Shift], None, false)),
            None
        );
        let s = st(&[Modifier::Ctrl, Modifier::Alt], None, false);
        assert_eq!(m.update(&s), Some(HotkeyEvent::Pressed));
    }

    #[test]
    fn capture_sends_the_peak_combo_once_everything_is_up() {
        let mut core = Core::new(fn_shift());
        core.set_capture(true);
        assert_eq!(core.feed(&st(&[Modifier::Ctrl], None, false)), None);
        assert_eq!(
            core.feed(&st(&[Modifier::Ctrl, Modifier::Alt], None, false)),
            None
        );
        assert_eq!(
            core.feed(&st(&[Modifier::Ctrl, Modifier::Alt], Some("Space"), false)),
            None
        );
        assert_eq!(core.feed(&st(&[Modifier::Ctrl], None, false)), None);
        let want = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: Some("Space".into()),
        };
        assert_eq!(
            core.feed(&st(&[], None, false)),
            Some(HotkeyEvent::Captured(want))
        );
        // One-shot: the next hold is a normal press again.
        let both = [Modifier::Fn, Modifier::Shift];
        assert_eq!(
            core.feed(&st(&both, None, false)),
            Some(HotkeyEvent::Pressed)
        );
    }

    #[test]
    fn capture_with_nothing_pressed_sends_nothing() {
        let mut core = Core::new(fn_shift());
        core.set_capture(true);
        assert_eq!(core.feed(&st(&[], None, false)), None);
    }

    #[test]
    fn escape_aborts_capture() {
        let mut core = Core::new(fn_shift());
        core.set_capture(true);
        core.feed(&st(&[Modifier::Ctrl], None, false));
        assert_eq!(
            core.feed(&st(&[Modifier::Ctrl], None, true)),
            Some(HotkeyEvent::Cancel)
        );
        assert_eq!(core.feed(&st(&[], None, false)), None);
    }

    #[test]
    fn validate_accepts_the_documented_alphabet() {
        let ok = |key: &str| {
            validate(&Combo {
                modifiers: vec![Modifier::Ctrl, Modifier::Alt],
                key: Some(key.into()),
            })
        };
        for key in ["Space", "A", "Z", "0", "9", "F1", "F9", "F10", "F24"] {
            assert!(ok(key).is_ok(), "{key} should be accepted");
        }
        for key in [
            "a", "F0", "F25", "F01", "F+1", "Tab", "Escape", "Enter", "", "AB",
        ] {
            assert!(ok(key).is_err(), "{key} should be refused");
        }
    }

    #[test]
    fn validate_refuses_system_shortcuts_with_extra_modifiers() {
        let shift_cmd_q = Combo {
            modifiers: vec![Modifier::Meta, Modifier::Shift],
            key: Some("Q".into()),
        };
        assert!(validate(&shift_cmd_q).is_err());
        let ctrl_esc = Combo {
            modifiers: vec![Modifier::Ctrl],
            key: Some("Escape".into()),
        };
        assert!(validate(&ctrl_esc).is_err());
        let ctrl_alt_a = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: Some("A".into()),
        };
        assert!(validate(&ctrl_alt_a).is_ok());
    }

    #[test]
    fn display_names_meta_per_platform() {
        let c = Combo {
            modifiers: vec![Modifier::Shift, Modifier::Meta],
            key: Some("K".into()),
        };
        let want = if cfg!(target_os = "macos") {
            "Shift + Cmd + K"
        } else {
            "Shift + Win + K"
        };
        assert_eq!(display(&c), want);
    }

    #[test]
    fn default_combo_is_valid() {
        assert_eq!(validate(&default_combo()), Ok(()));
    }

    fn hitoolbox(usage: Option<i64>, kinds: &[&str]) -> String {
        let mut s = String::from("<plist><dict>\n");
        if let Some(u) = usage {
            s += &format!("\t<key>AppleFnUsageType</key>\n\t<integer>{u}</integer>\n");
        }
        s += "\t<key>AppleEnabledInputSources</key>\n\t<array>\n";
        for kind in kinds {
            s += &format!(
                "\t\t<dict><key>InputSourceKind</key>\n\t\t<string>{kind}</string></dict>\n"
            );
        }
        // Selected and history lists repeat sources; only the enabled list counts.
        s += "\t</array>\n\t<key>AppleSelectedInputSources</key>\n\t<array>\n";
        s += "\t\t<dict><key>InputSourceKind</key><string>Keyboard Layout</string></dict>\n\t</array>\n</dict></plist>";
        s
    }

    #[test]
    fn the_globe_key_breaks_fn_shortcuts_only_when_it_switches_input() {
        let two = [
            "Keyboard Layout",
            "Keyboard Layout",
            "Non Keyboard Input Method",
        ];
        assert!(globe_switches(&hitoolbox(None, &two)));
        assert!(globe_switches(&hitoolbox(Some(1), &["Keyboard Layout"])));
        assert!(globe_switches(&hitoolbox(
            None,
            &["Keyboard Layout", "Input Mode"]
        )));
        assert!(!globe_switches(&hitoolbox(Some(0), &two)));
        assert!(!globe_switches(&hitoolbox(Some(2), &two)));
        assert!(!globe_switches(&hitoolbox(
            None,
            &["Keyboard Layout", "Non Keyboard Input Method"]
        )));
        assert!(!globe_switches(""));
    }

    #[test]
    fn only_shortcuts_with_fn_are_affected() {
        assert!(uses_fn(&default_combo()) == cfg!(target_os = "macos"));
        let ctrl_alt = Combo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: None,
        };
        assert!(!uses_fn(&ctrl_alt));
    }
}
