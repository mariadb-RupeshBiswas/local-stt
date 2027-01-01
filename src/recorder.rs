//! Microphone or system-audio capture on a dedicated thread.

use crate::audio::{resample_linear, resample_part, to_mono};
use crate::engine::{piece_len, WINDOW};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, InterfaceType, SampleFormat, SizedSample, I24, U24};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

const TARGET_HZ: u32 = 16_000;
// Level callbacks fire roughly every 33 ms of captured audio.
const LEVELS_PER_SEC: u32 = 30;
// Raw mic RMS is small; the gain makes normal speech fill most of the meter.
const LEVEL_GAIN: f32 = 4.0;

pub struct Recording {
    pub samples_16k: Vec<f32>,
    pub duration_ms: u64,
}

type Shared = Arc<Mutex<Vec<f32>>>;
// Channels, sample rate, the output device a system tap was built on (macOS only), and how long opening took.
type Ready = Result<(u16, u32, Option<String>, OpenSteps), String>;
/// Milliseconds to find the device, prepare it and start it.
pub type OpenSteps = [u128; 3];

const HEADSET_OUTPUT: &str = "The sound output has a microphone of its own (a headset or USB device), so the call cannot be captured. Switch the output to speakers to record the other side.";

/// What to record: a microphone (None is the system default), or what the computer plays.
#[derive(Clone)]
pub enum Source {
    Mic(Option<String>),
    /// The default output device opened for input: cpal makes that a system-audio tap on macOS 14.6+
    /// and WASAPI loopback on Windows.
    System,
}

pub struct Recorder {
    stop_tx: Sender<()>,
    thread: JoinHandle<()>,
    samples: Shared,
    // Set when the device changed under the stream (Bluetooth headphones switching to call mode) and it must be rebuilt.
    invalid: Arc<AtomicBool>,
    channels: u16,
    rate: u32,
    // The default output the system tap listens to; None for a microphone or when it cannot be read.
    output_id: Option<String>,
    /// Tells this run's recordings apart.
    pub id: u64,
    pub open_steps: OpenSteps,
    // 16 kHz samples next_piece has returned so far.
    handed_out: usize,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A stretch of the recording in progress that nothing said later can change.
pub struct Piece {
    /// 16 kHz samples before it.
    pub from: usize,
    pub pcm: Vec<f32>,
}

impl Recorder {
    pub fn list_inputs() -> Vec<String> {
        let Ok(devices) = cpal::default_host().input_devices() else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for device in devices {
            if let Ok(desc) = device.description() {
                names.push(desc.name().to_string());
            }
        }
        names
    }

    pub fn start(
        device: Option<&str>,
        on_level: Box<dyn Fn(f32) + Send + 'static>,
    ) -> Result<Recorder, String> {
        Self::start_from(Source::Mic(device.map(str::to_string)), on_level)
    }

    pub fn start_from(
        source: Source,
        on_level: Box<dyn Fn(f32) + Send + 'static>,
    ) -> Result<Recorder, String> {
        let samples: Shared = Arc::new(Mutex::new(Vec::new()));
        let invalid = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = channel::<Ready>();
        let (stop_tx, stop_rx) = channel::<()>();
        let shared = samples.clone();
        let flag = invalid.clone();
        let thread = std::thread::Builder::new()
            .name("local-stt-capture".into())
            .spawn(move || capture_thread(source, shared, flag, on_level, ready_tx, stop_rx))
            .map_err(|e| format!("Could not start audio thread: {e}"))?;
        // Blocks through the first-run permission prompt, which can take a while.
        let (channels, rate, output_id, open_steps) = match ready_rx.recv() {
            Ok(Ok(opened)) => opened,
            Ok(Err(msg)) => {
                let _ = thread.join();
                return Err(msg);
            }
            Err(_) => return Err("Audio thread stopped unexpectedly".into()),
        };
        Ok(Recorder {
            stop_tx,
            thread,
            samples,
            invalid,
            channels,
            rate,
            output_id,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            open_steps,
            handed_out: 0,
        })
    }

