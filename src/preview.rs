//! Whether live text is worth running: a preview slower than its cadence makes the pasted text wait.

/// Whisper works in 30 s windows, so a pass is costed per window to compare short and long audio.
const WINDOW_MS: u64 = 30_000;

// ponytail: fixed 2x the 800 ms preview cadence; make it per-model if Medium on a fast CPU flaps.
/// Slower than this, a preview is nearly always running at release and the final pass waits for it.
pub const MAX_PASS_MS: u64 = 1_600;

/// The cost of one 30 s window, from a pass that took `took_ms` over `audio_ms` of audio.
pub fn per_window_ms(took_ms: u64, audio_ms: u64) -> u64 {
    let windows = audio_ms.div_ceil(WINDOW_MS).max(1);
    (took_ms / windows).max(1)
}

/// Live text runs when the last pass was quick, or, before any pass, when speech runs on a GPU.
pub fn worth_running(last_window_ms: Option<u64>, on_gpu: bool) -> bool {
    match last_window_ms {
        Some(ms) => ms <= MAX_PASS_MS,
        None => on_gpu,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpu_runs_previews_before_any_pass_and_a_cpu_waits_for_one() {
        assert!(worth_running(None, true));
        assert!(!worth_running(None, false));
    }

    #[test]
    fn a_measured_pass_decides_whatever_the_device() {
        assert!(worth_running(Some(160), false));
        assert!(worth_running(Some(MAX_PASS_MS), false));
        assert!(!worth_running(Some(MAX_PASS_MS + 1), true));
        // the Windows runner: Small took 72 s on 11 s of speech
        assert!(!worth_running(Some(per_window_ms(72_047, 11_000)), false));
    }

    #[test]
    fn long_audio_is_costed_per_window() {
        assert_eq!(per_window_ms(3_000, 90_000), 1_000);
        assert_eq!(per_window_ms(1_000, 11_000), 1_000);
        assert_eq!(per_window_ms(0, 0), 1);
        assert_eq!(per_window_ms(2_000, 30_001), 1_000);
    }
}
