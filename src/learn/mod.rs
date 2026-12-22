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
use std::time::Duration;
use store::Learned;

// A browser builds its accessibility tree a moment after it is first asked, so the box is looked for a few times.
const FOCUS_TRIES: u32 = 5;
const FOCUS_RETRY: Duration = Duration::from_millis(300);

// Bumped by every paste, dictation and edit; a watch keeps going only while the number is still its own.
static WATCH: AtomicU64 = AtomicU64::new(0);
// Loaded from disk on first use; every change is saved at once.
static LEARNED: Mutex<Option<Learned>> = Mutex::new(None);
// Bumped under the LEARNED lock when learning is turned off, so a watch still running then never writes again.
static EPOCH: AtomicU64 = AtomicU64::new(0);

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
    with_learned(|learned| {
        EPOCH.fetch_add(1, Ordering::SeqCst);
        *learned = Learned::default();
        store::delete();
    });
}

/// The current learning epoch, to hand to `teach` from a watch.
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::SeqCst)
}

/// One learning pass over the fixes found after a paste; true when the learned rules changed.
/// Nothing is learned when learning was turned off since `epoch` was read.
pub fn teach(found: &[fixes::Fix], own: &[WordReplacement], epoch: u64) -> bool {
    with_learned(|learned| {
        let now = EPOCH.load(Ordering::SeqCst);
        let Some(change) = learn_if_current(learned, now, epoch, found, own) else {
            return false;
        };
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

// A watch that began before learning was turned off learns nothing, and leaves no file behind.
fn learn_if_current(
    learned: &mut Learned,
    now: u64,
    began: u64,
    found: &[fixes::Fix],
    own: &[WordReplacement],
) -> Option<store::Change> {
    (now == began).then(|| learned.learn(found, own))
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
        let mut found_box = None;
        for _ in 0..FOCUS_TRIES {
            found_box = platform::focused();
            if found_box.is_some() || WATCH.load(Ordering::SeqCst) != id {
                break;
            }
            std::thread::sleep(FOCUS_RETRY);
        }
        let Some(mut text_box) = found_box else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_from_before_learning_was_turned_off_learns_nothing() {
        let found = [fixes::Fix {
            heard: "cooper netties".into(),
            fixed: "Kubernetes".into(),
            sentence_start: false,
        }];
        let mut learned = Learned::default();
        assert_eq!(learn_if_current(&mut learned, 2, 1, &found, &[]), None);
        assert_eq!(learned, Learned::default());
        let change = learn_if_current(&mut learned, 2, 2, &found, &[]);
        assert_eq!(change.map(|c| c.learned), Some(1));
    }
}
