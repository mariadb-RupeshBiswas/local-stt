//! Pure audio helpers: downmix, resample, level and silence checks.

pub const SILENCE_RMS: f32 = 0.01;

// 30 ms at 16 kHz, the rate every clip is resampled to before the silence check.
const WINDOW: usize = 480;
const WINDOW_MS: u64 = 30;

pub fn to_mono(interleaved: &[f32], channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let n = channels as usize;
    let mut mono = Vec::with_capacity(interleaved.len() / n);
    for frame in interleaved.chunks_exact(n) {
        mono.push(frame.iter().sum::<f32>() / n as f32);
    }
    mono
}

pub fn resample_linear(input: &[f32], from_hz: u32, to_hz: u32) -> Vec<f32> {
    if input.is_empty() || from_hz == 0 || to_hz == 0 || from_hz == to_hz {
        return input.to_vec();
    }
    let out_len = (input.len() as f64 * to_hz as f64 / from_hz as f64).round() as usize;
    resample_part(input, 0, from_hz as f64 / to_hz as f64, 0..out_len)
}

/// Output samples `range` of a longer recording whose input is given from index `base` on, the same values the whole gives.
pub fn resample_part(
    input: &[f32],
    base: usize,
    ratio: f64,
    range: std::ops::Range<usize>,
) -> Vec<f32> {
    let last = input.len() - 1;
    let mut out = Vec::with_capacity(range.len());
    for i in range {
        let pos = i as f64 * ratio;
        let idx = (pos as usize - base).min(last);
        let frac = (pos - (base + idx) as f64) as f32;
        let next = input[(idx + 1).min(last)];
        out.push(input[idx] + (next - input[idx]) * frac);
    }
    out
}

pub fn rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = frame.iter().map(|s| s * s).sum();
    (sum_sq / frame.len() as f32).sqrt()
}

// Share of the energy at the start sound's pitch (Goertzel): near 1 for that tone, rarely above half in speech.
fn start_sound_share(window: &[f32]) -> f32 {
    let turn = 2.0 * (std::f32::consts::TAU * crate::sound::START_HZ / 16_000.0).cos();
    let (mut last, mut before) = (0.0f32, 0.0f32);
    let mut energy = 0.0f32;
    for s in window {
        (last, before) = (s + turn * last - before, last);
        energy += s * s;
    }
    let at_pitch = last * last + before * before - turn * last * before;
    2.0 * at_pitch / (window.len() as f32 * energy)
}

// The microphone hears the start sound from the speakers, and Whisper would write it down as "(beep)".
fn speech_windows(samples: &[f32], threshold: f32) -> usize {
    let windows = samples.chunks(WINDOW);
    let loud: Vec<bool> = windows.clone().map(|w| rms(w) >= threshold).collect();
    let tone: Vec<bool> = windows
        .zip(&loud)
        // A few samples left over at the end have no pitch.
        .map(|(w, loud)| *loud && w.len() == WINDOW && start_sound_share(w) >= 0.6)
        .collect();
    // A window the tone only touches looks like speech, so its neighbours do not count either.
    let near_tone = |i: usize| tone[i.saturating_sub(1)..tone.len().min(i + 2)].contains(&true);
    (0..loud.len())
        .filter(|&i| loud[i] && !near_tone(i))
        .count()
}

// Expects 16 kHz input; any window at or above the threshold counts as speech, except the start sound.
pub fn is_silent(samples: &[f32], threshold: f32) -> bool {
    speech_windows(samples, threshold) == 0
}

/// Milliseconds of 16 kHz audio in windows at or above the speech level; a click is a few, a word is many.
pub fn voiced_ms(samples: &[f32], threshold: f32) -> u64 {
    speech_windows(samples, threshold) as u64 * WINDOW_MS
}

// Four windows: a spoken "yes" or "no" measures 240 to 270 ms; a click is one or two windows.
const MIN_DICTATION_VOICED_MS: u64 = 4 * WINDOW_MS;

