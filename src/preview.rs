//! Whether live text is worth running: a preview slower than its cadence makes the pasted text wait.

/// Whisper works in 30 s windows, so a pass is costed per window to compare short and long audio.
const WINDOW_MS: u64 = 30_000;

// ponytail: one fixed limit for every model; per-model limits if a user's logs show flapping.
/// A release can wait up to one pass for a running preview; past this the wait is worse than no live text.
pub const MAX_PASS_MS: u64 = 3_000;

/// The cost of one 30 s window, from a pass that took `took_ms` over `audio_ms` of audio.
pub fn per_window_ms(took_ms: u64, audio_ms: u64) -> u64 {
    let windows = audio_ms.div_ceil(WINDOW_MS).max(1);
    (took_ms / windows).max(1)
}

/// Live text pauses after two slow passes in a row; a GPU also forgives a cold first pass after a load.
pub fn worth_running(last_ms: Option<u64>, prev_ms: Option<u64>, on_gpu: bool) -> bool {
    match (last_ms, prev_ms) {
        (None, _) => on_gpu,
        (Some(last), None) => last <= MAX_PASS_MS || on_gpu,
        (Some(last), Some(prev)) => last <= MAX_PASS_MS || prev <= MAX_PASS_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOW: u64 = MAX_PASS_MS + 1;

    #[test]
    fn a_gpu_runs_previews_before_any_pass_and_a_cpu_waits_for_one() {
        assert!(worth_running(None, None, true));
        assert!(!worth_running(None, None, false));
    }

    #[test]
    fn one_slow_pass_pauses_a_cpu_but_a_gpu_needs_two_in_a_row() {
        assert!(worth_running(Some(160), None, false));
        assert!(!worth_running(Some(SLOW), None, false));
        assert!(worth_running(Some(SLOW), None, true));
        assert!(worth_running(Some(SLOW), Some(900), true));
        assert!(!worth_running(Some(SLOW), Some(SLOW), true));
        assert!(worth_running(Some(MAX_PASS_MS), Some(SLOW), false));
    }

    #[test]
    fn the_windows_runner_keeps_live_text_with_base_and_pauses_with_small() {
        let base = per_window_ms(1_033, 11_000);
        let small = per_window_ms(4_003, 11_000);
        assert!(worth_running(Some(base), Some(base), false));
        assert!(!worth_running(Some(small), Some(small), false));
    }

    #[test]
    fn long_audio_is_costed_per_window() {
        assert_eq!(per_window_ms(3_000, 90_000), 1_000);
        assert_eq!(per_window_ms(1_000, 11_000), 1_000);
        assert_eq!(per_window_ms(0, 0), 1);
        assert_eq!(per_window_ms(2_000, 30_001), 1_000);
    }
}
