//! Pure recording state machine: push-to-talk, hands-free, cancel, short taps, max length.

pub const MIN_HOLD_MS: u64 = 300;
pub const MAX_RECORDING_MS: u64 = 5 * 60 * 1000;
/// After a short tap, a second press this soon latches hands-free (Wispr Flow documents half a second).
pub const TAP_WINDOW_MS: u64 = 500;
/// A lost microphone keeps what was said only when this much of it was speech.
pub const MIN_SALVAGE_VOICED_MS: u64 = 1_000;

/// Whether audio captured before the microphone stream died is worth transcribing.
pub fn keep_after_loss(voiced_ms: u64) -> bool {
    voiced_ms >= MIN_SALVAGE_VOICED_MS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Pressed,
    Released,
    /// Released because another key cut into the combo: never opens the double-tap window.
    Interrupted,
    Toggle,
    Cancel,
    Timeout,
    /// The capture stream died while recording.
    MicLost,
    TranscribeDone,
    /// The controller loop woke up; ends an expired double-tap window.
    Tick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    StartRecording,
    /// A push-to-talk hold became hands-free; keep recording.
    HandsFree,
    StopAndTranscribe,
    /// Like a stop, but the audio is kept only when `keep_after_loss` says so.
    SalvageRecording,
    CancelRecording,
    /// A press while the last dictation is still being transcribed: nothing records, and the user is told.
    Busy,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Recording {
        since_ms: u64,
        hands_free: bool,
    },
    /// A short tap ended; the mic stays open until a second press or `until_ms`.
    TapWindow {
        since_ms: u64,
        until_ms: u64,
    },
    Transcribing,
}

pub struct Machine {
    phase: Phase,
    tap_latch: bool,
    // Hands-free came from a double tap, so a further tap of push-to-talk stops it.
    latched: bool,
    // That further tap is down; its release stops the recording.
    stop_armed: bool,
}

impl Default for Machine {
    fn default() -> Self {
        Machine::new()
    }
}

impl Machine {
    pub fn new() -> Machine {
        Machine {
            phase: Phase::Idle,
            tap_latch: false,
            latched: false,
            stop_armed: false,
        }
    }

    /// Turns the double-tap latch on or off; off keeps the plain "short tap cancels" behaviour.
    pub fn set_tap_latch(&mut self, on: bool) {
        self.tap_latch = on;
    }

    /// Neither recording nor waiting for a transcript.
    pub fn is_idle(&self) -> bool {
        matches!(self.phase, Phase::Idle)
    }

    pub fn is_recording(&self) -> bool {
        matches!(
            self.phase,
            Phase::Recording { .. } | Phase::TapWindow { .. }
        )
    }

    pub fn is_hands_free(&self) -> bool {
        matches!(
            self.phase,
            Phase::Recording {
                hands_free: true,
                ..
            }
        )
    }

    pub fn recording_since(&self) -> Option<u64> {
        match self.phase {
            Phase::Recording { since_ms, .. } | Phase::TapWindow { since_ms, .. } => Some(since_ms),
            _ => None,
        }
    }

