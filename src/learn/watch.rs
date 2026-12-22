//! Watching the text box after a paste: when the pasted words show up, and how the box reads once the user is done.

use super::fixes;
use std::time::Duration;

/// What one look at the text box the paste went into found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Text(String),
    /// Focus moved on, the box became a password field, or it cannot be read: watching stops.
    Gone,
}

/// The text box the paste went into.
pub trait TextBox {
    fn look(&mut self) -> Look;
}

/// How long to wait for the paste to show, and how long and how often to look after that.
pub struct Timing {
    pub landing_step: Duration,
    pub landing_looks: u32,
    pub step: Duration,
    pub looks: u32,
}

// The paste shows within three seconds (a browser builds its tree late); fixes come within a minute and a half.
pub const TIMING: Timing = Timing {
    landing_step: Duration::from_millis(200),
    landing_looks: 15,
    step: Duration::from_millis(500),
    looks: 180,
};

/// The box just after the paste and as the user left it; None when the paste never showed or nothing changed.
/// Only text seen twice in a row counts, so a word still being typed is never learned half done.
/// `wait` sleeps and returns false once watching should stop (another dictation, learning turned off).
pub fn watch(
    text_box: &mut impl TextBox,
    pasted: &str,
    timing: &Timing,
    wait: &mut impl FnMut(Duration) -> bool,
) -> Option<(String, String)> {
    let mut before = None;
    for _ in 0..timing.landing_looks {
        if !wait(timing.landing_step) {
            return None;
        }
        match text_box.look() {
            Look::Text(text) if fixes::shows(&text, pasted) => {
                before = Some(text);
                break;
            }
            Look::Text(_) => {}
            Look::Gone => return None,
        }
    }
    let before = before?;
    let mut settled = before.clone();
    let mut previous = before.clone();
    for _ in 0..timing.looks {
        if !wait(timing.step) {
            break;
        }
        let text = match text_box.look() {
            Look::Text(text) => text,
            Look::Gone => break,
        };
        // A sent message, a placeholder or the next message: the last settled text is how the user left it.
        if text.trim().is_empty() || !fixes::intact(&before, &text, pasted) {
            break;
        }
        if text == previous {
            settled = text.clone();
        }
        previous = text;
    }
    (settled != before).then_some((before, settled))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    // Plays back a script of looks; once it runs out, the box keeps its last text.
    struct Scripted {
        looks: VecDeque<Look>,
        last: Look,
        count: usize,
    }

    impl Scripted {
        fn new(looks: &[Look]) -> Self {
            Scripted {
                looks: looks.iter().cloned().collect(),
                last: Look::Gone,
                count: 0,
            }
        }
    }

    impl TextBox for Scripted {
        fn look(&mut self) -> Look {
            self.count += 1;
            if let Some(next) = self.looks.pop_front() {
                self.last = next;
            }
            self.last.clone()
        }
    }

    fn text(s: &str) -> Look {
        Look::Text(s.to_string())
    }

    const FAST: Timing = Timing {
        landing_step: Duration::ZERO,
        landing_looks: 3,
        step: Duration::ZERO,
        looks: 5,
    };

    fn always(_: Duration) -> bool {
        true
    }

    #[test]
    fn a_fix_then_a_send_keeps_the_box_as_it_was_before_sending() {
        let mut slow_app = Scripted::new(&[
            text("Hi"),
            text("Hi ask rupees"),
            text("Hi ask Rupesh"),
            text("Hi ask Rupesh"),
            text(""),
        ]);
        let seen = watch(&mut slow_app, "ask rupees", &FAST, &mut always);
        assert_eq!(
            seen,
            Some(("Hi ask rupees".to_string(), "Hi ask Rupesh".to_string()))
        );
    }

    #[test]
    fn a_paste_that_never_shows_is_not_watched() {
        let mut other = Scripted::new(&[text("something else")]);
        assert_eq!(watch(&mut other, "ask rupees", &FAST, &mut always), None);
        assert_eq!(other.count, FAST.landing_looks as usize);
    }

    #[test]
    fn an_unreadable_box_stops_at_once() {
        let mut secure = Scripted::new(&[Look::Gone, text("ask rupees")]);
        assert_eq!(watch(&mut secure, "ask rupees", &FAST, &mut always), None);
        assert_eq!(secure.count, 1);
    }

    #[test]
    fn a_word_still_being_typed_is_not_kept() {
        let mut typing = Scripted::new(&[
            text("ask rupees"),
            text("ask Rup"),
            text("ask Rupe"),
            text("ask Rupesh"),
            Look::Gone,
        ]);
        assert_eq!(watch(&mut typing, "ask rupees", &FAST, &mut always), None);
    }

    #[test]
    fn a_placeholder_or_the_next_message_ends_the_watch() {
        let mut chat = Scripted::new(&[
            text("ask rupees about the plan"),
            text("ask Rupesh about the plan"),
            text("ask Rupesh about the plan"),
            text("Message the team"),
            text("Message the team"),
        ]);
        let seen = watch(&mut chat, "ask rupees about the plan", &FAST, &mut always);
        assert_eq!(
            seen.map(|(_, after)| after),
            Some("ask Rupesh about the plan".to_string())
        );
    }

    #[test]
    fn moving_focus_keeps_what_was_seen_before() {
        let mut moved = Scripted::new(&[
            text("ask rupees"),
            text("ask Rupesh"),
            text("ask Rupesh"),
            Look::Gone,
        ]);
        let seen = watch(&mut moved, "ask rupees", &FAST, &mut always);
        assert_eq!(seen.map(|(_, after)| after), Some("ask Rupesh".to_string()));
    }

    #[test]
    fn nothing_changed_means_nothing_to_learn() {
        let mut still = Scripted::new(&[text("ask rupees")]);
        assert_eq!(watch(&mut still, "ask rupees", &FAST, &mut always), None);
        assert_eq!(still.count, 1 + FAST.looks as usize);
    }

    #[test]
    fn a_new_dictation_stops_the_watch_and_keeps_the_fixes_so_far() {
        let mut box_ = Scripted::new(&[text("ask rupees"), text("ask Rupesh"), text("ask Rupesh")]);
        let mut waits = 0;
        let mut until_next_dictation = |_: Duration| {
            waits += 1;
            waits <= 3
        };
        let seen = watch(&mut box_, "ask rupees", &FAST, &mut until_next_dictation);
        assert_eq!(seen.map(|(_, after)| after), Some("ask Rupesh".to_string()));
        assert_eq!(box_.count, 3);
    }

    #[test]
    fn stopping_before_the_paste_shows_watches_nothing() {
        let mut box_ = Scripted::new(&[text("ask rupees")]);
        assert_eq!(watch(&mut box_, "ask rupees", &FAST, &mut |_| false), None);
        assert_eq!(box_.count, 0);
    }
}