    /// `start`, then the start sound: people speak as soon as they hear it, so the microphone must listen by then.
    pub fn start_with_sound(
        device: Option<&str>,
        sounds: bool,
        on_level: Box<dyn Fn(f32) + Send + 'static>,
    ) -> Result<Recorder, String> {
        let sound = || {
            if sounds {
                crate::sound::play(crate::sound::Cue::Start);
            }
        };
        open_then(|| Self::start(device, on_level), sound)
    }

    /// True once the stream stopped for good and only a new Recorder records again.
    pub fn invalidated(&self) -> bool {
        self.invalid.load(Ordering::Relaxed)
    }

    /// True when the default output moved off the device the system tap was built on; the tap never follows it.
    pub fn output_moved(&self) -> bool {
        self.output_id.is_some()
            && output_changed(self.output_id.as_deref(), default_output_id().as_deref())
    }

    pub fn stop(self) -> Recording {
        let (channels, rate) = (self.channels, self.rate);
        let interleaved = self.end();
        finish(interleaved, channels, rate)
    }

    /// The last `secs` seconds as 16 kHz mono, copied without stopping the capture.
    pub fn snapshot_tail(&self, secs: u32) -> Vec<f32> {
        let copied: Vec<f32> = {
            let guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
            tail(&guard, self.channels, self.rate, secs).to_vec()
        };
        finish(copied, self.channels, self.rate).samples_16k
    }

    /// The next finished piece, cut where the engine cuts a long clip; None until more than one window waits.
    pub fn next_piece(&mut self) -> Option<Piece> {
        let from = self.handed_out;
        let ratio = self.rate as f64 / TARGET_HZ as f64;
        let first = (from as f64 * ratio) as usize;
        // The last output sample reads two input frames; the engine cuts only past one full window.
        let end = ((from + WINDOW) as f64 * ratio) as usize + 2;
        let channels = self.channels.max(1) as usize;
        let copied: Vec<f32> = {
            let guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(first * channels..end * channels)?.to_vec()
        };
        let mono = to_mono(&copied, self.channels);
        let mut pcm = resample_part(&mono, first, ratio, from..from + WINDOW + 1);
        pcm.truncate(piece_len(&pcm));
        self.handed_out += pcm.len();
        Some(Piece { from, pcm })
    }

    /// Everything captured since the last drain, as 16 kHz mono, while capture keeps running.
    /// ponytail: each piece is resampled on its own, which drifts well under a second an hour; carry the remainder if that matters.
    pub fn drain(&self) -> Vec<f32> {
        let channels = self.channels.max(1) as usize;
        let taken: Vec<f32> = {
            let mut guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
            let whole = guard.len() / channels * channels;
            guard.drain(..whole).collect()
        };
        finish(taken, self.channels, self.rate).samples_16k
    }

    pub fn cancel(self) {
        drop(self.end());
    }

