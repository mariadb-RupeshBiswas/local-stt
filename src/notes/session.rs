//! The note being recorded: two captures, their segmenters, and the hand-off to the speech worker.

use super::segmenter::Segmenter;
use super::{Note, Segment, Status, ME, OTHERS};
use crate::app::{self, lock, Job};
use crate::diag;
use crate::recorder::{Recorder, Source};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const DRAIN_EVERY: Duration = Duration::from_millis(250);
// Meetings past this length stop on their own, so a forgotten note cannot run for days.
const MAX_NOTE: Duration = Duration::from_secs(4 * 3600);

// When the call side and the microphone last carried sound (ms since the epoch, 0 = not this note), for the call-ended prompt.
static LAST_SOUND: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
// While true the note hears silence from the microphone; the stream itself keeps running.
static ME_MUTED: AtomicBool = AtomicBool::new(false);
// Peak that counts as sound; the call tap sends exact zeros when nothing plays.
const SOUND_PEAK: f32 = 0.02;

fn is_sound(audio: &[f32]) -> bool {
    audio.iter().any(|s| s.abs() >= SOUND_PEAK)
}

// Zeros keep the stream's clock and health while nothing of the user's voice goes on.
fn silence_if_muted(speaker: &str, audio: &mut [f32]) {
    if speaker == ME && mic_muted() {
        audio.fill(0.0);
    }
}

fn side(speaker: &str) -> usize {
    usize::from(speaker == ME)
}

/// When each side last carried sound, as (call side, microphone), ms since the epoch; 0 means not yet.
pub fn last_sound_ms() -> (u64, u64) {
    (
        LAST_SOUND[0].load(Ordering::Relaxed),
        LAST_SOUND[1].load(Ordering::Relaxed),
    )
}

/// True while the user's microphone is muted inside the running note.
pub fn mic_muted() -> bool {
    ME_MUTED.load(Ordering::Relaxed)
}

// What the main window reads for a recording note.
fn recording_state(id: &str, started_ms: u64, muted: bool) -> serde_json::Value {
    json!({ "id": id, "status": "recording", "startedMs": started_ms, "micMuted": muted })
}

/// Mutes or unmutes the microphone inside the running note; the call side keeps recording.
pub fn set_mic_muted(app: &AppHandle, muted: bool) -> Result<(), String> {
    let Some((id, started_ms)) = active(app) else {
        return Err("No note is recording.".into());
    };
    ME_MUTED.store(muted, Ordering::Relaxed);
    diag::log(if muted {
        "note: microphone muted"
    } else {
        "note: microphone unmuted"
    });
    let _ = app.emit_to(
        app::MAIN,
        "note-state",
        recording_state(&id, started_ms, muted),
    );
    Ok(())
}

pub struct Running {
    pub id: String,
    pub started_ms: u64,
    stop: Sender<()>,
}

/// Why notes cannot run here, or Ok. System audio needs macOS 14.6 (cpal's floor for its tap).
pub fn support() -> Result<(), String> {
    static ANSWER: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    ANSWER.get_or_init(check_support).clone()
}

fn check_support() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let out = crate::proc::command("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .map_err(|_| "Could not read the macOS version.".to_string())?;
        let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !at_least(&version, 14, 6) {
            return Err("Notes need macOS 14.6 or later.".into());
        }
    }
    Ok(())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn at_least(version: &str, major: u32, minor: u32) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (a, b) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    (a, b) >= (major, minor)
}

/// The note now recording, as (id, start time).
pub fn active(app: &AppHandle) -> Option<(String, u64)> {
    let shared = app::shared_of(app);
    let running = lock(&shared.note);
    running.as_ref().map(|r| (r.id.clone(), r.started_ms))
}

/// Starts a note at once and returns its id; capture opens on its own thread (it can wait on a permission prompt).
pub fn start(app: &AppHandle) -> Result<String, String> {
    support()?;
    let shared = app::shared_of(app);
    // The setup microphone test holds the device; a note now would open a second stream on it.
    if shared.mic_check.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("The microphone test is running. Try again in a moment.".into());
    }
    let mut running = lock(&shared.note);
    if running.is_some() {
        return Err("A note is already recording.".into());
    }
    fetch_voice_model();
    let started_ms = app::now_ms();
    let id = super::new_id();
    let note = Note {
        id: id.clone(),
        title: String::new(),
        folder: String::new(),
        started_ms,
        ended_ms: None,
        source: None,
        status: Status::Recording,
        speakers: Default::default(),
        segments: Vec::new(),
        participants: Vec::new(),
        summary: None,
    };
    super::begin(&note).map_err(|e| format!("Could not start the note: {e}"))?;
    ME_MUTED.store(false, Ordering::Relaxed);
    for last in &LAST_SOUND {
        last.store(0, Ordering::Relaxed);
    }
    let (stop_tx, stop_rx) = channel::<()>();
    *running = Some(Running {
        id: id.clone(),
        started_ms,
        stop: stop_tx,
    });
    drop(running);
    diag::log("note started");
    let thread_app = app.clone();
    let thread_id = id.clone();
    std::thread::Builder::new()
        .name("local-stt-note".into())
        .spawn(move || capture(thread_app, thread_id, started_ms, stop_rx))
        .map_err(|e| format!("Could not start the note: {e}"))?;
    let names_app = app.clone();
    let names_id = id.clone();
    let _ = std::thread::Builder::new()
        .name("local-stt-call-names".into())
        .spawn(move || sample_call_names(names_app, names_id));
    app::show_notes_pill(app);
    app::refresh_update_menu(app);
    let _ = app.emit_to(
        app::MAIN,
        "note-state",
        recording_state(&id, started_ms, false),
    );
    Ok(id)
}

// Looks at the call app every second while this note records: who is talking each time, the full list every few seconds.
fn sample_call_names(app: AppHandle, id: String) {
    sample_loop(&app, &id);
    // A call app switched into a special accessibility mode for the reads goes back as it was; a new note has its own sampler.
    if active(&app).is_none() {
        super::callnames::release_wakes();
    }
}