    pub fn on(&mut self, input: Input, now_ms: u64) -> Action {
        let clean = input != Input::Interrupted;
        let input = if clean { input } else { Input::Released };
        match (self.phase, input) {
            (Phase::Idle, Input::Pressed) => self.start(now_ms, false),
            (Phase::Idle, Input::Toggle) => self.start(now_ms, true),
            (
                Phase::Recording {
                    since_ms,
                    hands_free: false,
                },
                Input::Toggle,
            ) => {
                self.phase = Phase::Recording {
                    since_ms,
                    hands_free: true,
                };
                Action::HandsFree
            }
            (
                Phase::Recording {
                    since_ms,
                    hands_free: false,
                },
                Input::Released,
            ) => {
                let held_ms = now_ms.saturating_sub(since_ms);
                if self.tap_latch && clean && held_ms < MIN_HOLD_MS {
                    self.phase = Phase::TapWindow {
                        since_ms,
                        until_ms: now_ms + TAP_WINDOW_MS,
                    };
                    return Action::None;
                }
                self.finish(held_ms)
            }
            (
                Phase::Recording {
                    since_ms,
                    hands_free: true,
                },
                Input::Toggle,
            ) => self.finish(now_ms.saturating_sub(since_ms)),
            (
                Phase::Recording {
                    hands_free: true, ..
                },
                Input::Pressed,
            ) if self.latched => {
                self.stop_armed = true;
                Action::None
            }
            (
                Phase::Recording {
                    since_ms,
                    hands_free: true,
                },
                Input::Released,
            ) if self.stop_armed => self.finish(now_ms.saturating_sub(since_ms)),
            (Phase::TapWindow { since_ms, until_ms }, Input::Pressed | Input::Toggle) => {
                if now_ms < until_ms {
                    self.phase = Phase::Recording {
                        since_ms,
                        hands_free: true,
                    };
                    self.latched = true;
                    return Action::HandsFree;
                }
                // A late press that beat the tick: end the old recording, the press is not a start.
                self.phase = Phase::Idle;
                Action::CancelRecording
            }
            (Phase::TapWindow { until_ms, .. }, Input::Tick) if now_ms >= until_ms => {
                self.phase = Phase::Idle;
                Action::CancelRecording
            }
            (Phase::TapWindow { .. }, Input::Cancel | Input::MicLost) => {
                self.phase = Phase::Idle;
                Action::CancelRecording
            }
            (Phase::Recording { .. }, Input::Timeout) => {
                self.phase = Phase::Transcribing;
                Action::StopAndTranscribe
            }
            (Phase::Recording { .. }, Input::MicLost) => {
                self.phase = Phase::Transcribing;
                Action::SalvageRecording
            }
            (Phase::Recording { .. }, Input::Cancel) => {
                self.phase = Phase::Idle;
                Action::CancelRecording
            }
            (Phase::Transcribing, Input::Pressed | Input::Toggle) => Action::Busy,
            (Phase::Transcribing, Input::TranscribeDone) => {
                self.phase = Phase::Idle;
                Action::Idle
            }
            _ => Action::None,
        }
    }

    fn start(&mut self, now_ms: u64, hands_free: bool) -> Action {
        self.latched = false;
        self.stop_armed = false;
        self.phase = Phase::Recording {
            since_ms: now_ms,
            hands_free,
        };
        Action::StartRecording
    }