    // Joining first guarantees the stream is dropped, so no callback touches the buffer after.
    fn end(self) -> Vec<f32> {
        let _ = self.stop_tx.send(());
        let _ = self.thread.join();
        let mut guard = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }
}

// Whole frames only, so channels never shift when the tail is downmixed.
fn tail(buf: &[f32], channels: u16, rate: u32, secs: u32) -> &[f32] {
    let channels = channels.max(1) as usize;
    let want = rate as usize * secs as usize * channels;
    let mut start = buf.len().saturating_sub(want);
    start -= start % channels;
    &buf[start..]
}

fn finish(interleaved: Vec<f32>, channels: u16, rate: u32) -> Recording {
    let mono = to_mono(&interleaved, channels);
    let duration_ms = mono.len() as u64 * 1000 / rate.max(1) as u64;
    let samples_16k = resample_linear(&mono, rate, TARGET_HZ);
    Recording {
        samples_16k,
        duration_ms,
    }
}

fn open_then<T>(
    open: impl FnOnce() -> Result<T, String>,
    sound: impl FnOnce(),
) -> Result<T, String> {
    let opened = open()?;
    sound();
    Ok(opened)
}

fn capture_thread(
    source: Source,
    samples: Shared,
    invalid: Arc<AtomicBool>,
    on_level: Box<dyn Fn(f32) + Send + 'static>,
    ready: Sender<Ready>,
    stop: Receiver<()>,
) {
    let opened = open(&source, samples, invalid, on_level);
    let (stream, channels, rate, output_id, steps) = match opened {
        Ok(opened) => opened,
        Err(msg) => {
            let _ = ready.send(Err(msg));
            return;
        }
    };
    let _ = ready.send(Ok((channels, rate, output_id, steps)));
    // Returns on stop, cancel, or when the Recorder is dropped without either.
    let _ = stop.recv();
    drop(stream);
}

fn open(
    source: &Source,
    samples: Shared,
    invalid: Arc<AtomicBool>,
    on_level: Box<dyn Fn(f32) + Send + 'static>,
) -> Result<(cpal::Stream, u16, u32, Option<String>, OpenSteps), String> {
    let began = Instant::now();
    let host = cpal::default_host();
    let system = matches!(source, Source::System);
    let describe = |e: cpal::Error| describe(e, system);
    let mut output_id = None;
    let (device, supported) = match source {
        Source::Mic(name) => {
            let device = pick_input(&host, name.as_deref(), builtin_wanted(name.is_some()))?;
            let supported = device.default_input_config().map_err(describe)?;
            (device, supported)
        }
        Source::System => {
            let device = host
                .default_output_device()
                .ok_or_else(|| "No system audio device found".to_string())?;
            let macos = cfg!(target_os = "macos");
            tap_check(macos && device.supports_input())?;
            if macos {
                output_id = device_key(&device);
            }
            let supported = device.default_output_config().map_err(describe)?;
            (device, supported)
        }
    };
    let found = began.elapsed().as_millis();
    let config = supported.config();
    let format = supported.sample_format();
    let stream = match format {
        SampleFormat::I8 => build::<i8>(&device, config, samples, invalid, on_level),
        SampleFormat::I16 => build::<i16>(&device, config, samples, invalid, on_level),
        SampleFormat::I24 => build::<I24>(&device, config, samples, invalid, on_level),
        SampleFormat::I32 => build::<i32>(&device, config, samples, invalid, on_level),
        SampleFormat::I64 => build::<i64>(&device, config, samples, invalid, on_level),
        SampleFormat::U8 => build::<u8>(&device, config, samples, invalid, on_level),
        SampleFormat::U16 => build::<u16>(&device, config, samples, invalid, on_level),
        SampleFormat::U24 => build::<U24>(&device, config, samples, invalid, on_level),
        SampleFormat::U32 => build::<u32>(&device, config, samples, invalid, on_level),
        SampleFormat::U64 => build::<u64>(&device, config, samples, invalid, on_level),
        SampleFormat::F32 => build::<f32>(&device, config, samples, invalid, on_level),
        SampleFormat::F64 => build::<f64>(&device, config, samples, invalid, on_level),
        other => return Err(format!("Unsupported audio sample format: {other}")),
    }
    .map_err(describe)?;
    let prepared = began.elapsed().as_millis();
    stream.play().map_err(describe)?;
    let started = began.elapsed().as_millis();
    Ok((
        stream,
        supported.channels(),
        supported.sample_rate(),
        output_id,
        [found, prepared - found, started - prepared],
    ))
}

// cpal taps an output device only when it has no inputs; otherwise it records that device's own microphone.
fn tap_check(output_has_inputs: bool) -> Result<(), String> {
    if output_has_inputs {
        return Err(HEADSET_OUTPUT.into());
    }
    Ok(())
}

// Kept in memory only: ids and names never reach the log.
fn device_key(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

fn default_output_id() -> Option<String> {
    device_key(&cpal::default_host().default_output_device()?)
}

// An id that cannot be read on either side is no change; a vanished device raises its own stream error.
fn output_changed(opened: Option<&str>, now: Option<&str>) -> bool {
    matches!((opened, now), (Some(a), Some(b)) if a != b)
}

// Only the system default can be swapped; a microphone the user named is always the one used.
fn builtin_wanted(named: bool) -> bool {
    let setting = crate::config::peek(&crate::paths::config_path(), "builtin_microphone");
    !named && setting.and_then(|v| v.as_bool()).unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Link {
    BuiltIn,
    Bluetooth,
    Other,
}

// Windows reports the connection; macOS names it only in the device id ("BuiltInMicrophoneDevice").
fn link_of(interface: InterfaceType, id: &str) -> Link {
    match interface {
        InterfaceType::BuiltIn => Link::BuiltIn,
        InterfaceType::Bluetooth => Link::Bluetooth,
        _ if id.to_lowercase().contains("builtin") => Link::BuiltIn,
        _ => Link::Other,
    }
}

// The default input when it is built in, else the first built-in one; None leaves the default alone.
fn builtin_index(inputs: &[(Link, bool)]) -> Option<usize> {
    let builtin = |(link, _): &(Link, bool)| *link == Link::BuiltIn;
    let default = inputs.iter().position(|i| builtin(i) && i.1);
    default.or_else(|| inputs.iter().position(builtin))
}

fn builtin_input(host: &cpal::Host) -> Option<cpal::Device> {
    let default_id = host.default_input_device().and_then(|d| device_key(&d));
    let mut devices = Vec::new();
    let mut inputs = Vec::new();
    for device in host.input_devices().ok()? {
        let interface = device
            .description()
            .map_or(InterfaceType::Unknown, |d| d.interface_type());
        let id = device_key(&device);
        let is_default = id.is_some() && id == default_id;
        inputs.push((link_of(interface, id.as_deref().unwrap_or("")), is_default));
        devices.push(device);
    }
    let found = builtin_index(&inputs)?;
    Some(devices.swap_remove(found))
}

// An unknown or unplugged device name falls back to the system default.
// A chosen microphone that is gone is an error, never a silent switch to another mic.
fn pick_input(
    host: &cpal::Host,
    name: Option<&str>,
    prefer_builtin: bool,
) -> Result<cpal::Device, String> {
    let Some(wanted) = name else {
        let builtin = if prefer_builtin {
            builtin_input(host)
        } else {
            None
        };
        return builtin
            .or_else(|| host.default_input_device())
            .ok_or_else(|| "No microphone found".to_string());
    };
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            if device.description().is_ok_and(|d| d.name() == wanted) {
                return Ok(device);
            }
        }
    }
    Err(not_connected(wanted))
}

pub(crate) fn not_connected(name: &str) -> String {
    format!("{name} is not connected. Pick another microphone in Settings.")
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    samples: Shared,
    invalid: Arc<AtomicBool>,
    on_level: Box<dyn Fn(f32) + Send + 'static>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let frames_per_level = (config.sample_rate / LEVELS_PER_SEC).max(1) as usize;
    let mut sum_sq = 0.0f32;
    let mut frames = 0usize;
    let on_data = move |data: &[T], _: &cpal::InputCallbackInfo| {
        {
            let mut buf = samples.lock().unwrap_or_else(|e| e.into_inner());
            buf.extend(data.iter().map(|s| s.to_sample::<f32>()));
        }
        // Level is metered on the mono mix, outside the lock so the callback never blocks on it.
        for frame in data.chunks(channels) {
            let mut mono = 0.0f32;
            for s in frame {
                mono += s.to_sample::<f32>();
            }
            mono /= frame.len() as f32;
            sum_sq += mono * mono;
            frames += 1;
            if frames >= frames_per_level {
                let level = (sum_sq / frames as f32).sqrt() * LEVEL_GAIN;
                on_level(level.min(1.0));
                sum_sq = 0.0;
                frames = 0;
            }
        }
    };
    let on_error = move |err: cpal::Error| {
        if ends_stream(err.kind()) {
            invalid.store(true, Ordering::Relaxed);
            eprintln!("local-stt: audio stream ended: {err}");
        } else if !is_transient(err.kind()) {
            eprintln!("local-stt: microphone stream error: {err}");
        }
    };
    device.build_input_stream(config, on_data, on_error, None)
}

// The stream is gone for good (headset profile switch, unplugged device); only a new Recorder records again.
fn ends_stream(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::StreamInvalidated | ErrorKind::DeviceNotAvailable
    )
}