fn sample_loop(app: &AppHandle, id: &str) {
    let mut tick: u64 = 0;
    let mut unreadable: u32 = 0;
    let mut no_talker: u32 = 0;
    let mut border_hinted = false;
    let mut muted_hinted = false;
    let mut web_live = false;
    loop {
        let Some((now_id, started_ms)) = active(app) else {
            return;
        };
        if now_id != id {
            return;
        }
        let full = tick % super::callnames::EVERY_SECS == 0;
        let border = app::shared_of(app).config().speaking_border;
        let look = super::callnames::look(full, web_live, border);
        web_live = look.as_ref().is_some_and(|l| l.web_live) || (web_live && !full);
        if let Some(look) = look {
            no_talker = if !border && look.speaking.is_none() && !look.rows.is_empty() {
                no_talker + 1
            } else {
                0
            };
            // Once per note: a minute of tiles with nobody marked means gallery or a share, which only the border shows.
            if no_talker == BORDER_HINT_SECS && !border_hinted {
                border_hinted = true;
                let _ = app.emit("notice", json!({ "message": BORDER_HINT }));
            }
            let at = app::now_ms().saturating_sub(started_ms);
            let user_name = app::shared_of(app).config().user_name;
            let muted = super::callnames::heard_audio(id, at, &look.rows, user_name.as_deref());
            if muted == Some(true) && !muted_hinted {
                muted_hinted = true;
                let _ = app.emit("notice", json!({ "message": MUTED_HINT }));
            }
            if let Some(name) = look.speaking {
                super::callnames::heard_speaking(id, at, name);
            }
            if full {
                unreadable = if look.in_meeting && look.rows.is_empty() {
                    unreadable + 1
                } else {
                    0
                };
                // Once per note, after about half a minute of a meeting nothing could be read from.
                if unreadable == HINT_AFTER_LOOKS {
                    let _ = app.emit("notice", json!({ "message": CALL_NAMES_HINT }));
                }
                super::callnames::remember(id, look.rows, look.source);
            }
        }
        tick += 1;
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

const HINT_AFTER_LOOKS: u32 = 6;
const MUTED_HINT: &str = "You are muted in the call, so what you say stays out of this note.";
const BORDER_HINT_SECS: u32 = 60;
const BORDER_HINT: &str = "To name who is talking in gallery view or while someone shares, turn on Read Zoom's speaking border in Settings > Notes.";
const CALL_NAMES_HINT: &str = "To name who is talking, keep the Zoom meeting in a window or minimized, not full screen. Speaker view names every line.";

/// Stops the running note; the worker tidies and saves it once its last segments are in.
pub fn stop(app: &AppHandle) -> Result<(), String> {
    let shared = app::shared_of(app);
    let Some(running) = lock(&shared.note).take() else {
        return Err("No note is recording.".into());
    };
    let _ = running.stop.send(());
    shared.notes_pill.store(false, Ordering::SeqCst);
    app::hide_overlay_after(app, 0);
    app::refresh_update_menu(app);
    let _ = app.emit_to(
        app::MAIN,
        "note-state",
        json!({ "id": running.id, "status": "tidying" }),
    );
    Ok(())
}

/// Where a channel's audio comes from; a trait so the loop can be tested without devices.
pub(crate) trait Feed: Send {
    fn drain(&self) -> Vec<f32>;
    fn close(self: Box<Self>);
    /// True when the device changed under the stream and it must be opened again.
    fn invalid(&self) -> bool {
        false
    }
    /// True when the sound output moved to another device that this stream will never hear.
    fn output_moved(&self) -> bool {
        false
    }
    /// True for the stand-in of a side that never opened.
    fn is_placeholder(&self) -> bool {
        false
    }
}

impl Feed for Recorder {
    fn drain(&self) -> Vec<f32> {
        Recorder::drain(self)
    }
    fn close(self: Box<Self>) {
        self.cancel();
    }
    fn invalid(&self) -> bool {
        self.invalidated()
    }
    fn output_moved(&self) -> bool {
        Recorder::output_moved(self)
    }
}

// A dead stream is reopened at most this often, so a device that stays gone does not spin.
const REOPEN_EVERY: Duration = Duration::from_secs(1);
// The default output is read this often, since a system tap raises no error when it moves.
const OUTPUT_POLL_EVERY: Duration = Duration::from_secs(1);
// Failed reopens this long in a row tell the user once.
const NOTICE_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq)]
enum Report {
    Nothing,
    // The first failed reopen of an outage: one log line.
    Log,
    // Still failing after NOTICE_AFTER: one notice.
    Tell,
    // Working again after the user was told it was lost.
    Back,
}

// What one channel's trouble has already said, so each loss logs once and tells once.
struct Outage {
    notice_after: Duration,
    since: Option<Instant>,
    told: bool,
}

impl Outage {
    fn new() -> Self {
        Outage {
            notice_after: NOTICE_AFTER,
            since: None,
            told: false,
        }
    }

    // With `may_tell` false the notice is held, not spent, so a later failure can still tell.
    fn failed(&mut self, now: Instant, may_tell: bool) -> Report {
        let Some(since) = self.since else {
            self.since = Some(now);
            return Report::Log;
        };
        if may_tell && !self.told && now.saturating_duration_since(since) >= self.notice_after {
            self.told = true;
            return Report::Tell;
        }
        Report::Nothing
    }

    fn recovered(&mut self) -> Report {
        let told = self.told;
        self.since = None;
        self.told = false;
        if told {
            Report::Back
        } else {
            Report::Nothing
        }
    }
}

// Notices join sentences, and some errors end without a full stop.
fn ended(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

fn lost_notice(speaker: &str, reason: &str) -> String {
    let lead = if speaker == ME {
        "Lost your microphone."
    } else {
        "Lost the call audio."
    };
    format!(
        "{lead} {} The note carries on if it comes back.",
        ended(reason)
    )
}

fn back_notice(speaker: &str) -> &'static str {
    if speaker == ME {
        "Your microphone is back and recording again."
    } else {
        "Call audio is back and recording again."
    }
}