/// False for a clip with too little speech-level audio to be a word (a key click, a cough).
pub fn has_enough_voice(samples: &[f32], threshold: f32) -> bool {
    voiced_ms(samples, threshold) >= MIN_DICTATION_VOICED_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_averages_channels() {
        assert_eq!(to_mono(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
    }
    #[test]
    fn mono_passthrough() {
        assert_eq!(to_mono(&[0.1, 0.2], 1), vec![0.1, 0.2]);
    }
    #[test]
    fn resample_48k_to_16k_length() {
        assert_eq!(
            resample_linear(&vec![0.0; 48_000], 48_000, 16_000).len(),
            16_000
        );
    }
    #[test]
    fn resample_same_rate_is_identity() {
        let v = vec![0.1, 0.2, 0.3];
        assert_eq!(resample_linear(&v, 16_000, 16_000), v);
    }
    #[test]
    fn resample_empty() {
        assert!(resample_linear(&[], 44_100, 16_000).is_empty());
    }
    #[test]
    fn rms_of_constant() {
        assert!((rms(&[0.5; 100]) - 0.5).abs() < 1e-6);
    }
    #[test]
    fn rms_empty_is_zero() {
        assert_eq!(rms(&[]), 0.0);
    }
    #[test]
    fn silence_detected() {
        assert!(is_silent(&vec![0.001; 16_000], SILENCE_RMS));
    }
    #[test]
    fn speech_not_silent() {
        let tone: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        assert!(!is_silent(&tone, SILENCE_RMS));
    }

    fn tone(ms: usize) -> Vec<f32> {
        (0..ms * 16)
            .map(|i| (i as f32 * 0.05).sin() * 0.3)
            .collect()
    }

    #[test]
    fn voiced_time_counts_only_loud_windows() {
        // Whole windows of quiet on both sides, so the tone lines up with the window grid.
        let mut clip = vec![0.0; WINDOW * 33];
        clip.extend(tone(300));
        clip.extend(vec![0.0; WINDOW * 33]);
        assert_eq!(voiced_ms(&clip, SILENCE_RMS), 300);
        assert_eq!(voiced_ms(&[], SILENCE_RMS), 0);
        assert_eq!(voiced_ms(&vec![0.001; 16_000], SILENCE_RMS), 0);
    }

    #[test]
    fn a_click_in_silence_is_not_enough_voice() {
        let mut clip = vec![0.0; 16_000];
        // One loud 30 ms window: passes is_silent, fails the voiced-time check.
        clip[8_000..8_480].fill(0.5);
        assert!(!is_silent(&clip, SILENCE_RMS));
        assert!(!has_enough_voice(&clip, SILENCE_RMS));
    }

    #[test]
    fn a_short_spoken_word_is_enough_voice() {
        assert!(has_enough_voice(&tone(600), SILENCE_RMS));
        assert!(has_enough_voice(&tone(270), SILENCE_RMS));
        assert!(has_enough_voice(&tone(240), SILENCE_RMS));
        assert!(has_enough_voice(&tone(120), SILENCE_RMS));
        assert!(!has_enough_voice(&tone(90), SILENCE_RMS));
        assert!(!has_enough_voice(&[], SILENCE_RMS));
    }

    // The start sound as a microphone hears it in a room: the tone, its echo, hiss, and no luck with the window grid.
    fn heard_start_sound(echo_ms: usize, loudness: f32, at: usize) -> Vec<f32> {
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let tone = crate::sound::synth(&crate::sound::Cue::Start, 16_000);
        let mut heard: Vec<f32> = (0..32_000).map(|_| noise() * 0.009).collect();
        let taps = echo_ms * 16;
        for tap in (0..taps).step_by(4) {
            let fade = 0.4 * 10f32.powf(-3.0 * tap as f32 / taps as f32);
            let gain = loudness * if tap == 0 { 1.0 } else { noise() * fade };
            for (i, v) in tone.iter().enumerate() {
                heard[at + tap + i] += v * gain;
            }
        }
        heard
    }

    #[test]
    fn the_start_sound_is_not_speech_in_any_room() {
        let mut loudest = 0;
        for echo_ms in [150, 400, 900] {
            for loudness in [1.0, 0.4, 0.15] {
                for at in [4_800, 5_000, 5_230] {
                    let heard = heard_start_sound(echo_ms, loudness, at);
                    let loud = heard.chunks(WINDOW).filter(|w| rms(w) >= SILENCE_RMS);
                    loudest = loudest.max(loud.count() as u64 * WINDOW_MS);
                    let taken = voiced_ms(&heard, SILENCE_RMS);
                    assert!(
                        taken < MIN_DICTATION_VOICED_MS,
                        "{taken} ms of speech, echo {echo_ms} ms, loudness {loudness}, at {at}"
                    );
                }
            }
        }
        assert!(loudest > 300, "the stand-in is as loud as a word");
    }

    #[test]
    fn a_short_word_after_the_start_sound_is_enough_voice() {
        let mut heard = heard_start_sound(400, 1.0, 5_000);
        heard.truncate(5_000 + 960);
        heard.extend(tone(240));
        assert!(has_enough_voice(&heard, SILENCE_RMS));
        assert!(!is_silent(&heard, SILENCE_RMS));
    }

    #[test]
    fn a_loud_scrap_at_the_end_is_not_taken_for_the_start_sound() {
        let mut word = tone(120);
        word.extend([0.3; 5]);
        assert!(has_enough_voice(&word, SILENCE_RMS));
    }

    #[test]
    fn a_two_window_click_is_still_rejected() {
        let mut clip = vec![0.0; 16_000];
        clip[8_000..8_960].fill(0.5);
        assert!(!has_enough_voice(&clip, SILENCE_RMS));
    }
}