fn is_transient(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
    )
}

fn describe(err: cpal::Error, system: bool) -> String {
    let what = if system { "System audio" } else { "Microphone" };
    match err.kind() {
        ErrorKind::PermissionDenied if system => {
            "System audio recording is not allowed. Allow it in system privacy settings.".into()
        }
        ErrorKind::PermissionDenied => {
            "Microphone access denied. Allow it in system privacy settings.".into()
        }
        ErrorKind::DeviceNotAvailable => format!("{what} not available"),
        ErrorKind::DeviceBusy => format!("{what} is busy in another app"),
        _ => format!("{what} error: {err}"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn lost_device_ends_the_stream_but_a_glitch_does_not() {
        assert!(ends_stream(ErrorKind::StreamInvalidated));
        assert!(ends_stream(ErrorKind::DeviceNotAvailable));
        assert!(!ends_stream(ErrorKind::Xrun));
        assert!(!ends_stream(ErrorKind::DeviceChanged));
        assert!(is_transient(ErrorKind::Xrun));
        assert!(!is_transient(ErrorKind::StreamInvalidated));
    }

    #[test]
    fn the_start_sound_waits_until_the_microphone_listens() {
        let steps = std::cell::RefCell::new(Vec::new());
        let open = || {
            steps.borrow_mut().push("listens");
            Ok(7)
        };
        assert_eq!(open_then(open, || steps.borrow_mut().push("sound")), Ok(7));
        assert_eq!(*steps.borrow(), ["listens", "sound"]);
    }

    #[test]
    fn a_microphone_that_cannot_open_plays_no_start_sound() {
        let mut played = false;
        let opened: Result<(), String> = open_then(|| Err("denied".into()), || played = true);
        assert_eq!(opened, Err("denied".into()));
        assert!(!played);
    }

    #[test]
    fn the_default_output_moving_is_seen_only_between_two_known_ids() {
        assert!(output_changed(Some("a"), Some("b")));
        assert!(!output_changed(Some("a"), Some("a")));
        assert!(!output_changed(None, Some("b")));
        assert!(!output_changed(Some("a"), None));
        assert!(!output_changed(None, None));
    }

    #[test]
    fn an_output_with_its_own_microphone_is_refused_with_a_next_step() {
        let err = tap_check(true).unwrap_err();
        assert!(err.ends_with('.') && err.contains("speakers"), "{err}");
        assert!(tap_check(false).is_ok());
    }

    #[test]
    fn finish_mono_one_second() {
        let rec = finish(vec![0.0; 48_000], 1, 48_000);
        assert_eq!(rec.duration_ms, 1000);
        assert_eq!(rec.samples_16k.len(), 16_000);
    }

    #[test]
    fn finish_stereo_downmixes() {
        let rec = finish(vec![0.5; 96_000], 2, 48_000);
        assert_eq!(rec.duration_ms, 1000);
        assert_eq!(rec.samples_16k.len(), 16_000);
        assert!((rec.samples_16k[100] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn tail_keeps_whole_frames_of_the_last_seconds() {
        let buf: Vec<f32> = (0..10).map(|i| i as f32).collect();
        assert_eq!(tail(&buf, 2, 2, 1), &[6.0, 7.0, 8.0, 9.0]);
        assert_eq!(tail(&buf, 1, 100, 1), &buf[..]);
        assert_eq!(tail(&buf[..9], 2, 2, 1), &[4.0, 5.0, 6.0, 7.0, 8.0]);
        assert!(tail(&[], 2, 48_000, 18).is_empty());
    }

    pub(crate) fn denied_error() -> String {
        describe(cpal::Error::new(ErrorKind::PermissionDenied), false)
    }

    // A recorder with a full buffer and no device behind it.
    pub(crate) fn recorded(samples: Vec<f32>, channels: u16, rate: u32) -> Recorder {
        Recorder {
            stop_tx: channel().0,
            thread: std::thread::spawn(|| {}),
            samples: Arc::new(Mutex::new(samples)),
            invalid: Arc::new(AtomicBool::new(false)),
            channels,
            rate,
            output_id: None,
            id: 1,
            open_steps: [0; 3],
            handed_out: 0,
        }
    }

    #[test]
    fn early_pieces_are_the_same_samples_the_whole_recording_gives() {
        for (rate, channels) in [
            (48_000, 2),
            (44_100, 1),
            (96_000, 1),
            (16_000, 1),
            (8_000, 2),
        ] {
            let mut seed = 11u32;
            let noise: Vec<f32> = (0..rate as usize * channels as usize * 65)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 16) as f32 / 65_536.0 - 0.5
                })
                .collect();
            let whole = finish(noise.clone(), channels, rate).samples_16k;
            let mut r = recorded(noise, channels, rate);
            let mut at = 0;
            while let Some(piece) = r.next_piece() {
                assert_eq!(piece.from, at);
                assert!(piece.pcm == whole[at..at + piece.pcm.len()], "{rate} Hz");
                assert_eq!(piece.pcm.len(), crate::engine::piece_len(&whole[at..]));
                at += piece.pcm.len();
            }
            assert!(whole.len() - at <= crate::engine::WINDOW, "{rate} Hz");
            assert!(at > crate::engine::WINDOW, "{rate} Hz");
        }
    }

    #[test]
    fn no_early_piece_until_more_than_one_window_is_recorded() {
        let mut r = recorded(vec![0.1; 48_000 * 30], 1, 48_000);
        assert!(r.next_piece().is_none());
        r.samples.lock().unwrap().extend([0.1; 48]);
        assert!(r.next_piece().is_some());
        assert!(r.next_piece().is_none());
    }

    #[test]
    fn finish_empty() {
        let rec = finish(Vec::new(), 1, 44_100);
        assert_eq!(rec.duration_ms, 0);
        assert!(rec.samples_16k.is_empty());
    }

    #[test]
    fn the_connection_comes_from_the_kind_or_a_built_in_device_id() {
        assert_eq!(link_of(InterfaceType::BuiltIn, "x"), Link::BuiltIn);
        assert_eq!(link_of(InterfaceType::Bluetooth, "x"), Link::Bluetooth);
        assert_eq!(
            link_of(InterfaceType::Unknown, "BuiltInMicrophoneDevice"),
            Link::BuiltIn
        );
        assert_eq!(
            link_of(InterfaceType::Unknown, "AA-BB-CC-DD-EE-FF:input"),
            Link::Other
        );
        assert_eq!(link_of(InterfaceType::Usb, "usb-mic"), Link::Other);
        assert_eq!(
            link_of(InterfaceType::Bluetooth, "BuiltIn"),
            Link::Bluetooth
        );
    }

    #[test]
    fn the_built_in_microphone_is_picked_over_a_bluetooth_default() {
        let inputs = [
            (Link::Bluetooth, true),
            (Link::BuiltIn, false),
            (Link::Other, false),
        ];
        assert_eq!(builtin_index(&inputs), Some(1));
        let two = [
            (Link::BuiltIn, false),
            (Link::Other, true),
            (Link::BuiltIn, true),
        ];
        assert_eq!(builtin_index(&two), Some(2), "a built-in default wins");
        let first = [
            (Link::Other, true),
            (Link::BuiltIn, false),
            (Link::BuiltIn, false),
        ];
        assert_eq!(builtin_index(&first), Some(1));
    }

    #[test]
    fn no_built_in_microphone_leaves_the_default_alone() {
        assert_eq!(
            builtin_index(&[(Link::Bluetooth, true), (Link::Other, false)]),
            None
        );
        assert_eq!(builtin_index(&[]), None);
    }

    #[test]
    fn a_named_microphone_is_never_swapped_for_the_built_in_one() {
        assert!(!builtin_wanted(true));
    }
}
