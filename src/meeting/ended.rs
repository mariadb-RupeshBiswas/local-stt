//! Call-ended prompt for a running note: a pure state machine that decides when to ask, never stops a note.

/// The call app has let go of the microphone for this long.
pub const RELEASE_MS: u64 = 5_000;
/// Neither side has carried sound for this long.
pub const BOTH_QUIET_MS: u64 = 60_000;
// Looks further apart than this mean the computer slept (looks come every few seconds).
const SLEEP_GAP_MS: u64 = 30_000;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Reason {
    /// The call app released the microphone and the call side is quiet.
    Released,
    /// Both sides have been quiet for a minute.
    Quiet,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Released => "released",
            Reason::Quiet => "quiet",
        }
    }
}

/// One look at a running note.
pub struct Look {
    pub now_ms: u64,
    /// A call app (or a browser on a call page) holds the microphone now.
    pub call_held: bool,
    /// Milliseconds since the call side (the other people) last carried sound.
    pub others_idle_ms: u64,
    /// Milliseconds since the user's microphone last carried sound.
    pub me_idle_ms: u64,
}

#[derive(Default)]
pub struct Ended {
    // Idle times never reach back past this, so a fresh note or a wake from sleep starts with a clean slate.
    floor: Option<u64>,
    last: u64,
    had_call: bool,
    released_since: Option<u64>,
    prompted: Option<Reason>,
}

impl Ended {
    /// Forgets everything; used when a new note starts.
    pub fn reset(&mut self) {
        *self = Ended::default();
    }

    /// Takes a look; returns the reason to ask "Stop note?" the first time the call looks over.
    pub fn update(&mut self, look: &Look) -> Option<Reason> {
        let now = look.now_ms;
        let slept = now < self.last || now - self.last > SLEEP_GAP_MS;
        let floor = match self.floor {
            Some(floor) if !slept => floor,
            _ => {
                self.reset();
                self.floor = Some(now);
                now
            }
        };
        self.last = now;
        let since_floor = now - floor;
        let others = look.others_idle_ms.min(since_floor);
        let me = look.me_idle_ms.min(since_floor);

        if look.call_held {
            self.had_call = true;
            self.released_since = None;
        } else if self.had_call && self.released_since.is_none() {
            self.released_since = Some(now);
        }

        // The call going on again lets the next end ask again.
        let resumed =
            others < RELEASE_MS || (self.prompted == Some(Reason::Released) && look.call_held);
        if resumed {
            self.prompted = None;
        }
        if self.prompted.is_some() {
            return None;
        }

        let released = self
            .released_since
            .is_some_and(|since| now - since >= RELEASE_MS);
        let reason = if released && others >= RELEASE_MS {
            Reason::Released
        } else if others >= BOTH_QUIET_MS && me >= BOTH_QUIET_MS {
            Reason::Quiet
        } else {
            return None;
        };
        self.prompted = Some(reason);
        Some(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(now_s: u64, held: bool, others_s: u64, me_s: u64) -> Look {
        Look {
            now_ms: now_s * 1_000,
            call_held: held,
            others_idle_ms: others_s * 1_000,
            me_idle_ms: me_s * 1_000,
        }
    }

    // Runs one look per 3 seconds from `from` to `to`, with the idle times growing from `idle0`.
    fn run(
        e: &mut Ended,
        from: u64,
        to: u64,
        held: bool,
        idle0: u64,
        me_idle0: u64,
    ) -> Vec<(u64, Reason)> {
        let mut out = Vec::new();
        let mut t = from;
        while t <= to {
            let idle = idle0 + (t - from);
            let me = me_idle0 + (t - from);
            if let Some(r) = e.update(&look(t, held, idle, me)) {
                out.push((t, r));
            }
            t += 3;
        }
        out
    }

    #[test]
    fn a_released_microphone_with_a_quiet_call_asks_once() {
        let mut e = Ended::default();
        // A live call with talk, then the app lets go while the call side goes quiet.
        assert!(run(&mut e, 0, 30, true, 0, 0).is_empty());
        let asked = run(&mut e, 33, 120, false, 6, 6);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].1, Reason::Released);
        assert!(asked[0].0 < 45, "asked after about 5 s, not a minute");
    }

    #[test]
    fn a_short_drop_of_the_microphone_does_not_ask() {
        let mut e = Ended::default();
        run(&mut e, 0, 30, true, 0, 0);
        assert_eq!(e.update(&look(33, false, 10, 10)), None);
        assert_eq!(e.update(&look(36, true, 13, 13)), None);
        assert_eq!(e.update(&look(39, false, 16, 16)), None);
        assert_eq!(e.update(&look(42, true, 19, 19)), None);
    }