pub(crate) struct Channel {
    feed: Box<dyn Feed>,
    segmenter: Segmenter,
    speaker: &'static str,
    // Each capture opens a moment after the note starts; segment times count from the note's start.
    offset_ms: u64,
    opened: Instant,
    fed: u64,
    last_reopen: Option<Instant>,
    last_poll: Option<Instant>,
    // Answer of the latest output poll, kept between polls.
    moved: bool,
    // A stream on the new default output, held until it hears audio; the old one keeps recording meanwhile.
    next: Option<Box<dyn Feed>>,
    // Last time the live stream delivered audible sound.
    heard: Option<Instant>,
    outage: Outage,
    failed_opens: u32,
}

impl Channel {
    pub(crate) fn new(feed: Box<dyn Feed>, speaker: &'static str, offset_ms: u64) -> Self {
        Channel {
            feed,
            segmenter: Segmenter::new(),
            speaker,
            offset_ms,
            opened: Instant::now(),
            fed: 0,
            last_reopen: None,
            last_poll: None,
            moved: false,
            next: None,
            heard: None,
            outage: Outage::new(),
            failed_opens: 0,
        }
    }

    // A side whose device failed to open at the start: it reports invalid, so the loop keeps retrying it.
    fn unopened(speaker: &'static str, offset_ms: u64) -> Self {
        let mut ch = Channel::new(Box::new(Unopened), speaker, offset_ms);
        // The open failure was already told; only the recovery is left to say.
        ch.outage.since = Some(Instant::now());
        ch.outage.told = true;
        ch
    }
}

struct Unopened;
impl Feed for Unopened {
    fn drain(&self) -> Vec<f32> {
        Vec::new()
    }
    fn close(self: Box<Self>) {}
    fn invalid(&self) -> bool {
        true
    }
    fn is_placeholder(&self) -> bool {
        true
    }
}

// A side that never opened is tried this often at first, then every PLACEHOLDER_SLOW_EVERY.
const PLACEHOLDER_FAST_TRIES: u32 = 3;
const PLACEHOLDER_SLOW_EVERY: Duration = Duration::from_secs(10);

// A refused System Audio permission stays refused, so the retry must not rebuild a tap every second.
fn reopen_wait(placeholder: bool, failures: u32) -> Duration {
    if placeholder && failures >= PLACEHOLDER_FAST_TRIES {
        PLACEHOLDER_SLOW_EVERY
    } else {
        REOPEN_EVERY
    }
}

// The stream has delivered nothing audible for `after` (or ever).
fn deaf_for(heard: Option<Instant>, after: Duration) -> bool {
    heard.is_none_or(|t| t.elapsed() >= after)
}

// Only the call side is retried: its failure can clear (the output changes), a microphone refusal does not.
fn retry_failed_open(speaker: &str) -> bool {
    speaker == OTHERS
}

// Sound above this peak counts as heard; the system tap sends exact zeros while the computer is quiet.
const AUDIBLE: f32 = 0.005;
// The old stream counts as busy this long after its last audible sound, so a beep on the new output cannot take over a live call.
const OLD_BUSY: Duration = Duration::from_secs(1);

fn audible(audio: &[f32]) -> bool {
    audio.iter().any(|s| s.abs() > AUDIBLE)
}

// A working stream is never swapped for a silent one: the new stream must be heard while the old is not.
fn switch_now(old_invalid: bool, new_audible: bool, old_busy: bool) -> bool {
    old_invalid || (new_audible && !old_busy)
}

// This tick's audio for a channel; may swap in the waiting stream, whose audio then stands in for the old one's.
fn pull(ch: &mut Channel) -> Vec<f32> {
    let audio = ch.feed.drain();
    if audible(&audio) {
        ch.heard = Some(Instant::now());
    }
    let Some(next) = ch.next.take() else {
        return audio;
    };
    if next.invalid() {
        next.close();
        return audio;
    }
    let fresh = next.drain();
    let busy = ch.heard.is_some_and(|t| t.elapsed() < OLD_BUSY);
    if !switch_now(ch.feed.invalid(), audible(&fresh), busy) {
        ch.next = Some(next);
        return audio;
    }
    std::mem::replace(&mut ch.feed, next).close();
    ch.moved = false;
    ch.heard = None;
    fresh
}

fn poll_output(ch: &mut Channel) {
    if ch
        .last_poll
        .is_some_and(|t| t.elapsed() < OUTPUT_POLL_EVERY)
    {
        return;
    }
    ch.last_poll = Some(Instant::now());
    ch.moved = ch.feed.output_moved();
    // The default moved again: the waiting stream is on the wrong device too, so a fresh one is opened.
    if ch.next.as_ref().is_some_and(|n| n.output_moved()) {
        if let Some(n) = ch.next.take() {
            n.close();
        }
    }
}

// Silence longer than this with no audio delivered is filled in, since loopback sends nothing while the computer is quiet.
const GAP_FILL_MS: u64 = 300;

// Samples of silence the device skipped before this audio, when long enough to fill in.
fn gap(ch: &Channel, len: usize, elapsed_ms: u64) -> u64 {
    let behind = (elapsed_ms * 16).saturating_sub(ch.fed + len as u64);
    if behind > GAP_FILL_MS * 16 {
        behind
    } else {
        0
    }
}

/// Feeds what arrived, after zeros for any stretch the device skipped, so segment times follow the clock.
fn feed(ch: &mut Channel, audio: &[f32], elapsed_ms: u64) -> Vec<super::segmenter::Chunk> {
    let behind = gap(ch, audio.len(), elapsed_ms);
    let mut chunks = Vec::new();
    if behind > 0 {
        chunks.extend(ch.segmenter.feed(&vec![0.0; behind as usize]));
        ch.fed += behind;
    }
    chunks.extend(ch.segmenter.feed(audio));
    ch.fed += audio.len() as u64;
    chunks
}

fn on_level(app: &AppHandle, speaker: &'static str) -> Box<dyn Fn(f32) + Send> {
    if speaker != ME {
        return Box::new(|_| {});
    }
    let level_app = app.clone();
    // The pill meters the microphone while it shows Notes, never during a dictation.
    Box::new(move |level| {
        if app::shared_of(&level_app)
            .notes_pill
            .load(Ordering::Relaxed)
        {
            let shown = if mic_muted() { 0.0 } else { level };
            let _ = level_app.emit("overlay-level", json!({ "level": shown }));
        }
    })
}

