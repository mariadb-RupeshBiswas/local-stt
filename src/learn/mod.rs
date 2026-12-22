//! Learn from my fixes: after a paste, local-stt watches that text box for the words the user corrects,
//! and fixes that look like mishearings become rules applied after the user's own Words list.

pub mod fixes;
#[cfg(target_os = "macos")]
mod macos;
pub mod store;
pub mod watch;
#[cfg(windows)]
mod windows;

use crate::app::lock;
use crate::config::WordReplacement;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use store::Learned;

// Bumped by every paste, dictation and edit; a watch keeps going only while the number is still its own.
static WATCH: AtomicU64 = AtomicU64::new(0);
// Loaded from disk on first use; every change is saved at once.
static LEARNED: Mutex<Option<Learned>> = Mutex::new(None);

fn with_learned<T>(f: impl FnOnce(&mut Learned) -> T) -> T {
    let mut slot = lock(&LEARNED);
    let learned = slot.get_or_insert_with(store::load);
    f(learned)
}

/// Stops the watch in progress: a new dictation or edit is about to change the text box.
pub fn interrupt() {
    WATCH.fetch_add(1, Ordering::SeqCst);
}

/// The rules a dictation uses: the user's own Words list, then what learning added.
pub fn rules(own: &[WordReplacement]) -> Vec<WordReplacement> {
    with_learned(|learned| learned.rules_after(own))
}

/// The rules learning added, for the Words settings.
pub fn learned_rules() -> Vec<WordReplacement> {
    with_learned(|learned| learned.rules.clone())
}

/// Removes a learned rule for good; false when it was not there.
pub fn forget(rule: &WordReplacement) -> bool {
    with_learned(|learned| {
        let found = learned.forget(rule);
        if found {
            store::save(learned);
        }
        found
    })
}

/// Learning turned off: stop watching and delete everything it kept.
pub fn clear() {
    interrupt();
    with_learned(|learned| *learned = Learned::default());
    store::delete();
}

/// One learning pass over the fixes found after a paste; true when the learned rules changed.
pub fn teach(found: &[fixes::Fix], own: &[WordReplacement]) -> bool {
    with_learned(|learned| {
        let change = learned.learn(found, own);
        store::save(learned);
        if change.any() {
            crate::diag::log(&format!(
                "learn: {} learned, {} taken back",
                change.learned, change.unlearned
            ));
        }
        change.any()
    })
}

/// Watches the focused text box after a paste, on its own thread, and learns from the fixes made there.
/// `still_on` is asked before every look, so turning learning off stops the watch within a second.
#[cfg(any(target_os = "macos", windows))]
pub fn after_paste(
    pasted: &str,
    still_on: impl Fn() -> bool + Send + 'static,
    learned: impl FnOnce(&[fixes::Fix]) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    use macos as platform;
    #[cfg(windows)]
    use windows as platform;
    let id = WATCH.fetch_add(1, Ordering::SeqCst) + 1;
    let pasted = pasted.to_string();
    std::thread::spawn(move || {
        let Some(mut text_box) = platform::focused() else {
            return;
        };
        let mut wait = |pause| {
            std::thread::sleep(pause);
            WATCH.load(Ordering::SeqCst) == id && still_on()
        };
        let Some((before, after)) = watch::watch(&mut text_box, &pasted, &watch::TIMING, &mut wait)
        else {
            return;
        };
        let found = fixes::fixes(&before, &after, &pasted);
        if !found.is_empty() {
            learned(&found);
        }
    });
}

/// Other systems have no text box reader yet; nothing is watched.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn after_paste(
    _pasted: &str,
    _still_on: impl Fn() -> bool + Send + 'static,
    _learned: impl FnOnce(&[fixes::Fix]) + Send + 'static,
) {
}