    #[test]
    fn a_released_microphone_waits_while_the_call_side_still_talks() {
        let mut e = Ended::default();
        run(&mut e, 0, 30, true, 0, 0);
        // The app lets go but sound keeps arriving on the call side (a recording or a screen share).
        for t in (33..80).step_by(3) {
            assert_eq!(e.update(&look(t, false, 1, 1)), None);
        }
        assert_eq!(e.update(&look(83, false, 6, 6)), Some(Reason::Released));
    }

    #[test]
    fn a_note_with_no_call_app_asks_only_after_a_quiet_minute() {
        let mut e = Ended::default();
        // Never saw a call app: no release signal, even with the call side quiet.
        let asked = run(&mut e, 0, 200, false, 0, 0);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].1, Reason::Quiet);
        assert!((60..=63).contains(&asked[0].0), "{}", asked[0].0);
    }

    #[test]
    fn a_held_microphone_still_asks_when_both_sides_are_quiet_for_a_minute() {
        let mut e = Ended::default();
        let asked = run(&mut e, 0, 100, true, 0, 0);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, Reason::Quiet);
    }

    #[test]
    fn the_users_own_voice_keeps_the_quiet_signal_away() {
        let mut e = Ended::default();
        for t in (0..300).step_by(3) {
            assert_eq!(e.update(&look(t, true, t, 2)), None, "at {t} s");
        }
    }

    #[test]
    fn a_note_started_into_old_silence_gets_a_clean_slate() {
        let mut e = Ended::default();
        // The first look reports an idle time from before the note: it counts from now.
        assert_eq!(e.update(&look(1_000, true, 1_000, 1_000)), None);
        assert_eq!(e.update(&look(1_030, true, 1_030, 1_030)), None);
        assert_eq!(
            e.update(&look(1_060, true, 1_060, 1_060)),
            Some(Reason::Quiet)
        );
    }

    #[test]
    fn it_asks_again_only_after_the_call_resumes() {
        let mut e = Ended::default();
        let first = run(&mut e, 0, 100, true, 0, 0);
        assert_eq!(first.len(), 1);
        // Still quiet, no second prompt.
        assert!(run(&mut e, 103, 300, true, 103, 103).is_empty());
        // The call side talks again, then goes quiet again.
        assert_eq!(e.update(&look(303, true, 0, 5)), None);
        let again = run(&mut e, 306, 420, true, 3, 8);
        assert_eq!(again.len(), 1, "{again:?}");
    }

    #[test]
    fn the_app_taking_the_microphone_back_re_arms_a_release_prompt() {
        let mut e = Ended::default();
        run(&mut e, 0, 30, true, 0, 0);
        assert_eq!(e.update(&look(33, false, 6, 6)), None);
        assert_eq!(e.update(&look(39, false, 12, 12)), Some(Reason::Released));
        assert_eq!(e.update(&look(42, true, 15, 15)), None);
        assert_eq!(
            e.update(&look(45, false, 18, 18)),
            None,
            "release timer restarts"
        );
        assert_eq!(e.update(&look(51, false, 24, 24)), Some(Reason::Released));
    }

    #[test]
    fn waking_from_sleep_starts_over_and_asks_nothing_at_once() {
        let mut e = Ended::default();
        run(&mut e, 0, 30, true, 0, 0);
        // Two hours later the idle times are huge, but the machine was asleep, not the call over.
        let woke = 7_200;
        assert_eq!(e.update(&look(woke, false, woke - 30, woke - 30)), None);
        assert_eq!(e.update(&look(woke + 3, false, woke - 27, woke - 27)), None);
        assert_eq!(e.update(&look(woke + 30, false, woke, woke)), None);
        // A prompt given before the sleep can be given again after it.
        let mut e = Ended::default();
        assert_eq!(run(&mut e, 0, 100, true, 0, 0).len(), 1);
        assert_eq!(e.update(&look(7_200, true, 7_100, 7_100)), None);
        assert_eq!(run(&mut e, 7_203, 7_300, true, 3, 3).len(), 1);
    }

    #[test]
    fn a_new_note_starts_clean() {
        let mut e = Ended::default();
        assert_eq!(run(&mut e, 0, 100, true, 0, 0).len(), 1);
        e.reset();
        assert_eq!(run(&mut e, 103, 200, true, 0, 0).len(), 1);
    }

    #[test]
    fn reasons_have_stable_names_for_the_toast() {
        assert_eq!(Reason::Released.as_str(), "released");
        assert_eq!(Reason::Quiet.as_str(), "quiet");
    }
}