fn open(
    app: &AppHandle,
    source: Source,
    speaker: &'static str,
    started_ms: u64,
) -> Option<Channel> {
    match Recorder::start_from(source, on_level(app, speaker)) {
        Ok(rec) => Some(Channel::new(
            Box::new(rec),
            speaker,
            app::now_ms().saturating_sub(started_ms),
        )),
        Err(e) => {
            // The error can name the chosen microphone, which stays out of the log.
            let named = app::shared_of(app).config().microphone;
            let shown = match named.as_deref() {
                Some(name) if !name.is_empty() => e.replace(name, "<microphone>"),
                _ => e.clone(),
            };
            diag::log(&format!("note: {speaker} capture failed: {shown}"));
            let message = if speaker == ME {
                format!("{} Only the other side is being recorded.", ended(&e))
            } else {
                format!("{} Only your microphone is being recorded.", ended(&e))
            };
            let _ = app.emit("notice", json!({ "message": message }));
            retry_failed_open(speaker)
                .then(|| Channel::unopened(speaker, app::now_ms().saturating_sub(started_ms)))
        }
    }
}

/// Drains every open channel until told to stop; channels join as their devices open, so a slow
/// permission prompt on one never holds up the other or the Stop button.
pub(crate) fn run(
    stop: &Receiver<()>,
    opened: &Receiver<Channel>,
    max: Duration,
    mut emit: impl FnMut(&'static str, u64, Vec<f32>),
    mut reopen: impl FnMut(&'static str) -> Result<Box<dyn Feed>, String>,
    mut notify: impl FnMut(String),
    mut echo: Option<super::echo::Echo>,
) -> bool {
    let began = Instant::now();
    let mut channels: Vec<Channel> = Vec::new();
    let mut hit_max = false;
    let mut aligned = false;
    loop {
        match stop.recv_timeout(DRAIN_EVERY) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Ok(ch) = opened.try_recv() {
            channels.push(ch);
        }
        let mut drained: Vec<Vec<f32>> = channels.iter_mut().map(pull).collect();
        if let Some(e) = echo.as_mut() {
            cancel_echo(e, &channels, &mut drained, &mut aligned);
        }
        // Muted audio is replaced after echo cancellation (which still needs the real microphone) and before anything can hear it.
        for (ch, audio) in channels.iter().zip(drained.iter_mut()) {
            // Stamped before muting: a muted user still talking on the call is not a quiet call.
            if is_sound(audio) {
                LAST_SOUND[side(ch.speaker)].store(app::now_ms(), Ordering::Relaxed);
            }
            silence_if_muted(ch.speaker, audio);
        }
        for (ch, audio) in channels.iter_mut().zip(drained) {
            let elapsed = ch.opened.elapsed().as_millis() as u64;
            for chunk in feed(ch, &audio, elapsed) {
                emit(ch.speaker, ch.offset_ms + chunk.start_ms, chunk.pcm);
            }
            let wait = reopen_wait(ch.feed.is_placeholder(), ch.failed_opens);
            let due = ch.last_reopen.is_none_or(|t| t.elapsed() >= wait);
            poll_output(ch);
            let dead = ch.feed.invalid();
            if !(dead || ch.moved) {
                if ch.outage.recovered() == Report::Back {
                    notify(back_notice(ch.speaker).to_string());
                }
            } else if due && ch.next.is_none() {
                ch.last_reopen = Some(Instant::now());
                // The clock and segmenter stay, so the note's timeline runs on across the switch.
                match reopen(ch.speaker) {
                    Ok(fresh) if dead => {
                        let old = std::mem::replace(&mut ch.feed, fresh);
                        old.close();
                        ch.moved = false;
                    }
                    // The old stream still records; the new one takes over once it is heard.
                    Ok(fresh) => ch.next = Some(fresh),
                    // Only the speaker is logged: the reason can name the microphone.
                    Err(reason) => {
                        ch.failed_opens = ch.failed_opens.saturating_add(1);
                        // A deaf old stream loses the call as surely as a dead one; a busy one loses nothing.
                        let may_tell = dead || deaf_for(ch.heard, ch.outage.notice_after);
                        match ch.outage.failed(Instant::now(), may_tell) {
                            Report::Log => {
                                diag::log(&format!("note: {} capture lost, retrying", ch.speaker));
                            }
                            Report::Tell => notify(lost_notice(ch.speaker, &reason)),
                            _ => {}
                        }
                    }
                }
            }
        }
        if began.elapsed() >= max {
            hit_max = true;
            break;
        }
    }
    for mut ch in channels.drain(..) {
        let mut audio = ch.feed.drain();
        silence_if_muted(ch.speaker, &mut audio);
        let elapsed = ch.opened.elapsed().as_millis() as u64;
        let mut chunks = feed(&mut ch, &audio, elapsed);
        chunks.extend(ch.segmenter.flush());
        for chunk in chunks {
            emit(ch.speaker, ch.offset_ms + chunk.start_ms, chunk.pcm);
        }
        ch.feed.close();
        if let Some(n) = ch.next.take() {
            n.close();
        }
    }
    if let Some(e) = echo.as_ref() {
        // A number only, for troubleshooting; nothing of the audio.
        diag::log(&format!(
            "note: echo cancellation removed {} dB",
            e.erle_db().map_or("-".to_string(), |db| format!("{db:.0}"))
        ));
    }
    hit_max
}

// The call audio goes in first, so each 10 ms of microphone has the matching sound it may echo.
fn cancel_echo(
    e: &mut super::echo::Echo,
    channels: &[Channel],
    drained: &mut [Vec<f32>],
    aligned: &mut bool,
) {
    let call = channels.iter().position(|c| c.speaker == OTHERS);
    let mic = channels.iter().position(|c| c.speaker == ME);
    let (Some(call), Some(mic)) = (call, mic) else {
        return;
    };
    // The call side never opened: there is no reference to cancel against, so the microphone stays raw.
    if channels[call].feed.is_placeholder() {
        return;
    }
    if !*aligned {
        let mic_at = channels[mic].offset_ms + channels[mic].fed / 16;
        let call_at = channels[call].offset_ms + channels[call].fed / 16;
        e.align(mic_at as i64 - call_at as i64);
        *aligned = true;
    }
    let elapsed = channels[call].opened.elapsed().as_millis() as u64;
    let silent = gap(&channels[call], drained[call].len(), elapsed);
    if silent > 0 {
        e.render(&vec![0.0; silent as usize]);
    }
    e.render(&drained[call]);
    drained[mic] = e.capture(&drained[mic]);
}

fn capture(app: AppHandle, id: String, started_ms: u64, stop: Receiver<()>) {
    let (opened_tx, opened_rx) = channel::<Channel>();
    let mut opening = Vec::new();
    for (source, speaker) in [(Source::System, OTHERS), (mic_source(&app), ME)] {
        let app = app.clone();
        let tx = opened_tx.clone();
        // A device still opening after Stop is dropped when it arrives, which ends its stream.
        opening.push(std::thread::spawn(move || {
            if let Some(ch) = open(&app, source, speaker, started_ms) {
                let _ = tx.send(ch);
            }
        }));
    }
    drop(opened_tx);
    let began = Instant::now();
    let mut segments = 0usize;
    let reopen_app = app.clone();
    let reopen = move |speaker: &'static str| -> Result<Box<dyn Feed>, String> {
        let source = if speaker == ME {
            mic_source(&reopen_app)
        } else {
            Source::System
        };
        let fresh = Recorder::start_from(source, on_level(&reopen_app, speaker))?;
        diag::log(&format!(
            "note: {speaker} capture reopened after the device changed"
        ));
        Ok(Box::new(fresh))
    };
    let notify = |message: String| {
        let _ = app.emit("notice", json!({ "message": message }));
    };
    let emit = |speaker, start_ms, pcm| {
        segments += 1;
        send(&app, &id, speaker, start_ms, pcm);
    };
    let echo = app::shared_of(&app)
        .config()
        .echo_cancellation
        .then(super::echo::Echo::new);
    let hit_max = run(&stop, &opened_rx, MAX_NOTE, emit, reopen, notify, echo);
    if hit_max {
        let _ = app.emit(
            "notice",
            json!({ "message": "Notes stop after 4 hours. This note is saved." }),
        );
        let _ = stop_from_capture(&app, &id);
    }
    diag::log(&format!(
        "note stopped: {:.1} min, {segments} segments queued",
        began.elapsed().as_secs_f64() / 60.0
    ));
    let finish = Job::NoteFinish {
        id,
        ended_ms: app::now_ms(),
    };
    let _ = lock(&app::shared_of(&app).worker).send(finish);
    drop(opening);
}

// The 4-hour stop comes from the capture thread itself, which only needs the shared state cleared.
fn stop_from_capture(app: &AppHandle, id: &str) -> Result<(), String> {
    let shared = app::shared_of(app);
    let mine = lock(&shared.note).as_ref().is_some_and(|r| r.id == id);
    if mine {
        stop(app)
    } else {
        Ok(())
    }
}

fn mic_source(app: &AppHandle) -> Source {
    Source::Mic(app::shared_of(app).config().microphone)
}

fn send(app: &AppHandle, id: &str, speaker: &'static str, start_ms: u64, pcm: Vec<f32>) {
    let opts = app::transcribe_opts(&app::shared_of(app).config());
    let job = Job::NoteSegment {
        id: id.to_string(),
        speaker,
        start_ms,
        pcm,
        opts,
    };
    let _ = lock(&app::shared_of(app).worker).send(job);
}

/// Worker side: a transcribed segment joins the note on disk and in the main window (only it shows notes); false when it was empty.
pub fn add_segment(
    app: &AppHandle,
    id: &str,
    speaker: &str,
    start_ms: u64,
    samples: usize,
    text: &str,
) -> bool {
    let text = text.trim();
    if !text.chars().any(char::is_alphanumeric) {
        return false;
    }
    let seg = Segment {
        start_ms,
        end_ms: start_ms + samples as u64 * 1000 / 16_000,
        speaker: speaker.to_string(),
        text: text.to_string(),
    };
    // The call never heard it, so the note leaves it out too; checked after transcribing so a fresh unmute is seen.
    if speaker == ME && super::callnames::said_while_muted(id, seg.start_ms, seg.end_ms) {
        diag::log("note: left out a line said while muted in the call");
        return false;
    }
    if let Err(e) = super::append(id, &seg) {
        diag::log(&format!("note: could not save a segment: {e}"));
        return false;
    }
    // A call line shows who the call app had on screen as it was said; Stop settles the names for good.
    let heard = if speaker == OTHERS {
        let cfg = app::shared_of(app).config();
        super::callnames::live_name(id, seg.start_ms, seg.end_ms, cfg.user_name.as_deref())
    } else {
        None
    };
    let _ = app.emit_to(
        app::MAIN,
        "note-segment",
        json!({ "id": id, "segment": seg, "heard": heard }),
    );
    true
}

// Fetched once, in the background, the first time a note starts; without it the other side stays "Others".
fn fetch_voice_model() {
    if !super::voices::supported() || super::voices::model_path().exists() {
        return;
    }
    static FETCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if FETCHING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let result = crate::download::download(
            super::voices::MODEL_URL,
            super::voices::MODEL_SHA256,
            &super::voices::model_path(),
            &|_| {},
        );
        diag::log(&match result {
            Ok(()) => "voice model downloaded and verified".to_string(),
            Err(e) => format!("voice model download failed: {e}"),
        });
        FETCHING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Worker side, after the note's last segment: tidy it and save it whole, with the other side's speakers.
pub fn finish(
    app: &AppHandle,
    id: &str,
    ended_ms: u64,
    voices: &std::collections::HashMap<u64, String>,
) {
    let cfg = app::shared_of(app).config();
    let english = app::english_output(&cfg);
    let seen = super::callnames::take(id);
    let user = super::callnames::User::new(&seen.rows, cfg.user_name.as_deref());
    let others = super::callnames::others(&seen.rows, cfg.user_name.as_deref());
    let call = super::Call {
        others: &others,
        talk: &seen.talk,
        user: &user,
        source: seen.source,
    };
    match super::finish(id, ended_ms, cfg.smart_format, english, voices, &call) {
        Ok(note) => {
            let speakers: std::collections::HashSet<&str> =
                voices.values().map(String::as_str).collect();
            // Counts only; the names never reach the log.
            diag::log(&format!(
                "note saved: {} lines, {} voices told apart, {} call participants read, {} speaker seconds seen",
                note.segments.len(),
                speakers.len(),
                others.len(),
                seen.talk.len()
            ));
            let _ = app.emit_to(
                app::MAIN,
                "note-state",
                json!({ "id": id, "status": "done" }),
            );
        }
        Err(e) => {
            diag::log(&format!("note: could not save: {e}"));
            let _ = app.emit(
                "notice",
                json!({ "message": format!("Could not save the note: {e}") }),
            );
        }
    }
    let _ = app.emit_to(app::MAIN, "notes-changed", ());
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Silent;
    impl Feed for Silent {
        fn drain(&self) -> Vec<f32> {
            Vec::new()
        }
        fn close(self: Box<Self>) {}
    }

    #[test]
    fn stop_ends_the_note_even_when_no_device_ever_opens() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (_opened_tx, opened_rx) = channel::<Channel>();
        stop_tx.send(()).unwrap();
        let started = Instant::now();
        let hit_max = run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |_, _, _| {},
            |_| Err("gone".into()),
            |_| {},
            None,
        );
        assert!(!hit_max);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_channel_that_opens_late_still_records_until_stop() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        let mut speakers = Vec::new();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            opened_tx
                .send(Channel::new(Box::new(Silent), OTHERS, 400))
                .unwrap();
            std::thread::sleep(Duration::from_millis(400));
            stop_tx.send(()).unwrap();
        });
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |speaker, _, _| speakers.push(speaker),
            |_| Err("gone".into()),
            |_| {},
            None,
        );
        assert!(speakers.is_empty(), "silence makes no segments");
    }

    // A stream the device killed: it delivers nothing more and asks to be reopened.
    struct Dead;
    impl Feed for Dead {
        fn drain(&self) -> Vec<f32> {
            Vec::new()
        }
        fn close(self: Box<Self>) {}
        fn invalid(&self) -> bool {
            true
        }
    }

    // A reopened stream that hears speech once.
    struct Talks(std::sync::Mutex<Vec<f32>>);
    impl Feed for Talks {
        fn drain(&self) -> Vec<f32> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
        fn close(self: Box<Self>) {}
    }

    #[test]
    fn a_stream_the_device_killed_is_reopened_and_keeps_recording() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        opened_tx
            .send(Channel::new(Box::new(Dead), OTHERS, 0))
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1_500));
            stop_tx.send(()).unwrap();
        });
        let mut reopened = 0;
        let mut heard = Vec::new();
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |speaker, _, _| heard.push(speaker),
            |speaker| {
                assert_eq!(speaker, OTHERS);
                reopened += 1;
                Ok(Box::new(Talks(std::sync::Mutex::new(tone(1_000)))))
            },
            |_| {},
            Some(crate::notes::echo::Echo::new()),
        );
        assert_eq!(reopened, 1, "a working stream is not reopened again");
        assert_eq!(
            heard,
            vec![OTHERS],
            "speech after the switch reaches the note"
        );
    }

    #[test]
    fn a_device_that_stays_gone_is_retried_once_a_second_not_every_tick() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        opened_tx.send(Channel::new(Box::new(Dead), ME, 0)).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2_300));
            stop_tx.send(()).unwrap();
        });
        let mut tries = 0;
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |_, _, _| {},
            |_| {
                tries += 1;
                Err("gone".into())
            },
            |_| {},
            None,
        );
        assert!((2..=3).contains(&tries), "{tries} tries in 2.3 s");
    }

    // A stream that works but sits on an output device the sound no longer goes to.
    struct Stale;
    impl Feed for Stale {
        fn drain(&self) -> Vec<f32> {
            Vec::new()
        }
        fn close(self: Box<Self>) {}
        fn output_moved(&self) -> bool {
            true
        }
    }

    #[test]
    fn an_output_switch_reopens_the_call_channel_once() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        opened_tx
            .send(Channel::new(Box::new(Stale), OTHERS, 0))
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2_300));
            stop_tx.send(()).unwrap();
        });
        let mut reopened = Vec::new();
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |_, _, _| {},
            |speaker| {
                reopened.push(speaker);
                Ok(Box::new(Silent))
            },
            |_| {},
            None,
        );
        assert_eq!(
            reopened,
            vec![OTHERS],
            "the fresh stream is not reopened again"
        );
    }

    // Delivers sound on every drain from a device the output has moved off; counts its drains.
    struct Loud(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl Feed for Loud {
        fn drain(&self) -> Vec<f32> {
            self.0.fetch_add(1, Ordering::SeqCst);
            tone(250)
        }
        fn close(self: Box<Self>) {}
        fn output_moved(&self) -> bool {
            true
        }
    }

    // A new stream on the other output that hears a beep on every drain.
    struct Beeps;
    impl Feed for Beeps {
        fn drain(&self) -> Vec<f32> {
            tone(250)
        }
        fn close(self: Box<Self>) {}
    }

    fn run_for(
        ms: u64,
        ch: Channel,
        mut reopen: impl FnMut() -> Result<Box<dyn Feed>, String>,
    ) -> (Vec<&'static str>, Vec<String>) {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        opened_tx.send(ch).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            stop_tx.send(()).unwrap();
        });
        let mut heard = Vec::new();
        let mut notices = Vec::new();
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |speaker, _, _| heard.push(speaker),
            |_| reopen(),
            |m| notices.push(m),
            None,
        );
        (heard, notices)
    }

    #[test]
    fn a_working_call_stream_is_kept_while_the_new_output_stays_silent() {
        let drains = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ch = Channel::new(Box::new(Loud(drains.clone())), OTHERS, 0);
        run_for(2_300, ch, || Ok(Box::new(Silent)));
        assert!(
            drains.load(Ordering::SeqCst) >= 7,
            "the old stream was dropped early"
        );
    }

    #[test]
    fn a_beep_on_the_new_output_does_not_take_over_a_live_call() {
        let drains = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ch = Channel::new(Box::new(Loud(drains.clone())), OTHERS, 0);
        run_for(2_300, ch, || Ok(Box::new(Beeps)));
        assert!(
            drains.load(Ordering::SeqCst) >= 7,
            "the busy call was dropped"
        );
    }

    #[test]
    fn the_new_stream_takes_over_once_it_is_heard_and_the_old_one_is_quiet() {
        let ch = Channel::new(Box::new(Stale), OTHERS, 0);
        let (heard, _) = run_for(2_300, ch, || {
            Ok(Box::new(Talks(std::sync::Mutex::new(tone(1_000)))))
        });
        assert_eq!(
            heard,
            vec![OTHERS],
            "the new stream's speech reaches the note"
        );
    }

    #[test]
    fn a_failed_open_of_the_new_stream_says_nothing_while_the_old_one_is_heard() {
        let drains = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut ch = Channel::new(Box::new(Loud(drains)), OTHERS, 0);
        ch.outage.notice_after = Duration::from_millis(100);
        let (_, notices) = run_for(2_300, ch, || Err("Output has a microphone".into()));
        assert!(notices.is_empty(), "{notices:?}");
    }

    #[test]
    fn a_failed_open_of_the_new_stream_tells_once_when_the_old_one_is_deaf() {
        let mut ch = Channel::new(Box::new(Stale), OTHERS, 0);
        ch.outage.notice_after = Duration::from_millis(500);
        let (_, notices) = run_for(2_800, ch, || Err("Output has a microphone".into()));
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(
            notices[0].starts_with("Lost the call audio."),
            "{notices:?}"
        );
    }

    #[test]
    fn a_held_notice_is_not_spent_while_the_old_stream_is_busy() {
        let t0 = Instant::now();
        let mut outage = Outage::new();
        assert_eq!(outage.failed(t0, false), Report::Log);
        let late = t0 + Duration::from_secs(30);
        assert_eq!(outage.failed(late, false), Report::Nothing);
        assert_eq!(outage.failed(late, true), Report::Tell);
    }

    #[test]
    fn deaf_means_nothing_audible_for_the_wait_or_ever() {
        let wait = Duration::from_secs(10);
        assert!(deaf_for(None, wait));
        assert!(!deaf_for(Some(Instant::now()), wait));
        let long_ago = Instant::now() - Duration::from_secs(11);
        assert!(deaf_for(Some(long_ago), wait));
    }

    #[test]
    fn a_call_side_that_never_opened_backs_off_after_three_tries() {
        assert_eq!(reopen_wait(true, 0), REOPEN_EVERY);
        assert_eq!(reopen_wait(true, 2), REOPEN_EVERY);
        assert_eq!(reopen_wait(true, 3), PLACEHOLDER_SLOW_EVERY);
        assert_eq!(reopen_wait(true, 500), PLACEHOLDER_SLOW_EVERY);
        assert_eq!(
            reopen_wait(false, 500),
            REOPEN_EVERY,
            "a stream that once worked keeps the quick retry"
        );
        assert!(Channel::unopened(OTHERS, 0).feed.is_placeholder());
        assert!(!Silent.is_placeholder());
    }

    #[test]
    fn a_permission_that_stays_denied_is_not_retried_every_second() {
        let mut tries = 0;
        let ch = Channel::unopened(OTHERS, 0);
        let (_, notices) = run_for(7_000, ch, || {
            tries += 1;
            Err("denied".into())
        });
        assert_eq!(tries, 3, "three quick tries, then the long wait");
        assert!(notices.is_empty(), "{notices:?}");
    }

    #[test]
    fn the_microphone_stays_raw_while_the_call_side_never_opened() {
        let mut e = crate::notes::echo::Echo::new();
        let channels = vec![
            Channel::unopened(OTHERS, 0),
            Channel::new(Box::new(Silent), ME, 0),
        ];
        let mic = tone(250);
        let mut drained = vec![Vec::new(), mic.clone()];
        let mut aligned = false;
        cancel_echo(&mut e, &channels, &mut drained, &mut aligned);
        assert_eq!(drained[1], mic);
        assert!(!aligned, "alignment waits for a real call stream");
        let channels = vec![
            Channel::new(Box::new(Silent), OTHERS, 0),
            Channel::new(Box::new(Silent), ME, 0),
        ];
        cancel_echo(&mut e, &channels, &mut drained, &mut aligned);
        assert!(aligned, "a real call stream runs the canceller");
    }

    #[test]
    fn the_switch_decision_never_trades_a_working_stream_for_a_silent_one() {
        // (old invalid, new audible, old busy) -> switch
        assert!(!switch_now(false, false, false));
        assert!(!switch_now(false, true, true));
        assert!(!switch_now(false, false, true));
        assert!(switch_now(false, true, false));
        assert!(
            switch_now(true, false, true),
            "a dead stream is always replaced"
        );
        assert!(!audible(&[0.0; 100]));
        assert!(audible(&tone(10)));
    }

    #[test]
    fn a_call_side_that_failed_to_open_is_retried_and_its_return_is_told() {
        assert!(retry_failed_open(OTHERS));
        assert!(!retry_failed_open(ME));
        let mut tries = 0;
        let ch = Channel::unopened(OTHERS, 0);
        let (_, notices) = run_for(3_000, ch, || {
            tries += 1;
            if tries == 1 {
                Err("The sound output has a microphone of its own".into())
            } else {
                Ok(Box::new(Silent))
            }
        });
        assert!(tries >= 2, "{tries}");
        assert_eq!(notices, vec![back_notice(OTHERS).to_string()]);
    }

    #[test]
    fn a_loss_that_lasts_is_told_once_and_so_is_the_recovery() {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        let mut dead = Channel::new(Box::new(Dead), ME, 0);
        dead.outage.notice_after = Duration::from_millis(100);
        opened_tx.send(dead).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(4_000));
            stop_tx.send(()).unwrap();
        });
        let mut tries = 0;
        let mut notices = Vec::new();
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |_, _, _| {},
            |_| {
                tries += 1;
                if tries <= 2 {
                    Err("Microphone not available".to_string())
                } else {
                    Ok(Box::new(Silent))
                }
            },
            |message| notices.push(message),
            None,
        );
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert!(notices[0].starts_with("Lost your microphone. Microphone not available."));
        assert!(notices[1].starts_with("Your microphone is back"));
    }

    #[test]
    fn an_outage_logs_first_tells_after_the_wait_and_resets_on_recovery() {
        let t0 = Instant::now();
        let mut outage = Outage::new();
        assert_eq!(outage.failed(t0, true), Report::Log);
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(1), true),
            Report::Nothing
        );
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(9), true),
            Report::Nothing
        );
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(10), true),
            Report::Tell
        );
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(60), true),
            Report::Nothing
        );
        assert_eq!(outage.recovered(), Report::Back);
        assert_eq!(outage.recovered(), Report::Nothing);
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(70), true),
            Report::Log
        );
    }

    #[test]
    fn a_loss_that_heals_before_the_wait_says_nothing_more() {
        let t0 = Instant::now();
        let mut outage = Outage::new();
        assert_eq!(outage.failed(t0, true), Report::Log);
        assert_eq!(
            outage.failed(t0 + Duration::from_secs(3), true),
            Report::Nothing
        );
        assert_eq!(outage.recovered(), Report::Nothing);
    }

    #[test]
    fn notices_read_as_whole_sentences_and_name_the_side() {
        assert_eq!(
            ended("Microphone not available"),
            "Microphone not available."
        );
        assert_eq!(ended("Pick another. "), "Pick another.");
        let lost = lost_notice(OTHERS, "System audio not available");
        assert!(
            lost.starts_with("Lost the call audio. System audio not available. "),
            "{lost}"
        );
        assert!(lost_notice(ME, "busy").starts_with("Lost your microphone. busy."));
        assert_ne!(back_notice(ME), back_notice(OTHERS));
    }

    fn tone(ms: u64) -> Vec<f32> {
        (0..ms * 16)
            .map(|i| 0.2 * ((i as f32) * 0.05).sin())
            .collect()
    }

    #[test]
    fn a_device_that_sends_nothing_while_quiet_keeps_the_clock() {
        let mut ch = Channel::new(Box::new(Silent), OTHERS, 0);
        // one second of speech, then nothing delivered for three seconds, then speech again
        assert!(feed(&mut ch, &tone(1_000), 1_000).is_empty());
        let closed = feed(&mut ch, &[], 4_000);
        assert_eq!(closed.len(), 1, "the quiet stretch ends the first segment");
        assert_eq!(closed[0].start_ms, 0);
        feed(&mut ch, &tone(1_000), 5_000);
        let second = ch.segmenter.flush().expect("second utterance");
        assert!(
            (3_690..=3_710).contains(&second.start_ms),
            "{}",
            second.start_ms
        );
    }

    #[test]
    fn normal_delivery_jitter_adds_no_padding() {
        let mut ch = Channel::new(Box::new(Silent), ME, 0);
        feed(&mut ch, &tone(250), 250);
        feed(&mut ch, &tone(150), 500);
        assert_eq!(ch.fed, 400 * 16);
    }

    #[test]
    fn macos_version_floor() {
        assert!(at_least("14.6", 14, 6));
        assert!(at_least("15.0.1", 14, 6));
        assert!(at_least("27.0.1", 14, 6));
        assert!(!at_least("14.5", 14, 6));
        assert!(!at_least("13.7.2", 14, 6));
        assert!(!at_least("", 14, 6));
    }

    // A stream that plays the same speech on every drain, so a muted run is easy to tell from an open one.
    struct Speech;
    impl Feed for Speech {
        fn drain(&self) -> Vec<f32> {
            tone(400)
        }
        fn close(self: Box<Self>) {}
    }

    // Runs one microphone channel that speaks for about a second; returns how many segments came out.
    fn mic_segments() -> usize {
        let (stop_tx, stop_rx) = channel::<()>();
        let (opened_tx, opened_rx) = channel::<Channel>();
        opened_tx
            .send(Channel::new(Box::new(Speech), ME, 0))
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1_000));
            stop_tx.send(()).unwrap();
        });
        let mut segments = 0;
        run(
            &stop_rx,
            &opened_rx,
            MAX_NOTE,
            |_, _, _| segments += 1,
            |_| Err("gone".into()),
            |_| {},
            None,
        );
        segments
    }

    #[test]
    fn a_muted_microphone_adds_nothing_to_the_note_and_unmuting_brings_it_back() {
        ME_MUTED.store(true, Ordering::Relaxed);
        let muted = mic_segments();
        let heard_while_muted = last_sound_ms().1;
        ME_MUTED.store(false, Ordering::Relaxed);
        let open = mic_segments();
        assert_eq!(muted, 0, "muted speech must not reach the segmenter");
        assert!(open > 0, "the same speech is heard once unmuted");
        assert!(last_sound_ms().1 >= heard_while_muted);
    }

    #[test]
    fn sound_means_a_real_peak_not_silence_or_faint_noise() {
        assert!(!is_sound(&[]));
        assert!(!is_sound(&[0.0; 4_000]));
        assert!(!is_sound(&[0.005, -0.01, 0.0]));
        assert!(is_sound(&[0.0, -0.03]));
    }

    #[test]
    fn the_call_side_is_slot_zero_and_the_microphone_slot_one() {
        assert_eq!(side(OTHERS), 0);
        assert_eq!(side(ME), 1);
    }

    #[test]
    fn a_recording_note_reports_whether_the_microphone_is_muted() {
        let s = recording_state("n1", 5, true);
        assert_eq!(s["status"], json!("recording"));
        assert_eq!(s["startedMs"], json!(5));
        assert_eq!(s["micMuted"], json!(true));
        assert_eq!(recording_state("n1", 5, false)["micMuted"], json!(false));
    }
}