    fn finish(&mut self, held_ms: u64) -> Action {
        if held_ms < MIN_HOLD_MS {
            self.phase = Phase::Idle;
            return Action::CancelRecording;
        }
        self.phase = Phase::Transcribing;
        Action::StopAndTranscribe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_flow() {
        let mut s = Machine::new();
        assert_eq!(s.on(Input::Pressed, 0), Action::StartRecording);
        assert_eq!(s.on(Input::Released, 2_000), Action::StopAndTranscribe);
        assert_eq!(s.on(Input::TranscribeDone, 2_600), Action::Idle);
    }

    #[test]
    fn idle_only_before_a_press_and_after_the_transcript() {
        let mut s = Machine::new();
        assert!(s.is_idle());
        s.on(Input::Pressed, 0);
        assert!(!s.is_idle());
        s.on(Input::Released, 1_000);
        assert!(!s.is_idle(), "still transcribing");
        s.on(Input::TranscribeDone, 1_500);
        assert!(s.is_idle());
    }

    #[test]
    fn short_tap_ignored() {
        let mut s = Machine::new();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Released, 200), Action::CancelRecording);
        assert_eq!(s.on(Input::Pressed, 500), Action::StartRecording);
    }

    #[test]
    fn press_during_transcribing_records_nothing_and_says_so() {
        let mut s = Machine::new();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 1_000);
        assert_eq!(s.on(Input::Pressed, 1_100), Action::Busy);
        assert_eq!(s.on(Input::Toggle, 1_150), Action::Busy);
        assert_eq!(s.on(Input::Released, 1_200), Action::None);
        assert_eq!(s.on(Input::TranscribeDone, 1_500), Action::Idle);
    }

    #[test]
    fn hands_free_flow() {
        let mut s = Machine::new();
        assert_eq!(s.on(Input::Toggle, 0), Action::StartRecording);
        assert_eq!(s.on(Input::Released, 100), Action::None);
        assert_eq!(s.on(Input::Pressed, 2_900), Action::None);
        assert_eq!(s.on(Input::Toggle, 3_000), Action::StopAndTranscribe);
    }

    #[test]
    fn hold_grows_into_hands_free_and_keeps_recording() {
        let mut s = Machine::new();
        assert_eq!(s.on(Input::Pressed, 0), Action::StartRecording);
        // Space joins Fn+Shift: the hotkey layer sends Toggle before Released.
        assert_eq!(s.on(Input::Toggle, 150), Action::HandsFree);
        assert_eq!(s.on(Input::Released, 150), Action::None);
        assert!(s.is_recording());
        assert_eq!(s.on(Input::Pressed, 4_000), Action::None);
        assert_eq!(s.on(Input::Toggle, 4_050), Action::StopAndTranscribe);
    }

    #[test]
    fn quick_double_toggle_is_a_tap() {
        let mut s = Machine::new();
        s.on(Input::Toggle, 0);
        assert_eq!(s.on(Input::Toggle, 120), Action::CancelRecording);
    }

    #[test]
    fn cancel_while_recording() {
        let mut s = Machine::new();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Cancel, 500), Action::CancelRecording);
        assert!(!s.is_recording());
        s.on(Input::Toggle, 600);
        assert_eq!(s.on(Input::Cancel, 900), Action::CancelRecording);
    }

    #[test]
    fn cancel_when_idle_does_nothing() {
        let mut s = Machine::new();
        assert_eq!(s.on(Input::Cancel, 0), Action::None);
    }

    #[test]
    fn mic_lost_while_recording_salvages_then_finishes() {
        let mut s = Machine::new();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::MicLost, 4_000), Action::SalvageRecording);
        assert!(!s.is_recording());
        // The held shortcut still releases later; nothing starts or stops again.
        assert_eq!(s.on(Input::Released, 4_500), Action::None);
        assert_eq!(s.on(Input::TranscribeDone, 5_000), Action::Idle);
    }

    #[test]
    fn mic_lost_in_hands_free_salvages_too() {
        let mut s = Machine::new();
        s.on(Input::Toggle, 0);
        assert_eq!(s.on(Input::MicLost, 2_000), Action::SalvageRecording);
    }

    #[test]
    fn mic_lost_when_not_recording_does_nothing() {
        let mut s = Machine::new();
        assert_eq!(s.on(Input::MicLost, 0), Action::None);
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 1_000);
        assert_eq!(s.on(Input::MicLost, 1_100), Action::None);
    }

    #[test]
    fn salvage_needs_about_a_second_of_speech() {
        assert!(!keep_after_loss(0));
        assert!(!keep_after_loss(990));
        assert!(keep_after_loss(1_000));
        assert!(keep_after_loss(12_000));
    }

    #[test]
    fn timeout_stops_long_recording() {
        let mut s = Machine::new();
        s.on(Input::Toggle, 0);
        assert_eq!(
            s.on(Input::Timeout, MAX_RECORDING_MS),
            Action::StopAndTranscribe
        );
    }

    fn latched() -> Machine {
        let mut s = Machine::new();
        s.set_tap_latch(true);
        s
    }

    #[test]
    fn double_tap_latches_hands_free_and_keeps_recording() {
        let mut s = latched();
        assert_eq!(s.on(Input::Pressed, 0), Action::StartRecording);
        assert_eq!(s.on(Input::Released, 120), Action::None);
        assert!(s.is_recording());
        assert_eq!(s.recording_since(), Some(0));
        assert_eq!(s.on(Input::Pressed, 400), Action::HandsFree);
        assert!(s.is_hands_free());
        // The second hold is released; hands-free keeps listening.
        assert_eq!(s.on(Input::Released, 500), Action::None);
        assert!(s.is_hands_free());
        assert_eq!(s.on(Input::Tick, 5_000), Action::None);
        assert_eq!(s.on(Input::Toggle, 6_000), Action::StopAndTranscribe);
    }

    #[test]
    fn a_press_cut_short_by_another_key_never_opens_the_tap_window() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Interrupted, 120), Action::CancelRecording);
        assert_eq!(s.on(Input::Pressed, 400), Action::StartRecording);
        assert!(!s.is_hands_free());
    }

    #[test]
    fn a_tap_after_a_double_tap_latch_stops_and_transcribes() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 120);
        s.on(Input::Pressed, 400);
        assert_eq!(s.on(Input::Released, 500), Action::None);
        assert_eq!(s.on(Input::Pressed, 4_000), Action::None);
        assert!(s.is_hands_free());
        assert_eq!(s.on(Input::Released, 4_100), Action::StopAndTranscribe);
        // The next recording starts unlatched: a plain hold works as before.
        s.on(Input::TranscribeDone, 5_000);
        s.on(Input::Pressed, 6_000);
        assert_eq!(s.on(Input::Released, 8_000), Action::StopAndTranscribe);
    }

    #[test]
    fn push_to_talk_press_does_not_stop_hands_free_from_the_chord() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Toggle, 1_000), Action::HandsFree);
        assert_eq!(s.on(Input::Released, 1_200), Action::None);
        assert_eq!(s.on(Input::Pressed, 3_000), Action::None);
        assert_eq!(s.on(Input::Released, 3_100), Action::None);
        assert!(s.is_hands_free());
    }

    #[test]
    fn slow_second_tap_ends_the_first_recording() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 120);
        assert_eq!(s.on(Input::Tick, 619), Action::None);
        assert_eq!(s.on(Input::Tick, 620), Action::CancelRecording);
        assert!(!s.is_recording());
        assert_eq!(s.on(Input::Pressed, 900), Action::StartRecording);
    }

    #[test]
    fn late_press_before_the_tick_does_not_latch() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 120);
        assert_eq!(s.on(Input::Pressed, 620), Action::CancelRecording);
        assert!(!s.is_recording());
    }

    #[test]
    fn escape_and_mic_loss_end_the_tap_window() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 100);
        assert_eq!(s.on(Input::Cancel, 200), Action::CancelRecording);
        assert!(!s.is_recording());
        s.on(Input::Pressed, 300);
        s.on(Input::Released, 400);
        assert_eq!(s.on(Input::MicLost, 450), Action::CancelRecording);
        assert!(!s.is_recording());
    }

    #[test]
    fn hands_free_chord_in_the_window_latches_too() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 100);
        assert_eq!(s.on(Input::Toggle, 300), Action::HandsFree);
        assert!(s.is_hands_free());
    }

    #[test]
    fn latch_off_keeps_short_taps_cancelling() {
        let mut s = Machine::new();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Released, 120), Action::CancelRecording);
        s.set_tap_latch(true);
        s.set_tap_latch(false);
        s.on(Input::Pressed, 500);
        assert_eq!(s.on(Input::Released, 600), Action::CancelRecording);
    }

    #[test]
    fn a_normal_hold_is_not_a_tap_with_the_latch_on() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Released, 2_000), Action::StopAndTranscribe);
    }

    #[test]
    fn tick_outside_a_tap_window_does_nothing() {
        let mut s = latched();
        assert_eq!(s.on(Input::Tick, 0), Action::None);
        s.on(Input::Pressed, 0);
        assert_eq!(s.on(Input::Tick, 10_000), Action::None);
        assert!(s.is_recording());
    }

    #[test]
    fn a_tap_window_does_not_use_the_recording_timeout() {
        let mut s = latched();
        s.on(Input::Pressed, 0);
        s.on(Input::Released, 100);
        assert_eq!(s.on(Input::Timeout, MAX_RECORDING_MS), Action::None);
    }
}
