//! Tauri wiring: tray, windows, hotkey controller, transcription worker.

use crate::ahead::Ahead;
use crate::config::{self, Config, OverlayPos, Theme};
use crate::engine::{Engine, Opts};
use crate::hotkey::{self, HotkeyEvent};
use crate::hwprobe::{self, Hardware};
use crate::models::{self, ModelId};
use crate::overlay::{self, Screen};
use crate::recorder::{Recorder, Recording};
use crate::state::{Action, Input, Machine, MAX_RECORDING_MS};
use crate::{audio, clipboard, diag, download, history, output, paths, sound};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{
    AppHandle, Emitter, Listener, Manager, RunEvent, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub const OVERLAY: &str = "overlay";
pub const MAIN: &str = "main";
pub const LIVE: &str = "live";
const LIVE_SIZE: (f64, f64) = (380.0, 96.0);
// Re-transcribing only the recent tail keeps live text cheap even in a five-minute dictation.
const LIVE_TAIL_SECS: u32 = 18;
const LIVE_EVERY_MS: u64 = 800;
// How often a recording checks which screen has focus, so the pill can follow.
const FOLLOW_EVERY_MS: u64 = 300;
// Entries the tray looks back through for the newest dictation that has words.
const LAST_LOOKBACK: usize = 20;

pub enum Job {
    /// Frees the engine before the process exits; ggml's Metal backend asserts if it is still alive.
    Shutdown(Sender<()>),
    Partial {
        pcm: Vec<f32>,
        opts: Opts,
        session: u64,
    },
    /// A finished piece of the recording in progress, transcribed before the release (`ahead.rs`).
    Ahead {
        recording: u64,
        from: usize,
        pcm: Vec<f32>,
        opts: Opts,
    },
    /// The recording the early pieces came from was cancelled or held no speech.
    ForgetAhead,
    Load(PathBuf, ModelId),
    /// An edit-selection instruction: a plain pass, no words list, nothing kept.
    EditInstruction {
        pcm: Vec<f32>,
        opts: Opts,
        reply: Sender<Result<String, String>>,
    },
    Transcribe {
        pcm: Vec<f32>,
        opts: Opts,
        duration_ms: u64,
        queued: Instant,
        /// The microphone died mid-recording; the keys may still be held.
        salvaged: bool,
        recording: u64,
    },
    /// One pause-to-pause piece of a note's channel; runs only when no dictation job waits.
    NoteSegment {
        id: String,
        speaker: &'static str,
        start_ms: u64,
        pcm: Vec<f32>,
        opts: Opts,
    },
    /// Queued after a note's last segment, so it runs once they are all in.
    NoteFinish {
        id: String,
        ended_ms: u64,
    },
}

pub enum Msg {
    Hotkey(HotkeyEvent),
    /// The keyboard hook was taken away: no release, toggle or Esc will come for a recording in progress.
    KeysLost,
    Partial {
        session: u64,
        text: Option<String>,
    },
    Done {
        result: Result<String, String>,
        duration_ms: u64,
        salvaged: bool,
    },
}

/// Which shortcut a Settings capture is filling in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Hold,
    Toggle,
    Edit,
}

pub struct Shared {
    pub config: Mutex<Config>,
    pub hardware: Hardware,
    pub hook: Mutex<Option<hotkey::Hook>>,
    pub worker: Mutex<Sender<Job>>,
    pub ctrl: Mutex<Sender<Msg>>,
    pub downloading: Mutex<Option<ModelId>>,
    pub active_model: Mutex<Option<ModelId>>,
    pub summary_downloading: Mutex<Option<crate::summary::SummaryModelId>>,
    /// The note being summarized; one at a time, since a model takes several GB of memory.
    pub summarizing: Mutex<Option<String>>,
    pub capture_slot: Mutex<Option<Slot>>,
    /// The app in front when recording started, for Insights; only kept while app insights are on.
    pub target_app: Mutex<Option<String>>,
    moving_by_code: AtomicBool,
    last_user_move_ms: AtomicU64,
    snap_pending: AtomicBool,
    overlay_gen: AtomicU64,
    // Set while the final transcription waits; with abort_previews a running preview stops at its next step.
    final_pending: AtomicBool,
    // The recording whose early pieces still count; 0 when there is none.
    early_wanted: AtomicU64,
    /// Milliseconds per 30 s window of the loaded model's last two full passes; 0 before any.
    pass_ms: AtomicU64,
    prev_pass_ms: AtomicU64,
    /// Live text is held back because passes here are too slow; shown under the setting.
    pub previews_paused: AtomicBool,
    pub update: Mutex<Option<crate::update::UpdateInfo>>,
    pub note: Mutex<Option<crate::notes::session::Running>>,
    /// True while the pill shows Notes, so the note's microphone level drives it.
    pub notes_pill: AtomicBool,
    /// A dictation holds the microphone.
    pub dictating: AtomicBool,
    /// The setup microphone test holds the microphone.
    pub mic_check: AtomicBool,
    /// Set on the first start of a new version; the main window takes it once.
    pub update_notice: AtomicBool,
    /// Screen the pill was last placed on, so it can follow focus while recording.
    pill_screen: Mutex<Option<String>>,
    /// The microphone has delivered a level above digital silence in this recording.
    mic_heard: AtomicBool,
    /// When the microphone finished opening for this recording; 0 while none is open.
    mic_opened_ms: AtomicU64,
}

impl Shared {
    pub fn config(&self) -> Config {
        lock(&self.config).clone()
    }

    /// For changes made in a window, which shows the error and the setting as it was.
    pub fn try_update_config(&self, f: impl FnOnce(&mut Config)) -> Result<Config, String> {
        change_or_undo(&mut lock(&self.config), &paths::config_path(), f)
    }

    /// A change that cannot be saved still holds until the app quits.
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> Config {
        let mut guard = lock(&self.config);
        // The failure is in the log already.
        let _ = change_and_save(&mut guard, &paths::config_path(), f);
        guard.clone()
    }
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // A panic elsewhere must not take the whole app down with a poisoned lock.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn run() -> Result<(), String> {
    paths::ensure_dirs().map_err(|e| format!("cannot create the app data folder: {e}"))?;
    // A second launch (Spotlight, login item, terminal) asks the running copy to show itself and quits.
    let (lock, unclean, took_over) = match crate::instance::claim(&paths::data_dir()) {
        crate::instance::Claim::Other => {
            println!("local-stt is already running; showing its window.");
            return Ok(());
        }
        crate::instance::Claim::Owner {
            lock,
            unclean,
            took_over,
        } => (lock, unclean, took_over),
    };
    crate::install::finish_pending_reinstall();
    let cfg = config::load(&paths::config_path());
    output::detach_own_console();
    diag::set_enabled(cfg.diagnostic_log);
    crate::datamove::log_outcome();
    diag::install_panic_hook();
    diag::capture_stderr();
    diag::log(&format!(
        "start: local-stt {} on {} {}{}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if crate::demo::active() { " (demo)" } else { "" }
    ));
    if unclean {
        diag::log("the previous run did not quit normally (crash or forced quit)");
    }
    if !cfg.use_gpu {
        crate::engine::keep_off_gpu();
    }
    if cfg!(windows) {
        diag::log(&match crate::power::stay_fast() {
            Ok(()) => "power throttling: opted out".to_string(),
            Err(e) => format!("power throttling opt-out failed: {e}"),
        });
    }
    // A note cut short by a crash or quit is saved with what reached disk.
    let (smart, english) = (cfg.smart_format, english_output(&cfg));
    std::thread::spawn(move || {
        let recovered = crate::notes::recover(smart, english);
        if recovered > 0 {
            diag::log(&format!(
                "notes recovered after an unfinished run: {recovered}"
            ));
        }
        // After recovery, so a note cut short is saved before its age is judged.
        crate::config::run_retention(now_ms());
    });
    let hardware = if crate::demo::active() {
        crate::demo::sample_hardware()
    } else {
        hwprobe::probe(&paths::data_dir())
    };
    if cfg!(windows) && !crate::demo::active() {
        diag::log(if hardware.gpu_accel {
            "speech engine: GPU (Vulkan)"
        } else {
            "speech engine: CPU"
        });
    }
    if !hardware.cpu_missing.is_empty() {
        diag::log(&format!(
            "processor lacks {}; speech cannot run here",
            hardware.cpu_missing.join(", ")
        ));
    }
    diag::log(&format!("power: {}", crate::power::supply().describe()));
    let (worker_tx, worker_rx) = mpsc::channel::<Job>();
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<Msg>();
    let shared = Arc::new(Shared {
        config: Mutex::new(cfg),
        hardware,
        hook: Mutex::new(None),
        worker: Mutex::new(worker_tx),
        ctrl: Mutex::new(ctrl_tx),
        downloading: Mutex::new(None),
        active_model: Mutex::new(None),
        summary_downloading: Mutex::new(None),
        summarizing: Mutex::new(None),
        capture_slot: Mutex::new(None),
        target_app: Mutex::new(None),
        moving_by_code: AtomicBool::new(false),
        last_user_move_ms: AtomicU64::new(0),
        snap_pending: AtomicBool::new(false),
        overlay_gen: AtomicU64::new(0),
        final_pending: AtomicBool::new(false),
        early_wanted: AtomicU64::new(0),
        pass_ms: AtomicU64::new(0),
        prev_pass_ms: AtomicU64::new(0),
        previews_paused: AtomicBool::new(false),
        update: Mutex::new(None),
        note: Mutex::new(None),
        notes_pill: AtomicBool::new(false),
        dictating: AtomicBool::new(false),
        mic_check: AtomicBool::new(false),
        update_notice: AtomicBool::new(false),
        pill_screen: Mutex::new(None),
        mic_heard: AtomicBool::new(false),
        mic_opened_ms: AtomicU64::new(0),
    });
    note_version(&shared, took_over);

    let app = tauri::Builder::default()
        .manage(shared.clone())
        .invoke_handler(tauri::generate_handler![
            crate::commands::get_state,
            crate::commands::set_config,
            crate::commands::start_hotkey_capture,
            crate::commands::cancel_hotkey_capture,
            crate::commands::choose_model,
            crate::commands::open_model_page,
            crate::commands::delete_model,
            crate::commands::choose_summary_model,
            crate::commands::open_summary_model_page,
            crate::commands::delete_summary_model,
            crate::commands::summarize_note,
            crate::commands::cancel_download,
            crate::commands::cancel_summary,
            crate::commands::get_history,
            crate::commands::clear_history,
            crate::commands::delete_history,
            crate::commands::learned_words,
            crate::commands::forget_learned_word,
            crate::commands::count_older_than,
            crate::commands::get_insights,
            crate::commands::reset_insights,
            crate::commands::check_microphone,
            crate::commands::export_diagnostics,
            crate::commands::reveal_diagnostics,
            crate::commands::list_notes,
            crate::commands::get_note,
            crate::commands::start_note,
            crate::commands::toast_start_note,
            crate::commands::toast_dismiss,
            crate::commands::toast_stop_note,
            crate::commands::request_screen_access,
            crate::commands::stop_note,
            crate::commands::set_note_mic_muted,
            crate::commands::rename_note,
            crate::commands::set_note_folder,
            crate::commands::rename_speaker,
            crate::commands::delete_notes,
            crate::commands::open_accessibility_settings,
            crate::commands::open_keyboard_settings,
            crate::commands::reinstall_app,
            crate::commands::reset_overlay_position,
            crate::commands::move_overlay,
            crate::commands::copy_text,
            crate::commands::install_app,
            crate::commands::check_for_updates,
            crate::commands::install_update,
            crate::commands::skip_update,
            crate::commands::open_release_notes,
            crate::commands::take_update_notice,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            build_tray(&handle)?;
            create_overlay(&handle)?;
            create_live(&handle)?;
            spawn_worker(handle.clone(), worker_rx);
            spawn_controller(handle.clone(), ctrl_rx);
            if crate::demo::active() {
                // The tour starts no keyboard hook, download, update check, recording or paste on its own.
                crate::demo::spawn(handle.clone());
            } else {
                start_hotkey(&handle);
                first_run_or_load(&handle);
                spawn_update_checker(handle.clone());
                crate::meeting::toast::create(&handle)?;
                crate::meeting::toast::watch(handle.clone());
            }
            // LOCAL_STT_EXIT_AFTER_MS lets CI and smoke tests exercise a full start and a clean quit.
            if let Some(ms) = std::env::var("LOCAL_STT_EXIT_AFTER_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
            {
                let quitter = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    quitter.exit(0);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|e| format!("cannot start the app: {e}"))?;

    app.run(move |app, event| match event {
        // Closing the main window must not quit a menu-bar app.
        RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
        // Opening the app again (Spotlight, Finder, `local-stt` in a terminal) shows its window.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        RunEvent::Exit => {
            if crate::notes::session::active(app).is_some() {
                diag::log("quit during a note; it is saved at the next start");
            }
            diag::log("quit");
            stop_downloads(app);
            crate::engine::abort_llm(true);
            shutdown_engine(app);
            crate::instance::release(&lock);
            crate::demo::cleanup();
        }
        _ => {}
    });
    Ok(())
}

/// Kills curl before the process exits, or it runs on and the next start finds a damaged part file.
fn stop_downloads(app: &AppHandle) {
    crate::download::stop_all();
    let s = shared(app);
    let idle = || lock(&s.downloading).is_none() && lock(&s.summary_downloading).is_none();
    if !wait_bounded(
        Duration::from_millis(1_500),
        Duration::from_millis(50),
        idle,
    ) {
        diag::log("quit while a download was still stopping");
    }
}

/// Polls `done` until it holds or `limit` passes; true when it held in time.
fn wait_bounded(limit: Duration, step: Duration, done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while !done() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(step);
    }
    true
}

fn shared(app: &AppHandle) -> Arc<Shared> {
    app.state::<Arc<Shared>>().inner().clone()
}

// An available update is a quiet menu item, never a pop-up over the user's work.
fn tray_menu(
    app: &AppHandle,
    update: Option<&str>,
    note_running: bool,
    has_last: bool,
) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(app, "open", "Open local-stt", true, None::<&str>)?;
    let note = if note_running {
        MenuItem::with_id(app, "note-stop", "Stop Notes", true, None::<&str>)?
    } else {
        MenuItem::with_id(app, "note-start", "New Note", true, None::<&str>)?
    };
    // The labels name no words, so the menu never shows what was dictated.
    let copy = MenuItem::with_id(
        app,
        "copy-last",
        "Copy Last Dictation",
        has_last,
        None::<&str>,
    )?;
    let paste = MenuItem::with_id(
        app,
        "paste-last",
        "Paste Last Dictation",
        has_last,
        None::<&str>,
    )?;
    let check = MenuItem::with_id(app, "check", "Check for Updates...", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit local-stt", true, None::<&str>)?;
    match update {
        Some(version) => {
            let label = format!("Update to {version}...");
            let install = MenuItem::with_id(app, "update", label, true, None::<&str>)?;
            let sep_top = PredefinedMenuItem::separator(app)?;
            Menu::with_items(
                app,
                &[
                    &install, &sep_top, &open, &note, &copy, &paste, &check, &sep, &quit,
                ],
            )
        }
        None => Menu::with_items(app, &[&open, &note, &copy, &paste, &check, &sep, &quit]),
    }
}

pub fn refresh_update_menu(app: &AppHandle) {
    let s = shared(app);
    let cfg = s.config();
    let offer = lock(&s.update)
        .as_ref()
        .filter(|u| u.available && u.latest != cfg.skip_update)
        .and_then(|u| u.latest.clone());
    let running = lock(&s.note).is_some();
    let has_last = last_dictation(&cfg).is_some();
    if let (Some(tray), Ok(menu)) = (
        app.tray_by_id("tray"),
        tray_menu(app, offer.as_deref(), running, has_last),
    ) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// The newest dictation that has words; a failed one is saved empty.
fn newest_copyable(entries: &[history::Entry]) -> Option<&history::Entry> {
    entries.iter().find(|e| e.ok && !e.text.is_empty())
}

/// The newest saved dictation, none when History is off or empty.
fn last_dictation(cfg: &Config) -> Option<history::Entry> {
    if !cfg.save_history {
        return None;
    }
    let entries = history::read_newest_first(&paths::history_path(), LAST_LOOKBACK).ok()?;
    newest_copyable(&entries).cloned()
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(
        app,
        None,
        false,
        last_dictation(&shared(app).config()).is_some(),
    )?;
    TrayIconBuilder::with_id("tray")
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip(tray_tooltip(&shared(app)))
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "quit" => app.exit(0),
            "update" => {
                show_main(app);
                let _ = app.emit("show-update", ());
            }
            "check" => check_updates_now(app.clone(), true),
            "note-start" => {
                show_main(app);
                let _ = app.emit("show-tab", json!({ "tab": "notes", "newNote": true }));
            }
            "note-stop" => {
                let _ = crate::notes::session::stop(app);
            }
            "copy-last" => run_last_dictation(app.clone(), LastAction::Copy),
            "paste-last" => run_last_dictation(app.clone(), LastAction::Paste),
            _ => {}
        })
        .build(app)?;
    // The enabled state follows History, which changes from the window, a dictation or Settings.
    let listener = app.clone();
    app.listen("history-changed", move |_| {
        let app = listener.clone();
        std::thread::spawn(move || refresh_update_menu(&app));
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum LastAction {
    Copy,
    Paste,
    CopyForPaste,
}

// Waits for the tray menu to close and the previous window to take focus back.
const MENU_CLOSE_MS: u64 = 300;

// Off the menu thread: a paste waits for focus and a clipboard write can be busy.
fn run_last_dictation(app: AppHandle, action: LastAction) {
    std::thread::spawn(move || {
        let s = shared(&app);
        // The pill and the clipboard belong to the dictation under way.
        if s.dictating.load(Ordering::SeqCst) || s.final_pending.load(Ordering::SeqCst) {
            diag::log("tray copy or paste skipped: a dictation is under way");
            return;
        }
        let cfg = s.config();
        let Some(entry) = last_dictation(&cfg) else {
            show_overlay(&app, "warning", "No saved dictation", None);
            hide_overlay_after(&app, 3_000);
            return;
        };
        // Windows leaves focus on our hidden tray window after the menu, so a paste there would land nowhere.
        let action = if cfg!(windows) && action == LastAction::Paste {
            LastAction::CopyForPaste
        } else {
            action
        };
        match action {
            LastAction::Copy | LastAction::CopyForPaste => {
                match clipboard::write_private_retrying(&entry.text) {
                    Ok(()) => {
                        diag::log("last dictation copied from the menu");
                        let (label, ms) = if action == LastAction::CopyForPaste {
                            ("Copied. Press Ctrl+V to paste", 3_000)
                        } else {
                            ("Copied", 700)
                        };
                        show_overlay(&app, "done", label, None);
                        hide_overlay_after(&app, ms);
                    }
                    Err(e) => {
                        diag::log(&format!("clipboard write failed: {e}"));
                        fail(&app, "Copy failed. Try again", cfg.sounds);
                    }
                }
            }
            LastAction::Paste => {
                std::thread::sleep(Duration::from_millis(MENU_CLOSE_MS));
                // Choosing Paste is a request to paste, whatever the automatic paste setting says.
                let mut cfg = cfg;
                cfg.paste = true;
                match write_and_paste(&cfg, &entry.text, false, false) {
                    Ok(done) => {
                        diag::log("last dictation pasted from the menu");
                        show_paste_result(&app, &cfg, done, false);
                    }
                    Err(e) => {
                        diag::log(&format!("clipboard write failed: {e}"));
                        fail(&app, "Copy failed. Try again", cfg.sounds);
                    }
                }
            }
        }
    });
}

fn tray_tooltip(shared: &Shared) -> String {
    let cfg = shared.config();
    match cfg.toggle_hotkey.as_ref() {
        Some(t) => format!(
            "local-stt: hold {} to dictate, {} for hands-free",
            hotkey::display(&cfg.hotkey),
            hotkey::display(t)
        ),
        None => format!(
            "local-stt: hold {} to dictate",
            hotkey::display(&cfg.hotkey)
        ),
    }
}

pub fn refresh_tray(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(tray_tooltip(&shared(app))));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("main.html".into()))
        .title("local-stt")
        .inner_size(760.0, 580.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .build();
    if let Ok(w) = built {
        apply_appearance(app);
        let _ = w.set_focus();
    }
}

/// The window's own chrome (title bar, scroll bars) follows the Appearance setting like its page does.
pub fn apply_appearance(app: &AppHandle) {
    let theme = match shared(app).config().appearance {
        crate::config::Appearance::System => None,
        crate::config::Appearance::Light => Some(tauri::Theme::Light),
        crate::config::Appearance::Dark => Some(tauri::Theme::Dark),
    };
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.set_theme(theme);
    }
}

// ---------- overlay window ----------

fn pill_size(theme: Theme) -> (f64, f64) {
    match theme {
        Theme::Pill => (220.0, 44.0),
        Theme::Waveform => (260.0, 44.0),
        Theme::Minimal => (44.0, 44.0),
    }
}

fn create_overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let theme = shared(app).config().theme;
    let (w, h) = pill_size(theme);
    let builder = WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App("overlay.html".into()))
        .title("local-stt recording")
        .inner_size(w, h)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        // Windows draws a square frame for a shadowed borderless window; the page draws its own shadow there.
        .shadow(cfg!(target_os = "macos"))
        .visible_on_all_workspaces(true)
        // Created hidden and never focusable, so showing it cannot steal focus from the user's app.
        .visible(false)
        .focused(false)
        .focusable(false);
    // The demo draws the pill solid, so a screenshot never shows what sits behind the glass.
    #[cfg(target_os = "macos")]
    let builder = if crate::demo::active() {
        builder
    } else {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        builder.effects(
            EffectsBuilder::new()
                .effects([Effect::LiquidGlassRegular, Effect::HudWindow])
                .state(EffectState::Active)
                .radius(22.0)
                .build(),
        )
    };
    let window = builder.build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Moved(_) = event {
            on_overlay_moved(&handle);
        }
    });
    Ok(window)
}

fn create_live(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, LIVE, WebviewUrl::App("live.html".into()))
        .title("local-stt live text")
        .inner_size(LIVE_SIZE.0, LIVE_SIZE.1)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(cfg!(target_os = "macos"))
        .visible_on_all_workspaces(true)
        .visible(false)
        .focused(false)
        .focusable(false);
    // The demo draws the pill solid, so a screenshot never shows what sits behind the glass.
    #[cfg(target_os = "macos")]
    let builder = if crate::demo::active() {
        builder
    } else {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        builder.effects(
            EffectsBuilder::new()
                .effects([Effect::LiquidGlassRegular, Effect::HudWindow])
                .state(EffectState::Active)
                .radius(22.0)
                .build(),
        )
    };
    builder.build()
}

// Puts the live popover next to the pill in the same desktop units the pill uses.
fn place_live(
    app: &AppHandle,
    screen: &Screen,
    pill: (f64, f64),
    pill_size: (f64, f64),
    scale: f64,
) {
    let Some(win) = app.get_webview_window(LIVE) else {
        return;
    };
    let live_size = if cfg!(target_os = "macos") {
        LIVE_SIZE
    } else {
        (LIVE_SIZE.0 * scale, LIVE_SIZE.1 * scale)
    };
    let (pos, below) = overlay::live_pos(screen, pill, pill_size, live_size);
    let _ = win.set_size(tauri::LogicalSize::new(LIVE_SIZE.0, LIVE_SIZE.1));
    if cfg!(target_os = "macos") {
        let _ = win.set_position(tauri::LogicalPosition::new(pos.0, pos.1));
    } else {
        let _ = win.set_position(tauri::PhysicalPosition::new(
            pos.0.round() as i32,
            pos.1.round() as i32,
        ));
    }
    let _ = app.emit("live-place", json!({ "below": below }));
}

fn hide_live(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LIVE) {
        let _ = win.hide();
    }
}

fn units_scale(scale: f64) -> f64 {
    // macOS desktop coordinates are points; Windows uses physical pixels.
    if cfg!(target_os = "macos") {
        scale
    } else {
        1.0
    }
}

pub(crate) fn screens(app: &AppHandle) -> Vec<(Screen, f64)> {
    let monitors = app.available_monitors().unwrap_or_default();
    let mut out = Vec::new();
    for (i, m) in monitors.iter().enumerate() {
        let wa = m.work_area();
        let s = units_scale(m.scale_factor());
        let name = m
            .name()
            .cloned()
            .unwrap_or_else(|| format!("display-{}", i + 1));
        let screen = Screen {
            name,
            x: wa.position.x as f64 / s,
            y: wa.position.y as f64 / s,
            w: wa.size.width as f64 / s,
            h: wa.size.height as f64 / s,
        };
        out.push((screen, m.scale_factor()));
    }
    out
}

fn pointer(app: &AppHandle) -> (f64, f64) {
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| units_scale(m.scale_factor()))
        .unwrap_or(1.0);
    app.cursor_position()
        .map(|p| (p.x / scale, p.y / scale))
        .unwrap_or((0.0, 0.0))
}

fn size_in_units(theme: Theme, monitor_scale: f64) -> (f64, f64) {
    let (w, h) = pill_size(theme);
    if cfg!(target_os = "macos") {
        (w, h)
    } else {
        (w * monitor_scale, h * monitor_scale)
    }
}

fn set_overlay_pos(app: &AppHandle, win: &WebviewWindow, pos: (f64, f64)) {
    let s = shared(app);
    s.moving_by_code.store(true, Ordering::SeqCst);
    if cfg!(target_os = "macos") {
        let _ = win.set_position(tauri::LogicalPosition::new(pos.0, pos.1));
    } else {
        let _ = win.set_position(tauri::PhysicalPosition::new(
            pos.0.round() as i32,
            pos.1.round() as i32,
        ));
    }
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        shared(&app2).moving_by_code.store(false, Ordering::SeqCst);
    });
}

// The pill shows on the screen being typed into; the pointer stands in when no window has focus.
pub(crate) fn focus_point(app: &AppHandle, screens: &[Screen]) -> (f64, f64) {
    crate::focus::window_centre()
        .filter(|p| overlay::on_screen(screens, *p))
        .unwrap_or_else(|| pointer(app))
}

fn place_overlay(app: &AppHandle, win: &WebviewWindow) {
    let cfg = shared(app).config();
    let list = screens(app);
    let plain: Vec<Screen> = list.iter().map(|(s, _)| s.clone()).collect();
    let focus = focus_point(app, &plain);
    let focus_screen = overlay::screen_for_point(&plain, focus);
    *lock(&shared(app).pill_screen) = focus_screen.map(|s| s.name.clone());
    let target_scale = focus_screen
        .and_then(|s| list.iter().find(|(x, _)| x.name == s.name))
        .map(|(_, scale)| *scale)
        .unwrap_or(1.0);
    let size = size_in_units(cfg.theme, target_scale);
    let (lw, lh) = pill_size(cfg.theme);
    let _ = win.set_size(tauri::LogicalSize::new(lw, lh));
    let pos = overlay::resolve(&plain, cfg.overlay_pos.as_ref(), focus, size);
    set_overlay_pos(app, win, pos);
    let centre = (pos.0 + size.0 / 2.0, pos.1 + size.1 / 2.0);
    if let Some(screen) = overlay::screen_for_point(&plain, centre).cloned() {
        place_live(app, &screen, pos, size, target_scale);
    }
}

// Moves the pill when focus moves to another screen; a drag on the same screen is left alone.
fn follow_focus(app: &AppHandle) {
    let Some(win) = app.get_webview_window(OVERLAY) else {
        return;
    };
    if !win.is_visible().unwrap_or(false) {
        return;
    }
    let plain: Vec<Screen> = screens(app).into_iter().map(|(s, _)| s).collect();
    let focus = focus_point(app, &plain);
    let Some(target) = overlay::screen_for_point(&plain, focus) else {
        return;
    };
    if lock(&shared(app).pill_screen).as_deref() != Some(target.name.as_str()) {
        place_overlay(app, &win);
    }
}

pub fn show_overlay(app: &AppHandle, state: &str, label: &str, started_at_ms: Option<u64>) {
    // The model shows only while it is in use: listening and transcribing.
    let model = matches!(state, "recording" | "notes" | "transcribing")
        .then(|| *lock(&shared(app).active_model))
        .flatten()
        .map(|id| models::info(id).label);
    show_pill(app, state, label, started_at_ms, model, true);
}

/// `show_overlay` with the model line given, and live text only when `live` allows it.
pub(crate) fn show_pill(
    app: &AppHandle,
    state: &str,
    label: &str,
    started_at_ms: Option<u64>,
    model: Option<&str>,
    live: bool,
) {
    let s = shared(app);
    let cfg = s.config();
    if !cfg.show_overlay && state != "positioning" {
        return;
    }
    let Some(win) = app.get_webview_window(OVERLAY) else {
        return;
    };
    // Any pending hide from an earlier state is now stale.
    s.overlay_gen.fetch_add(1, Ordering::SeqCst);
    s.notes_pill.store(state == "notes", Ordering::SeqCst);
    if !win.is_visible().unwrap_or(false) {
        place_overlay(app, &win);
    }
    let _ = app.emit("overlay-theme", theme_payload(&cfg));
    let _ = app.emit(
        "overlay-state",
        json!({ "state": state, "label": label, "startedAtMs": started_at_ms, "model": model }),
    );
    let _ = win.show();
    let live_wanted = live
        && cfg.live_transcription
        && matches!(state, "recording" | "transcribing")
        && previews_fit(app);
    if live_wanted {
        if let Some(popover) = app.get_webview_window(LIVE) {
            let _ = popover.show();
        }
    } else {
        hide_live(app);
    }
}

/// The pill's Notes state: red dot and the note's timer, shown whenever no dictation needs the pill.
pub fn show_notes_pill(app: &AppHandle) {
    if let Some((_, started)) = crate::notes::session::active(app) {
        show_overlay(app, "notes", "Notes", Some(started));
    }
}

pub fn hide_overlay_after(app: &AppHandle, delay_ms: u64) {
    let generation = shared(app).overlay_gen.load(Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        if shared(&app).overlay_gen.load(Ordering::SeqCst) != generation {
            return;
        }
        // During a note the pill goes back to Notes instead of away.
        if crate::notes::session::active(&app).is_some() {
            show_notes_pill(&app);
            return;
        }
        if let Some(win) = app.get_webview_window(OVERLAY) {
            // The page cannot see a native hide, and would keep drawing its level and timer.
            let _ = app.emit("overlay-hidden", ());
            let _ = win.hide();
        }
        hide_live(&app);
    });
}

fn theme_payload(cfg: &Config) -> serde_json::Value {
    // Windows gets no native glass on a borderless capsule, so the page draws an opaque one.
    json!({ "theme": cfg.theme, "reducedMotion": false, "solid": cfg!(windows) || crate::demo::active() })
}

fn on_overlay_moved(app: &AppHandle) {
    let s = shared(app);
    if s.moving_by_code.load(Ordering::SeqCst) {
        return;
    }
    s.last_user_move_ms.store(now_ms(), Ordering::SeqCst);
    if s.snap_pending.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let s = shared(&app);
        // Wait for 250 ms without movement, so a drag in progress is never fought.
        loop {
            std::thread::sleep(Duration::from_millis(60));
            if now_ms().saturating_sub(s.last_user_move_ms.load(Ordering::SeqCst)) >= 250 {
                break;
            }
        }
        s.snap_pending.store(false, Ordering::SeqCst);
        snap_and_save(&app);
    });
}

fn snap_and_save(app: &AppHandle) {
    let Some(win) = app.get_webview_window(OVERLAY) else {
        return;
    };
    let Ok(phys) = win.outer_position() else {
        return;
    };
    let win_scale = win.scale_factor().unwrap_or(1.0);
    let u = units_scale(win_scale);
    let from = (phys.x as f64 / u, phys.y as f64 / u);
    let list = screens(app);
    let plain: Vec<Screen> = list.iter().map(|(s, _)| s.clone()).collect();
    let theme = shared(app).config().theme;
    let size = size_in_units(theme, win_scale);
    let center = (from.0 + size.0 / 2.0, from.1 + size.1 / 2.0);
    let Some(screen) = overlay::screen_for_point(&plain, center).cloned() else {
        return;
    };
    let to = overlay::snap(&screen, from, size);
    animate_to(app, &win, from, to);
    place_live(app, &screen, to, size, win_scale);
    shared(app).update_config(|c| {
        c.overlay_pos = Some(OverlayPos {
            monitor: screen.name.clone(),
            x: to.0,
            y: to.1,
        })
    });
}

fn animate_to(app: &AppHandle, win: &WebviewWindow, from: (f64, f64), to: (f64, f64)) {
    if (from.0 - to.0).abs() < 0.5 && (from.1 - to.1).abs() < 0.5 {
        return;
    }
    let frames = (overlay::SPRING_RESPONSE_S * 60.0 * 1.25) as u32;
    for i in 1..=frames {
        let t = i as f64 / 60.0;
        let p = (
            overlay::spring(from.0, to.0, t),
            overlay::spring(from.1, to.1, t),
        );
        set_overlay_pos(app, win, p);
        std::thread::sleep(Duration::from_millis(16));
    }
    set_overlay_pos(app, win, to);
}

// ---------- hotkey ----------

fn start_hotkey(app: &AppHandle) {
    let prompt = should_prompt(app);
    let allowed = hotkey::accessibility_ok(prompt);
    diag::log(&format!(
        "accessibility: {}{}",
        if allowed { "allowed" } else { "not allowed" },
        if prompt && !allowed {
            " (system prompt shown)"
        } else {
            ""
        }
    ));
    install_hook(app);
    if !allowed {
        set_tray_problem(app, "allow Accessibility in System Settings");
    }
    if cfg!(target_os = "macos") {
        watch_accessibility(app.clone(), allowed);
        watch_fn_key(app.clone());
    }
}

/// True when the push-to-talk or hands-free shortcut holds Fn.
pub(crate) fn fn_shortcut(cfg: &Config) -> bool {
    hotkey::uses_fn(&cfg.hotkey) || cfg.toggle_hotkey.as_ref().is_some_and(hotkey::uses_fn)
}

// The Globe key or a system shortcut can take local-stt's shortcut at any time; the window shows a fix while one does.
fn watch_fn_key(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last = None;
        let mut last_clashes = Vec::new();
        loop {
            let cfg = shared(&app).config();
            let conflict = fn_shortcut(&cfg) && hotkey::globe_switches_input();
            if last != Some(conflict) {
                if conflict || last.is_some() {
                    diag::log(if conflict {
                        "fn key: the Globe key switches keyboard language; Fn shortcuts may not work"
                    } else {
                        "fn key: no longer switches keyboard language"
                    });
                }
                let _ = app.emit("fn-key-conflict", conflict);
                last = Some(conflict);
            }
            let clashes = hotkey::shortcut_clashes(&cfg.hotkey, cfg.toggle_hotkey.as_ref());
            if clashes != last_clashes {
                for c in &clashes {
                    diag::log(&format!(
                        "shortcut: the {} shortcut is also the system's for {}",
                        c.slot, c.with
                    ));
                }
                let _ = app.emit("shortcut-clashes", &clashes);
                last_clashes = clashes;
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

// The system prompt shows once per build, not at every start; Settings explains the rest.
// LOCAL_STT_NO_PERMISSION_PROMPTS lets developers and CI start the app without a system dialog.
fn should_prompt(app: &AppHandle) -> bool {
    if std::env::var_os("LOCAL_STT_NO_PERMISSION_PROMPTS").is_some() {
        return false;
    }
    let build = build_fingerprint();
    let s = shared(app);
    if s.config().accessibility_prompted.as_deref() == Some(build.as_str()) {
        return false;
    }
    s.update_config(|c| c.accessibility_prompted = Some(build));
    true
}

// Version plus the binary's size and time: changes with every build macOS treats as a new app.
fn build_fingerprint() -> String {
    let meta = std::env::current_exe().and_then(std::fs::metadata);
    let (len, secs) = meta.map_or((0, 0), |m| {
        let secs = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        (m.len(), secs)
    });
    format!("{}-{len}-{secs}", env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TrustChange {
    Same,
    Lost,
    Gained,
}

// Without the permission a tap that can hold keys back may freeze the keyboard, so only an unchanged state keeps it.
fn keeps_hook(change: TrustChange) -> bool {
    change == TrustChange::Same
}

fn trust_change(was: bool, now: bool) -> TrustChange {
    match (was, now) {
        (true, false) => TrustChange::Lost,
        (false, true) => TrustChange::Gained,
        _ => TrustChange::Same,
    }
}

// Watched for the whole session: a grant takes effect at once, and a revoke shows as a problem instead of a dead shortcut.
fn watch_accessibility(app: AppHandle, mut trusted: bool) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        let now = hotkey::accessibility_ok(false);
        let change = trust_change(trusted, now);
        if !keeps_hook(change) {
            drop(lock(&shared(&app).hook).take());
        }
        match change {
            TrustChange::Gained => {
                diag::log("accessibility: allowed now; keyboard hook restarted");
                install_hook(&app);
                refresh_tray(&app);
                let _ = app.emit("permissions-changed", true);
            }
            TrustChange::Lost => {
                diag::log("accessibility: no longer allowed; keyboard hook removed");
                let _ = lock(&shared(&app).ctrl).send(Msg::KeysLost);
                set_tray_problem(&app, "allow Accessibility in System Settings");
                let _ = app.emit("permissions-changed", false);
            }
            TrustChange::Same => {}
        }
        trusted = now;
    });
}

fn install_hook(app: &AppHandle) {
    let s = shared(app);
    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    let cfg = s.config();
    match hotkey::start(cfg.hotkey, tx) {
        Ok(hook) => {
            diag::log("keyboard hook started");
            hook.set_toggle(cfg.toggle_hotkey);
            hook.set_edit(cfg.edit_hotkey);
            // A hook rebuilt mid-recording must still hold Esc back.
            hook.set_recording(s.dictating.load(Ordering::SeqCst));
            *lock(&s.hook) = Some(hook);
        }
        Err(e) => {
            diag::log(&format!("keyboard hook failed: {e}"));
            set_tray_problem(app, &format!("shortcut unavailable: {e}"));
        }
    }
    let ctrl = lock(&s.ctrl).clone();
    std::thread::spawn(move || {
        for ev in rx {
            if ctrl.send(Msg::Hotkey(ev)).is_err() {
                break;
            }
        }
    });
}

// The hook holds Esc back from the focused app only while a recorder is open.
fn set_dictating(app: &AppHandle, on: bool) {
    let s = shared(app);
    s.dictating.store(on, Ordering::SeqCst);
    if let Some(hook) = lock(&s.hook).as_ref() {
        hook.set_recording(on);
    };
}

fn set_tray_problem(app: &AppHandle, problem: &str) {
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(format!("local-stt: {problem}")));
    }
}

fn on_captured(app: &AppHandle, combo: hotkey::Combo) {
    let s = shared(app);
    if let Some(hook) = lock(&s.hook).as_ref() {
        hook.set_capture(false);
    }
    let slot = lock(&s.capture_slot).take().unwrap_or(Slot::Hold);
    let cfg = s.config();
    let set = |c: &mut Config| match slot {
        Slot::Hold => c.hotkey = combo.clone(),
        Slot::Toggle => c.toggle_hotkey = Some(combo.clone()),
        Slot::Edit => c.edit_hotkey = Some(combo.clone()),
    };
    let mut candidate = cfg.clone();
    set(&mut candidate);
    let checked = hotkey::validate(&combo).and_then(|()| {
        let hold_is_toggle = candidate
            .toggle_hotkey
            .as_ref()
            .is_some_and(|t| hotkey::same(t, &candidate.hotkey));
        if hold_is_toggle || config::edit_clash(&candidate).is_err() {
            return Err("That shortcut is already used for another mode.".to_string());
        }
        Ok(())
    });
    match checked {
        Ok(()) => {
            let cfg = match s.try_update_config(set) {
                Ok(cfg) => cfg,
                Err(e) => {
                    let message = format!("Couldn't save: {e}");
                    return emit_captured(app, slot, &s.config(), Some(message));
                }
            };
            if let Some(hook) = lock(&s.hook).as_ref() {
                hook.set_combo(cfg.hotkey.clone());
                hook.set_toggle(cfg.toggle_hotkey.clone());
                hook.set_edit(cfg.edit_hotkey.clone());
            }
            refresh_tray(app);
            emit_captured(app, slot, &cfg, None);
        }
        Err(e) => emit_captured(app, slot, &cfg, Some(e)),
    }
}

fn emit_captured(app: &AppHandle, slot: Slot, cfg: &Config, error: Option<String>) {
    let combo = match slot {
        Slot::Hold => Some(cfg.hotkey.clone()),
        Slot::Toggle => cfg.toggle_hotkey.clone(),
        Slot::Edit => cfg.edit_hotkey.clone(),
    };
    let display = combo.as_ref().map(hotkey::display);
    let slot_name = match slot {
        Slot::Hold => "hold",
        Slot::Toggle => "toggle",
        Slot::Edit => "edit",
    };
    let _ = app.emit(
        "hotkey-captured",
        json!({ "slot": slot_name, "combo": combo, "display": display, "error": error }),
    );
}

// ---------- controller ----------

fn spawn_controller(app: AppHandle, rx: Receiver<Msg>) {
    std::thread::spawn(move || {
        let mut machine = Machine::new();
        let mut recorder: Option<Recorder> = None;
        let mut partial_in_flight = false;
        let mut last_partial_ms = 0u64;
        let mut last_follow_ms = 0u64;
        let mut edit = crate::editvoice::Session::default();
        // When this recording showed the no-sound warning, and whether the pill went back to Recording.
        let mut mic_warned_at: Option<u64> = None;
        let mut mic_warning_cleared = false;
        loop {
            let msg = rx.recv_timeout(Duration::from_millis(200));
            let now = now_ms();
            if edit.tick(&app, now) {
                set_dictating(&app, false);
            }
            if crate::instance::take_show_request(&paths::data_dir()) {
                show_main(&app);
            }
            if machine.recording_since().is_none() {
                mic_warned_at = None;
                mic_warning_cleared = false;
            }
            if let (Some(r), Some(since)) = (recorder.as_mut(), machine.recording_since()) {
                let cfg = shared(&app).config();
                let early = &shared(&app).early_wanted;
                crate::ahead::send_next(
                    r,
                    early,
                    &lock(&shared(&app).worker),
                    transcribe_opts(&cfg),
                );
                let s = shared(&app);
                let opened = s.mic_opened_ms.load(Ordering::Relaxed);
                let heard = s.mic_heard.load(Ordering::Relaxed);
                let open_for = now.saturating_sub(opened);
                if mic_warning_due(open_for, opened != 0, heard, mic_warned_at.is_some()) {
                    mic_warned_at = Some(now);
                    diag::log("recording: the microphone has delivered no sound");
                    show_overlay(&app, "warning", "No sound from the microphone", None);
                } else if let Some(at) = mic_warned_at.filter(|_| !mic_warning_cleared) {
                    // The warning pill hides itself after 3 s; the recording goes on, so the pill comes back first.
                    if now.saturating_sub(at) >= MIC_WARNING_SHOW_MS {
                        mic_warning_cleared = true;
                        let label = if machine.is_hands_free() {
                            "Hands-free"
                        } else {
                            "Recording"
                        };
                        show_overlay(&app, "recording", label, Some(since));
                    }
                }
                if cfg.show_overlay && now.saturating_sub(last_follow_ms) >= FOLLOW_EVERY_MS {
                    last_follow_ms = now;
                    follow_focus(&app);
                }
                let due = now.saturating_sub(last_partial_ms) >= LIVE_EVERY_MS
                    && now.saturating_sub(since) >= 600;
                if cfg.live_transcription
                    && cfg.show_overlay
                    && !partial_in_flight
                    && due
                    && previews_fit(&app)
                {
                    last_partial_ms = now;
                    let pcm = r.snapshot_tail(LIVE_TAIL_SECS);
                    // Whisper invents words on silence, so quiet stretches never reach the popover.
                    if !audio::is_silent(&pcm, audio::SILENCE_RMS) {
                        let job = Job::Partial {
                            pcm,
                            opts: transcribe_opts(&cfg),
                            session: since,
                        };
                        partial_in_flight = lock(&shared(&app).worker).send(job).is_ok();
                    }
                }
            }
            if recorder.as_ref().is_some_and(Recorder::invalidated) {
                // A dead stream yields silence; stop at once, and keep only the speech heard before it died.
                diag::log("recording stopped: the microphone stream was lost");
                let action = match machine.on(Input::MicLost, now) {
                    // A recorder outliving its recording phase must still be torn down.
                    Action::None => Action::CancelRecording,
                    action => action,
                };
                apply(&app, action, &mut recorder, &mut machine, now);
                set_dictating(&app, recorder.is_some());
            }
            if let Some(since) = machine.recording_since() {
                if now.saturating_sub(since) >= MAX_RECORDING_MS {
                    let action = machine.on(Input::Timeout, now);
                    apply(&app, action, &mut recorder, &mut machine, now);
                    set_dictating(&app, recorder.is_some());
                }
            }
            // Before the message, so a second press after the window always starts afresh.
            let action = machine.on(Input::Tick, now);
            if action != Action::None {
                apply(&app, action, &mut recorder, &mut machine, now);
                set_dictating(&app, recorder.is_some());
            }
            match msg {
                Ok(Msg::Hotkey(HotkeyEvent::Captured(combo))) => on_captured(&app, combo),
                Ok(Msg::Hotkey(HotkeyEvent::Cancel))
                    if lock(&shared(&app).capture_slot).is_some() =>
                {
                    // Esc during shortcut capture ends the capture, not a recording.
                    let slot = lock(&shared(&app).capture_slot)
                        .take()
                        .unwrap_or(Slot::Hold);
                    let cfg = shared(&app).config();
                    emit_captured(&app, slot, &cfg, Some("Cancelled".to_string()));
                }
                Ok(Msg::Hotkey(HotkeyEvent::EditPressed)) => {
                    // A push-to-talk hold that grows into the edit combo hands its microphone over.
                    let held = if machine.is_recording() && !machine.is_hands_free() {
                        machine.on(Input::Cancel, now);
                        forget_early(&app);
                        recorder.take()
                    } else {
                        None
                    };
                    let mic_test = shared(&app).mic_check.load(Ordering::SeqCst);
                    edit.press(&app, held, machine.is_idle() && !mic_test, now);
                    set_dictating(&app, recorder.is_some() || edit.listening());
                }
                Ok(Msg::Hotkey(HotkeyEvent::EditReleased)) => {
                    edit.release(&app);
                    set_dictating(&app, recorder.is_some());
                }
                Ok(Msg::Hotkey(ev)) => {
                    let input = match ev {
                        HotkeyEvent::Pressed => Input::Pressed,
                        HotkeyEvent::Released => Input::Released,
                        HotkeyEvent::Interrupted => Input::Interrupted,
                        HotkeyEvent::Toggle => Input::Toggle,
                        HotkeyEvent::Cancel => {
                            edit.cancel(&app);
                            Input::Cancel
                        }
                        HotkeyEvent::Captured(_)
                        | HotkeyEvent::EditPressed
                        | HotkeyEvent::EditReleased => continue,
                    };
                    // During the setup microphone test a press would open a second stream on the same device.
                    let starts = matches!(input, Input::Pressed | Input::Toggle);
                    let busy = shared(&app).mic_check.load(Ordering::SeqCst) || edit.active();
                    if starts && busy {
                        continue;
                    }
                    machine.set_tap_latch(shared(&app).config().double_tap_hands_free);
                    let action = machine.on(input, now);
                    apply(&app, action, &mut recorder, &mut machine, now);
                    set_dictating(&app, recorder.is_some() || edit.listening());
                }
                Ok(Msg::KeysLost) => {
                    edit.cancel(&app);
                    let action = machine.on(Input::Timeout, now);
                    apply(&app, action, &mut recorder, &mut machine, now);
                    set_dictating(&app, recorder.is_some() || edit.listening());
                }
                Ok(Msg::Partial { session, text }) => {
                    partial_in_flight = false;
                    let current = machine.recording_since() == Some(session);
                    if let Some(text) = text.filter(|t| current && !t.trim().is_empty()) {
                        let cfg = shared(&app).config();
                        let formatted = cfg.smart_format && english_output(&cfg);
                        let _ =
                            app.emit("live-text", json!({ "text": text, "formatted": formatted }));
                    }
                }
                Ok(Msg::Done {
                    result,
                    duration_ms,
                    salvaged,
                }) => {
                    machine.on(Input::TranscribeDone, now);
                    deliver(&app, result, duration_ms, salvaged);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

fn apply(
    app: &AppHandle,
    action: Action,
    recorder: &mut Option<Recorder>,
    machine: &mut Machine,
    now: u64,
) {
    let cfg = shared(app).config();
    match action {
        Action::StartRecording => {
            // The next paste may land in the box being watched; it is not the user's fix.
            crate::learn::interrupt();
            // At the key press, before the pill or a slow microphone can change what is in front.
            *lock(&shared(app).target_app) = if cfg.app_insights {
                crate::focus::app_name()
            } else {
                None
            };
            if cfg.sounds {
                sound::play(sound::Cue::Start);
            }
            let level_app = app.clone();
            let last = Mutex::new(Instant::now() - Duration::from_secs(1));
            let on_level = Box::new(move |level: f32| {
                if heard_sound(level) {
                    shared(&level_app).mic_heard.store(true, Ordering::Relaxed);
                }
                let mut t = lock(&last);
                if t.elapsed() >= Duration::from_millis(33) {
                    *t = Instant::now();
                    let _ = level_app.emit("overlay-level", json!({ "level": level }));
                }
            });
            crate::engine::abort_previews(false);
            let _ = app.emit("live-reset", json!({}));
            // Paired with "recording started", this times a slow microphone (Bluetooth headsets).
            diag::log("recording: opening the microphone");
            let s = shared(app);
            s.mic_heard.store(false, Ordering::Relaxed);
            s.mic_opened_ms.store(0, Ordering::Relaxed);
            let opened = Instant::now();
            match Recorder::start(cfg.microphone.as_deref(), on_level) {
                Ok(r) => {
                    let steps = r.open_steps;
                    *recorder = Some(r);
                    s.mic_opened_ms.store(now_ms(), Ordering::Relaxed);
                    let label = if machine.is_hands_free() {
                        "Hands-free"
                    } else {
                        "Recording"
                    };
                    diag::log(&format!(
                        "recording started ({label}), microphone opened in {} ms (find, prepare, start: {steps:?})",
                        opened.elapsed().as_millis()
                    ));
                    show_overlay(app, "recording", label, Some(now));
                }
                Err(e) => {
                    // The message can name the chosen microphone, which stays out of the log.
                    let shown = match cfg.microphone.as_deref() {
                        Some(name) if !name.is_empty() => e.replace(name, "<microphone>"),
                        _ => e.clone(),
                    };
                    diag::log(&format!("recording could not start: {shown}"));
                    machine.on(Input::Cancel, now);
                    fail(app, mic_error_label(&e), cfg.sounds);
                }
            }
        }
        action @ (Action::StopAndTranscribe | Action::SalvageRecording) => {
            let lost = action == Action::SalvageRecording;
            let Some(r) = recorder.take() else {
                machine.on(Input::TranscribeDone, now);
                return;
            };
            if cfg.sounds && !lost {
                sound::play(sound::Cue::Stop);
            }
            let recording = r.id;
            let rec: Recording = r.stop();
            let rms = audio::rms(&rec.samples_16k);
            diag::log(&format!(
                "recording stopped: {:.1} s, level {}",
                rec.duration_ms as f64 / 1000.0,
                if rms > 0.0 {
                    format!("{:.0} dBFS", 20.0 * rms.log10())
                } else {
                    "silent".into()
                }
            ));
            let voiced = audio::voiced_ms(&rec.samples_16k, audio::SILENCE_RMS);
            if lost {
                if !crate::state::keep_after_loss(voiced) {
                    forget_early(app);
                    diag::log(&format!(
                        "microphone lost; {voiced} ms of speech is too little to keep"
                    ));
                    machine.on(Input::TranscribeDone, now);
                    fail(
                        app,
                        "Microphone disconnected. Recording stopped",
                        cfg.sounds,
                    );
                    return;
                }
                diag::log(&format!(
                    "microphone lost; transcribing the {voiced} ms of speech captured"
                ));
            } else {
                let silent = rec.samples_16k.is_empty()
                    || audio::is_silent(&rec.samples_16k, audio::SILENCE_RMS);
                if silent || !audio::has_enough_voice(&rec.samples_16k, audio::SILENCE_RMS) {
                    forget_early(app);
                    machine.on(Input::TranscribeDone, now);
                    if silent && crate::meeting::mic_blocked() {
                        diag::log("microphone blocked by Windows privacy settings");
                        fail(app, "Mic blocked in Windows privacy settings", cfg.sounds);
                    } else {
                        if !silent {
                            diag::log(&format!(
                                "recording held {voiced} ms of speech, too brief to transcribe"
                            ));
                        }
                        // A slow microphone that opened as the keys went up had no time to deliver a level.
                        let s = shared(app);
                        let open_for = now.saturating_sub(s.mic_opened_ms.load(Ordering::Relaxed));
                        let heard = open_for < crate::state::MIN_HOLD_MS
                            || s.mic_heard.load(Ordering::Relaxed);
                        fail(app, nothing_heard_label(heard), cfg.sounds);
                    }
                    return;
                }
            }
            let label = if lost {
                "Mic lost. Saving it"
            } else {
                "Transcribing"
            };
            show_overlay(app, "transcribing", label, None);
            let job = Job::Transcribe {
                pcm: rec.samples_16k,
                opts: transcribe_opts(&cfg),
                duration_ms: rec.duration_ms,
                queued: Instant::now(),
                salvaged: lost,
                recording,
            };
            shared(app).final_pending.store(true, Ordering::SeqCst);
            // Stop a preview already running, so the final pass starts at once.
            crate::engine::abort_previews(true);
            if lock(&shared(app).worker).send(job).is_err() {
                shared(app).final_pending.store(false, Ordering::SeqCst);
                machine.on(Input::TranscribeDone, now);
                fail(app, "Speech engine stopped", cfg.sounds);
            }
        }
        Action::CancelRecording => {
            if let Some(r) = recorder.take() {
                r.cancel();
                diag::log("recording cancelled");
            }
            forget_early(app);
            hide_overlay_after(app, 0);
        }
        Action::HandsFree => {
            show_overlay(app, "recording", "Hands-free", machine.recording_since());
        }
        Action::Busy => {
            if cfg.sounds {
                sound::play(sound::Cue::Error);
            }
            show_overlay(app, "transcribing", "Still transcribing", None);
        }
        Action::Idle | Action::None => {}
    }
}

fn forget_early(app: &AppHandle) {
    let s = shared(app);
    crate::ahead::forget(&s.early_wanted, &lock(&s.worker));
}

/// Translation always yields English; otherwise only an explicit English setting guarantees it.
pub(crate) fn english_output(cfg: &Config) -> bool {
    cfg.translate || cfg.language == "en"
}

/// Whether live text runs now; logs and tells the main window when that changes.
fn previews_fit(app: &AppHandle) -> bool {
    let s = shared(app);
    let ms = s.pass_ms.load(Ordering::SeqCst);
    let prev = s.prev_pass_ms.load(Ordering::SeqCst);
    let fit = crate::preview::worth_running(
        (ms > 0).then_some(ms),
        (prev > 0).then_some(prev),
        s.hardware.gpu_accel,
    );
    let was_paused = s.previews_paused.swap(!fit, Ordering::SeqCst);
    if was_paused == fit {
        diag::log(&match (fit, ms) {
            (true, _) => "live text on again".to_string(),
            (false, 0) => "live text paused until a pass is timed (no GPU)".to_string(),
            (false, ms) => format!("live text paused: {ms} ms per 30 s window"),
        });
        let _ = app.emit("live-paused", !fit);
    }
    fit
}

fn record_pass(app: &AppHandle, took: Duration, audio_ms: u64) {
    let took_ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
    let per_window = crate::preview::per_window_ms(took_ms, audio_ms);
    let s = shared(app);
    let last = s.pass_ms.swap(per_window, Ordering::SeqCst);
    s.prev_pass_ms.store(last, Ordering::SeqCst);
}

pub(crate) fn transcribe_opts(cfg: &Config) -> Opts {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
        .min(8);
    Opts {
        translate: cfg.translate,
        language: cfg.language.clone(),
        threads,
    }
}

pub(crate) fn fail(app: &AppHandle, message: &str, sounds: bool) {
    if sounds {
        sound::play(sound::Cue::Error);
    }
    show_overlay(app, "error", message, None);
    hide_overlay_after(app, 3_000);
}

fn deliver(app: &AppHandle, result: Result<String, String>, duration_ms: u64, salvaged: bool) {
    let s = shared(app);
    let cfg = s.config();
    let model = lock(&s.active_model)
        .map(model_name)
        .unwrap_or("-")
        .to_string();
    let spoken = Spoken {
        edits: cfg.spoken_commands,
        send: cfg.press_enter_to_send,
    };
    let rules = if cfg.learn_from_fixes {
        crate::learn::rules(&cfg.word_replacements)
    } else {
        cfg.word_replacements.clone()
    };
    let result = result
        .map(|t| finish_transcript(&t, cfg.smart_format, english_output(&cfg), &rules, spoken));
    let (text, press_enter) = match result {
        Ok(Some(t)) => t,
        Ok(None) => {
            diag::log("transcript held only fillers or punctuation");
            return fail(app, "No speech heard", cfg.sounds);
        }
        Err(e) => {
            diag::log(&format!("transcription failed: {e}"));
            record(&cfg, &model, "", duration_ms, false);
            return fail(app, &e, cfg.sounds);
        }
    };
    let done = match write_and_paste(&cfg, &text, salvaged, press_enter) {
        Ok(done) => done,
        Err(e) => {
            diag::log(&format!("clipboard write failed: {e}"));
            // The words are already transcribed; History is the only place left to keep them.
            let saved = record(&cfg, &model, &text, duration_ms, true);
            if saved {
                let _ = app.emit("history-changed", ());
            }
            return fail(app, copy_failed_label(saved), cfg.sounds);
        }
    };
    // A sent message leaves nothing to fix; the sound-alike and everyday-word checks are English.
    let watch = cfg.learn_from_fixes && english_output(&cfg) && cfg.paste;
    if watch && done.pasted && !press_enter {
        learn_after_paste(app, &text);
    }
    let recorded = record(&cfg, &model, &text, duration_ms, true);
    let _ = app.emit("history-changed", ());
    // Beside record(), not in it: insights keep counting when history is off.
    let count_words = cfg.word_insights && english_output(&cfg);
    let target = lock(&s.target_app).take().filter(|_| cfg.app_insights);
    crate::insights::record(
        &crate::localtime::now(),
        &text,
        duration_ms,
        count_words,
        target.as_deref(),
    );
    let _ = app.emit("insights-changed", ());
    show_paste_result(app, &cfg, done, salvaged);
    if cfg.save_history && !recorded {
        if done.pasted {
            show_overlay(app, "warning", "Done, but not saved to History", None);
            hide_overlay_after(app, 3_000);
        } else {
            // The pill already says why nothing was pasted, which matters more right now.
            let message =
                "The last dictation could not be saved to History. Check the free disk space.";
            let _ = app.emit("notice", json!({ "message": message }));
        }
    }
}

// Watches the box the paste went into, and learns there while the setting stays on.
fn learn_after_paste(app: &AppHandle, text: &str) {
    let check = app.clone();
    let still_on = move || shared(&check).config().learn_from_fixes;
    let teach = app.clone();
    let epoch = crate::learn::epoch();
    let learned = move |found: &[crate::learn::fixes::Fix]| {
        let own = shared(&teach).config().word_replacements;
        if crate::learn::teach(found, &own, epoch) {
            let _ = teach.emit("words-learned", ());
        }
    };
    crate::learn::after_paste(text, still_on, learned);
}

/// How the paste went after the text reached the clipboard.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PasteDone {
    pasted: bool,
    elevated_target: bool,
}

// Slow targets (Electron, remote desktop) read the clipboard late; the equality guard keeps a user copy safe.
const RESTORE_DELAY_MS: u64 = 1500;

// The clipboard saved before a run of quick pastes, so only the last paste of the run restores it.
static PENDING_RESTORE: Mutex<Option<(u64, clipboard::Saved)>> = Mutex::new(None);
static RESTORE_GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn restore_delay() -> Duration {
    Duration::from_millis(RESTORE_DELAY_MS)
}

/// The dictation path after the words are final: clipboard, paste keystroke, restore.
fn write_and_paste(
    cfg: &Config,
    text: &str,
    salvaged: bool,
    press_enter: bool,
) -> Result<PasteDone, String> {
    let previous = if cfg.restore_clipboard {
        // A restore still waiting holds the user's real clipboard; reading now would save our own last text.
        lock(&PENDING_RESTORE)
            .take()
            .map(|(_, saved)| saved)
            .or_else(clipboard::read_saved)
    } else {
        None
    };
    clipboard::write_private_retrying(text)?;
    let mut pasted = !cfg.paste;
    let mut elevated_target = false;
    if cfg.paste && !auto_paste_allowed(salvaged) {
        // The hotkey may still be held, and a paste then arrives with its modifiers.
        diag::log("copied; paste skipped (microphone was lost, keys may be held)");
    } else if cfg.paste {
        // Give the clipboard a beat to settle before the target app reads it.
        std::thread::sleep(Duration::from_millis(40));
        let sent = output::send_paste();
        let allowed = hotkey::accessibility_ok(false);
        elevated_target = matches!(sent, Err(output::PasteError::ElevatedTarget));
        pasted = sent.is_ok() && allowed;
        diag::log(&match (&sent, allowed) {
            (Ok(()), true) => "pasted".to_string(),
            (Ok(()), false) => "copied; paste blocked (Accessibility not allowed)".to_string(),
            (Err(output::PasteError::ElevatedTarget), _) => {
                "copied; paste skipped (focused window runs as administrator)".to_string()
            }
            (Err(e), _) => format!("copied; paste failed: {e}"),
        });
        if press_enter && pasted {
            // The target app reads the clipboard on Cmd+V/Ctrl+V; Return must land after that.
            std::thread::sleep(Duration::from_millis(120));
            diag::log(&match output::send_enter() {
                Ok(()) => "pressed enter".to_string(),
                Err(e) => format!("enter not pressed: {e}"),
            });
        }
    } else {
        diag::log("copied (paste is off)");
    }
    if let Some(prev) = previous.filter(|_| restore_after(cfg.paste, pasted)) {
        let gen = RESTORE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        *lock(&PENDING_RESTORE) = Some((gen, prev));
        let ours = text.to_string();
        std::thread::spawn(move || {
            std::thread::sleep(restore_delay());
            let mut slot = lock(&PENDING_RESTORE);
            // A newer paste took this restore over and will put the same clipboard back later.
            if !slot.as_ref().is_some_and(|(g, _)| *g == gen) {
                return;
            }
            let Some((_, prev)) = slot.take() else {
                return;
            };
            drop(slot);
            // Never overwrite something the user copied in the meantime.
            if clipboard::read_text().as_deref() == Some(ours.as_str()) {
                let _ = clipboard::restore_private(&prev);
            }
        });
    }
    Ok(PasteDone {
        pasted,
        elevated_target,
    })
}

fn show_paste_result(app: &AppHandle, cfg: &Config, done: PasteDone, salvaged: bool) {
    if done.pasted {
        let label = if cfg.paste { "Pasted" } else { "Copied" };
        show_overlay(app, "done", label, None);
        hide_overlay_after(app, 700);
    } else {
        show_overlay(
            app,
            "warning",
            unpasted_label(done.elevated_target, salvaged, cfg!(windows)),
            None,
        );
        hide_overlay_after(app, 3_000);
    }
}

/// Spoken commands a dictation may carry; the words are English, so both need English output.
#[derive(Clone, Copy, Default)]
struct Spoken {
    edits: bool,
    send: bool,
}

/// Tidied, replaced text to paste and whether it ended with a send phrase; None when there was no speech or nothing is left.
fn finish_transcript(
    raw: &str,
    smart_format: bool,
    english: bool,
    rules: &[crate::config::WordReplacement],
    spoken: Spoken,
) -> Option<(String, bool)> {
    let tidied = if smart_format {
        crate::format::tidy_for(raw, english)
    } else {
        raw.to_string()
    };
    // The send phrase is read from what was said, never from what a replacement wrote.
    let sent = crate::format::strip_send_command(&tidied).filter(|_| spoken.send && english);
    let press_enter = sent.is_some();
    let kept = sent.unwrap_or(tidied);
    let edited = if spoken.edits && english {
        crate::format::spoken_edits(&kept)
    } else {
        kept
    };
    // Gate on what was said; a replacement may turn a word into a symbol or emoji.
    if !edited.chars().any(char::is_alphanumeric) {
        return None;
    }
    let replaced = crate::format::apply_replacements(&edited, rules);
    (!replaced.trim().is_empty()).then_some((replaced, press_enter))
}

/// The text stays on the clipboard whenever no paste happened, or the user would lose it.
fn restore_after(paste_on: bool, pasted: bool) -> bool {
    paste_on && pasted
}

/// A clip saved after a mic loss is never pasted: the push-to-talk keys may still be down.
fn auto_paste_allowed(salvaged: bool) -> bool {
    !salvaged
}

fn unpasted_label(elevated_target: bool, salvaged: bool, windows: bool) -> &'static str {
    if salvaged {
        if windows {
            "Mic lost. Copied, press Ctrl+V"
        } else {
            "Mic lost. Copied, press Cmd+V"
        }
    } else if elevated_target {
        "Copied. Admin windows block pasting, press Ctrl+V"
    } else if windows {
        "Copied. Paste failed, press Ctrl+V"
    } else {
        "Copied. Allow Accessibility to paste"
    }
}

const NO_SOUND_MS: u64 = 1_500;
const MIC_WARNING_SHOW_MS: u64 = 2_500;

/// `level` is the recorder's meter: rms times its gain, capped at 1. Only exact digital zeros mean a dead microphone; a quiet room never reads 0.
fn heard_sound(level: f32) -> bool {
    level > 0.0
}

fn mic_warning_due(open_for_ms: u64, opened: bool, heard: bool, warned: bool) -> bool {
    opened && !heard && !warned && open_for_ms >= NO_SOUND_MS
}

/// True when the entry reached the history file.
fn record(cfg: &Config, model: &str, text: &str, duration_ms: u64, ok: bool) -> bool {
    if !cfg.save_history {
        return false;
    }
    let entry = history::Entry {
        id: 0,
        ts_ms: now_ms(),
        text: text.to_string(),
        duration_ms,
        model: model.to_string(),
        ok,
    };
    let saved = history::append(&paths::history_path(), &entry);
    if let Err(e) = &saved {
        diag::log(&format!("history not saved: {e}"));
    }
    saved.is_ok()
}

// Two lines of the pill; dev/ui-tests measures the longest label.
const PILL_CHARS: usize = 42;

/// What the pill says when the microphone cannot open: the error when it fits, else its next step in short.
fn mic_error_label(error: &str) -> &str {
    if error.chars().count() <= PILL_CHARS {
        error
    } else if error.contains("access denied") {
        "Mic access denied. Check privacy settings"
    } else if error.contains("is not connected") {
        "Mic not connected. Pick one in Settings"
    } else {
        "Microphone unavailable"
    }
}

/// What the pill says after a recording without speech.
fn nothing_heard_label(mic_heard: bool) -> &'static str {
    if mic_heard {
        "No speech heard"
    } else {
        "No sound. Check the mic and its permission"
    }
}

fn change_and_save(
    config: &mut Config,
    path: &std::path::Path,
    change: impl FnOnce(&mut Config),
) -> Result<(), String> {
    change(config);
    // Every writer, the UI included, gets the words lists held to their limits.
    config::clean_word_lists(config);
    config::save(path, config).map_err(|e| {
        diag::log(&format!("settings save failed: {e}"));
        format!("the settings file cannot be written ({e})")
    })
}

/// Takes a change back when it cannot be saved, so the screen, the app and the file agree.
fn change_or_undo(
    config: &mut Config,
    path: &std::path::Path,
    change: impl FnOnce(&mut Config),
) -> Result<Config, String> {
    let before = config.clone();
    let saved = change_and_save(config, path, change);
    if saved.is_err() {
        *config = before;
    }
    saved.map(|()| config.clone())
}

fn copy_failed_label(saved_in_history: bool) -> &'static str {
    if saved_in_history {
        "Copy failed. Text saved in History"
    } else {
        "Copy failed. Dictate again"
    }
}

pub fn model_name(id: ModelId) -> &'static str {
    models::info(id).label
}

// ---------- worker and models ----------

// Checks quietly a little after launch, then daily; the user is told by a menu item and a banner, not a dialog.
fn spawn_update_checker(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        loop {
            if shared(&app).config().check_updates {
                check_updates_now(app.clone(), false);
            }
            std::thread::sleep(Duration::from_secs(24 * 60 * 60));
        }
    });
}

/// Runs a check off the UI thread; `asked` means the user clicked, so "up to date" is worth saying.
pub fn check_updates_now(app: AppHandle, asked: bool) {
    std::thread::spawn(move || {
        let result = crate::update::check();
        diag::log(&match &result {
            Ok(info) => format!(
                "update check: latest {}, running {}",
                info.latest.as_deref().unwrap_or("-"),
                info.current
            ),
            Err(e) => format!("update check failed: {e}"),
        });
        let s = shared(&app);
        match result {
            Ok(info) => {
                let skipped = !asked && info.latest == s.config().skip_update;
                *lock(&s.update) = Some(info.clone());
                refresh_update_menu(&app);
                if info.available && !skipped {
                    let _ = app.emit("update-available", &info);
                } else if asked {
                    show_main(&app);
                    let message = format!("local-stt {} is up to date.", info.current);
                    let _ = app.emit("notice", json!({ "message": message, "kind": "update" }));
                }
            }
            Err(e) if asked => {
                show_main(&app);
                let _ = app.emit("notice", json!({ "message": e, "kind": "update" }));
            }
            Err(_) => {}
        }
    });
}

// Waits briefly for the worker to drop the whisper context, so exit-time destructors find nothing to free.
fn shutdown_engine(app: &AppHandle) {
    crate::engine::abort_previews(true);
    let (tx, rx) = mpsc::channel();
    if lock(&shared(app).worker).send(Job::Shutdown(tx)).is_ok() {
        // Long enough for a large model's checksum pass to finish before the engine can be freed.
        if rx.recv_timeout(Duration::from_secs(10)).is_err() {
            diag::log("speech engine did not stop within 10 s");
        }
    }
}

fn spawn_worker(app: AppHandle, rx: Receiver<Job>) {
    std::thread::spawn(move || {
        let mut engine: Option<Engine> = None;
        let mut verified: Vec<ModelId> = Vec::new();
        // Note jobs wait here and run only when nothing else is queued, so a paste never waits behind a meeting.
        // ponytail: unbounded; a CPU far slower than real time grows it about 2 MB per queued segment, cap it if that shows up in reports.
        let mut note_jobs: std::collections::VecDeque<Job> = std::collections::VecDeque::new();
        // Voice fingerprints of each note's other side, kept in memory until Stop groups them.
        let mut voice = crate::notes::voices::Lazy::default();
        let mut voiced: std::collections::HashMap<String, Vec<(u64, usize, Vec<f32>)>> =
            std::collections::HashMap::new();
        // The user's own voice, learned from dictations; empty until the voice model exists.
        let mut mine = crate::notes::myvoice::load_from(&crate::notes::myvoice::path());
        // Note segments that failed to decode, counted until the note finishes.
        let mut segment_failures = 0u32;
        let mut logged_no_engine = false;
        let mut ahead = Ahead::default();
        loop {
            let job = match rx.try_recv() {
                Ok(job @ (Job::NoteSegment { .. } | Job::NoteFinish { .. })) => {
                    note_jobs.push_back(job);
                    continue;
                }
                Ok(job) => job,
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => match note_jobs.pop_front() {
                    Some(job) => job,
                    None => match rx.recv() {
                        Ok(job @ (Job::NoteSegment { .. } | Job::NoteFinish { .. })) => {
                            note_jobs.push_back(job);
                            continue;
                        }
                        Ok(job) => job,
                        Err(_) => break,
                    },
                },
            };
            match job {
                Job::Shutdown(done) => {
                    drop(engine.take());
                    let _ = done.send(());
                    break;
                }
                Job::Load(path, id) => {
                    let started = Instant::now();
                    let loaded =
                        verify_model(&path, id, &mut verified).and_then(|()| Engine::load(&path));
                    match loaded {
                        Ok(e) => {
                            diag::log(&format!(
                                "model {} loaded in {} ms",
                                model_name(id),
                                started.elapsed().as_millis()
                            ));
                            engine = Some(e);
                            ahead = Ahead::default();
                            // A new model's speed is unknown until it runs once.
                            shared(&app).pass_ms.store(0, Ordering::SeqCst);
                            shared(&app).prev_pass_ms.store(0, Ordering::SeqCst);
                            *lock(&shared(&app).active_model) = Some(id);
                            let _ = app.emit("model-done", json!({ "id": id, "ok": true }));
                        }
                        Err(e) => {
                            diag::log(&format!("model {} failed to load: {e}", model_name(id)));
                            let _ = app
                                .emit("model-done", json!({ "id": id, "ok": false, "error": e }));
                        }
                    }
                }
                Job::EditInstruction { pcm, opts, reply } => {
                    let result = match engine.as_ref() {
                        Some(e) => e.transcribe(&pcm, &opts),
                        None => Err("No speech model loaded yet".to_string()),
                    };
                    let _ = reply.send(result);
                }
                Job::Ahead {
                    recording,
                    from,
                    pcm,
                    opts,
                } => {
                    let vocabulary = shared(&app).config().vocabulary;
                    let wanted = shared(&app).early_wanted.load(Ordering::SeqCst) == recording;
                    if let Some(e) = engine.as_ref().filter(|_| wanted) {
                        ahead.piece(e, recording, from, &pcm, &opts, &vocabulary);
                    }
                }
                Job::ForgetAhead => ahead = Ahead::default(),
                Job::Partial { pcm, opts, session } => {
                    let skip = shared(&app).final_pending.load(Ordering::SeqCst);
                    let vocabulary = shared(&app).config().vocabulary;
                    let started = Instant::now();
                    let text = match (skip, engine.as_ref()) {
                        (false, Some(e)) => {
                            transcribe_with_words(e, &pcm, &opts, &vocabulary, None).ok()
                        }
                        _ => None,
                    };
                    // A stopped preview ran short, so only a finished one says how fast passes are.
                    if text.is_some() {
                        record_pass(&app, started.elapsed(), pcm.len() as u64 / 16);
                    }
                    let ctrl = lock(&shared(&app).ctrl).clone();
                    let _ = ctrl.send(Msg::Partial { session, text });
                }
                Job::Transcribe {
                    pcm,
                    opts,
                    duration_ms,
                    queued,
                    salvaged,
                    recording,
                } => {
                    let started = Instant::now();
                    let cpu_before = crate::power::cpu_time();
                    let learn = shared(&app).config().learn_my_voice;
                    if !learn {
                        mine = crate::notes::myvoice::Profile::default();
                    }
                    let vocabulary = shared(&app).config().vocabulary;
                    let early = std::mem::take(&mut ahead);
                    let (result, done) = match engine.as_ref() {
                        Some(e) => early.finish(e, recording, &pcm, &opts, &vocabulary),
                        None => (
                            Err("No model loaded yet. Open local-stt to download one.".to_string()),
                            0,
                        ),
                    };
                    // Only sizes and timings; the words themselves never reach the log.
                    if let Ok(text) = &result {
                        let took = started.elapsed();
                        record_pass(&app, took, (pcm.len() - done) as u64 / 16);
                        // A low figure against the thread count means a starved or throttled CPU.
                        let busy = cpu_before
                            .zip(crate::power::cpu_time())
                            .and_then(|(a, b)| crate::power::cores_busy(b.saturating_sub(a), took))
                            .map_or_else(|| "-".to_string(), |c| format!("{c:.1}"));
                        diag::log(&format!(
                            "transcribed {:.1} s of audio in {} ms after {} ms waiting ({} characters, {} threads, {} cores busy, {}, {:.1} s done early)",
                            duration_ms as f64 / 1000.0,
                            took.as_millis(),
                            started.duration_since(queued).as_millis(),
                            text.chars().count(),
                            opts.threads,
                            busy,
                            crate::power::supply().describe(),
                            done as f64 / 16_000.0
                        ));
                    }
                    shared(&app).final_pending.store(false, Ordering::SeqCst);
                    let heard = matches!(&result, Ok(text) if !text.trim().is_empty());
                    let ctrl = lock(&shared(&app).ctrl).clone();
                    let _ = ctrl.send(Msg::Done {
                        result,
                        duration_ms,
                        salvaged,
                    });
                    // After Done, so the paste never waits for the fingerprint.
                    if learn && heard && pcm.len() >= crate::notes::voices::MIN_SAMPLES {
                        let clip = &pcm[..pcm.len().min(crate::notes::myvoice::MAX_CLIP)];
                        if let Some(v) = voice.get().and_then(|x| x.embed(clip)) {
                            mine.learn(&v);
                            if let Err(e) = crate::notes::myvoice::save_to(
                                &crate::notes::myvoice::path(),
                                &mine,
                            ) {
                                diag::log(&format!("voice fingerprint not saved: {e}"));
                            }
                        }
                    }
                }
                Job::NoteSegment {
                    id,
                    speaker,
                    start_ms,
                    pcm,
                    opts,
                } => {
                    let learn = shared(&app).config().learn_my_voice;
                    if !learn {
                        mine = crate::notes::myvoice::Profile::default();
                    }
                    if engine.is_none() && !logged_no_engine {
                        logged_no_engine = true;
                        diag::log("note segment skipped: no speech model loaded");
                    }
                    if let Some(e) = engine.as_ref() {
                        let samples = pcm.len();
                        // whisper.cpp returns nothing for under a second of audio; quiet padding fixes that.
                        let mut padded = pcm;
                        if padded.len() < 17_600 {
                            padded.resize(17_600, 0.0);
                        }
                        let decoded = e.transcribe(&padded, &opts);
                        if let Err(err) = &decoded {
                            // The engine's error text holds no speech, only the cause.
                            diag::log(&format!("note segment not transcribed: {err}"));
                            segment_failures += 1;
                            if segment_notice_due(segment_failures) {
                                let _ = app.emit(
                                    "notice",
                                    json!({ "message": "Some speech could not be transcribed in this note." }),
                                );
                            }
                        }
                        if let Ok(text) = decoded {
                            let kept = crate::notes::session::add_segment(
                                &app, &id, speaker, start_ms, samples, &text,
                            );
                            let long_enough = samples >= crate::notes::voices::MIN_SAMPLES;
                            let others = speaker == crate::notes::OTHERS;
                            // Only a profile that has heard enough dictations may call a microphone voice someone else's.
                            let judge_mic =
                                !others && mine.count() >= crate::notes::myvoice::MIN_COUNT;
                            if kept && long_enough && (others || judge_mic) {
                                if let Some(v) =
                                    voice.get().and_then(|x| x.embed(&padded[..samples]))
                                {
                                    if others {
                                        voiced.entry(id).or_default().push((start_ms, samples, v));
                                    } else if mine.is_someone_else(&v) {
                                        let key = start_ms | crate::notes::voices::ROOM;
                                        voiced.entry(id).or_default().push((key, samples, v));
                                    }
                                }
                            }
                        }
                    }
                }
                Job::NoteFinish { id, ended_ms } => {
                    segment_failures = 0;
                    logged_no_engine = false;
                    let lines = voiced.remove(&id).unwrap_or_default();
                    let user = crate::app::shared_of(&app).config().user_name;
                    let heads = crate::notes::callnames::head_count(&id, user.as_deref());
                    let speakers = crate::notes::voices::speakers(&lines, heads);
                    crate::notes::session::finish(&app, &id, ended_ms, &speakers);
                }
            }
        }
    });
}

// The note says so once, at the third segment that could not be decoded.
const SEGMENT_NOTICE_AT: u32 = 3;

fn segment_notice_due(failures: u32) -> bool {
    failures == SEGMENT_NOTICE_AT
}

/// What to do with a transcript that may only repeat the words list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Echo {
    Keep,
    /// A live preview: not worth a second pass, shown as nothing.
    Drop,
    /// The final pass: decode the same audio again without the list.
    Redecode,
}

fn echo_action(echoed: bool, preview: bool) -> Echo {
    match (echoed, preview) {
        (false, _) => Echo::Keep,
        (true, true) => Echo::Drop,
        (true, false) => Echo::Redecode,
    }
}

/// A dictation pass with the user's words list as Whisper's spelling hint; a transcript that only repeats the list is decoded again without it.
/// `done` is the part a final pass may skip, in samples, and its raw text; None marks a live preview.
pub(crate) fn transcribe_with_words(
    engine: &Engine,
    pcm: &[f32],
    opts: &Opts,
    vocabulary: &[String],
    done: Option<(usize, &str)>,
) -> Result<String, String> {
    let entries = crate::format::prompt_entries(vocabulary);
    let prompt = crate::format::vocabulary_prompt(vocabulary);
    let result = match (prompt.as_deref(), done) {
        (hint, Some((samples, before))) => {
            engine.transcribe_after(before, &pcm[samples..], opts, hint)
        }
        (Some(hint), None) => engine.transcribe_preview_hinted(pcm, opts, hint),
        (None, None) => engine.transcribe_preview(pcm, opts),
    };
    let echoed = match (&result, prompt.as_deref()) {
        (Ok(text), Some(_)) => crate::format::echoes_prompt(text, &entries),
        _ => false,
    };
    match echo_action(echoed, done.is_none()) {
        Echo::Keep => result,
        Echo::Drop => Ok(String::new()),
        Echo::Redecode => {
            diag::log("transcript only repeated the words list; decoded again without it");
            engine.transcribe(pcm, opts)
        }
    }
}

// Re-checks the pinned checksum once per run, so a damaged or swapped file is never parsed.
fn verify_model(
    path: &std::path::Path,
    id: ModelId,
    verified: &mut Vec<ModelId>,
) -> Result<(), String> {
    if verified.contains(&id) {
        return Ok(());
    }
    let actual =
        download::sha256_file(path).map_err(|e| format!("cannot read the model file: {e}"))?;
    if !actual.eq_ignore_ascii_case(models::info(id).sha256) {
        // Not loaded yet, so Windows can delete it; the Model tab then offers the download again.
        if let Err(e) = std::fs::remove_file(path) {
            diag::log(&format!("damaged model file could not be removed: {e}"));
        }
        return Err("Model file damaged and removed. Download it again in the Model tab.".into());
    }
    verified.push(id);
    Ok(())
}

// Records this version as the last one started, and raises the update notice on the first start of a new one.
fn note_version(s: &Shared, took_over: bool) {
    let current = env!("CARGO_PKG_VERSION");
    let cfg = s.config();
    let updated = !crate::demo::active()
        && crate::update::just_updated(
            cfg.last_version.as_deref(),
            current,
            took_over,
            cfg.setup_done,
        );
    if updated {
        diag::log(&format!("updated to {current}"));
        s.update_notice.store(true, Ordering::SeqCst);
    }
    if cfg.last_version.as_deref() != Some(current) {
        s.update_config(|c| c.last_version = Some(current.to_string()));
    }
}

fn first_run_or_load(app: &AppHandle) {
    let cfg = shared(app).config();
    // First-run setup lives in the main window; so does the note that an update finished.
    let updated = shared(app).update_notice.load(Ordering::SeqCst);
    if (!cfg.setup_done || updated) && !crate::demo::active() {
        show_main(app);
    }
    let id = cfg.model;
    let path = models::path(&paths::models_dir(), id);
    if path.exists() {
        let _ = lock(&shared(app).worker).send(Job::Load(path, id));
        return;
    }
    show_main(app);
    let _ = start_download(app.clone(), id);
}

pub fn activate_model(app: &AppHandle, id: ModelId) {
    let s = shared(app);
    s.update_config(|c| c.model = id);
    let path = models::path(&paths::models_dir(), id);
    let _ = lock(&s.worker).send(Job::Load(path, id));
}

pub fn start_download(app: AppHandle, id: ModelId) -> Result<(), String> {
    let s = shared(&app);
    {
        let mut busy = lock(&s.downloading);
        if busy.is_some() {
            return Err("Another model is downloading. Try again when it finishes.".into());
        }
        *busy = Some(id);
    }
    std::thread::spawn(move || {
        let info = models::info(id);
        let dest = models::path(&paths::models_dir(), id);
        let total = info.size_bytes;
        let last = std::cell::Cell::new(Instant::now() - Duration::from_secs(1));
        let emitter = app.clone();
        let progress = move |done: u64| {
            if last.get().elapsed() >= Duration::from_millis(200) {
                last.set(Instant::now());
                let _ = emitter.emit(
                    "model-progress",
                    json!({ "id": id, "downloaded": done, "total": total }),
                );
            }
        };
        diag::log(&format!("model {} download started", info.label));
        let result = download::download(&models::url(id), info.sha256, &dest, &progress);
        *lock(&shared(&app).downloading) = None;
        diag::log(&match &result {
            Ok(()) => format!("model {} downloaded and verified", info.label),
            Err(e) => format!("model {} download failed: {e}", info.label),
        });
        match result {
            Ok(()) => {
                let _ = app.emit(
                    "model-progress",
                    json!({ "id": id, "downloaded": total, "total": total }),
                );
                activate_model(&app, id);
            }
            Err(e) => {
                let _ = app.emit("model-done", json!({ "id": id, "ok": false, "error": e }));
            }
        }
    });
    Ok(())
}

/// Starts the freshly installed copy and quits this one (the exit handler frees the engine first).
pub fn restart_into_installed(app: &AppHandle) {
    // The new copy waits for this one to quit instead of handing its window back to it.
    match crate::install::launch_installed(std::process::id()) {
        Ok(()) => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                app.exit(0);
            });
        }
        Err(e) => diag::log(&format!("restart into the installed copy failed: {e}")),
    }
}

pub fn ctrl_send(app: &AppHandle, msg: Msg) {
    let _ = lock(&shared(app).ctrl).send(msg);
}

pub fn shared_of(app: &AppHandle) -> Arc<Shared> {
    shared(app)
}

pub fn overlay_theme_changed(app: &AppHandle) {
    let cfg = shared(app).config();
    let (w, h) = pill_size(cfg.theme);
    if let Some(win) = app.get_webview_window(OVERLAY) {
        let _ = win.set_size(tauri::LogicalSize::new(w, h));
    }
    let _ = app.emit("overlay-theme", theme_payload(&cfg));
}

pub fn overlay_positioning(app: &AppHandle, on: bool) {
    if on {
        show_overlay(app, "positioning", "Drag me anywhere", None);
    } else {
        hide_overlay_after(app, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_errors_keep_their_next_step_on_the_pill() {
        let denied = crate::recorder::tests::denied_error();
        let gone = crate::recorder::not_connected("Jabra Evolve2 65 Flex USB Link 390");
        for (error, step) in [(denied, "privacy settings"), (gone, "Settings")] {
            let label = mic_error_label(&error);
            assert!(label.ends_with(step), "{label}");
            assert!(label.chars().count() <= PILL_CHARS, "{label}");
        }
        let busy = "Microphone is busy in another app";
        assert_eq!(mic_error_label(busy), busy);
        assert_eq!(mic_error_label(&"x".repeat(80)), "Microphone unavailable");
    }

    #[test]
    fn a_microphone_that_gave_no_signal_is_not_called_silence() {
        assert_eq!(nothing_heard_label(true), "No speech heard");
        assert!(nothing_heard_label(false).contains("permission"));
        assert!(nothing_heard_label(false).chars().count() <= PILL_CHARS);
    }

    #[test]
    fn a_setting_that_cannot_be_saved_is_taken_back_and_reported() {
        let dir = std::env::temp_dir().join(format!("lstt-cfg-{}", std::process::id()));
        // A folder where the file belongs makes every save fail.
        let blocked = dir.join("config.json");
        std::fs::create_dir_all(blocked.join("x")).unwrap();
        let mut config = Config::default();
        let before = config.sounds;
        let saved = change_or_undo(&mut config, &blocked, |c| c.sounds = !before);
        assert!(saved.is_err());
        assert_eq!(config.sounds, before);
        let good = dir.join("good.json");
        let saved = change_or_undo(&mut config, &good, |c| c.sounds = !before).unwrap();
        assert_eq!((saved.sounds, config.sounds), (!before, !before));
        assert!(change_and_save(&mut config, &blocked, |c| c.sounds = before).is_err());
        assert_eq!(
            config.sounds, before,
            "a change by the app itself holds until it quits"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clipboard_restores_only_after_a_real_paste() {
        assert!(restore_after(true, true));
        assert!(!restore_after(true, false));
        assert!(!restore_after(false, true));
    }

    #[test]
    fn copy_failed_label_says_only_what_happened() {
        assert_eq!(
            copy_failed_label(true),
            "Copy failed. Text saved in History"
        );
        assert_eq!(copy_failed_label(false), "Copy failed. Dictate again");
    }

    #[test]
    fn unpasted_label_is_per_platform() {
        assert!(unpasted_label(true, false, true).contains("Admin"));
        assert!(!unpasted_label(false, false, true).contains("Accessibility"));
        assert!(unpasted_label(false, false, false).contains("Accessibility"));
    }

    #[test]
    fn the_exit_wait_ends_when_idle_and_gives_up_at_the_limit() {
        let step = Duration::from_millis(5);
        assert!(wait_bounded(Duration::from_millis(500), step, || true));
        let started = Instant::now();
        assert!(!wait_bounded(Duration::from_millis(40), step, || false));
        assert!(started.elapsed() < Duration::from_millis(400));
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let setter = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            setter.store(true, Ordering::SeqCst);
        });
        assert!(wait_bounded(Duration::from_secs(5), step, || flag.load(Ordering::SeqCst)));
    }

    fn rule(from: &str, to: &str) -> crate::config::WordReplacement {
        crate::config::WordReplacement {
            from: from.into(),
            to: to.into(),
        }
    }

    fn finished(
        raw: &str,
        smart: bool,
        english: bool,
        rules: &[crate::config::WordReplacement],
    ) -> Option<String> {
        finish_transcript(raw, smart, english, rules, Spoken::default()).map(|(t, _)| t)
    }

    #[test]
    fn a_symbol_replacement_dictated_alone_is_delivered() {
        let smiley = [rule("smiley", ":)")];
        assert_eq!(
            finished("Smiley.", true, true, &smiley).as_deref(),
            Some(":).")
        );
        assert_eq!(
            finished("smiley", false, true, &smiley).as_deref(),
            Some(":)")
        );
    }

    #[test]
    fn no_speech_is_still_rejected_and_an_emptying_rule_too() {
        assert_eq!(finished(" . ", true, true, &[]), None);
        assert_eq!(finished("um", true, true, &[]), None);
        let blank = [rule("secret", "")];
        assert_eq!(finished("secret", false, true, &blank), None);
        assert!(finished("hello there", true, true, &[]).is_some());
    }

    const ALL: Spoken = Spoken {
        edits: true,
        send: true,
    };

    #[test]
    fn spoken_commands_edit_and_a_send_phrase_asks_for_enter() {
        let run = |raw: &str, spoken| finish_transcript(raw, true, true, &[], spoken);
        assert_eq!(
            run("Hello. New line. How are you? Send it.", ALL),
            Some(("Hello.\nHow are you?".to_string(), true))
        );
        assert_eq!(
            run("Hello. Send it.", Spoken::default()),
            Some(("Hello. Send it.".to_string(), false))
        );
        assert_eq!(
            run("Hello. New line. Bye.", Spoken::default()),
            Some(("Hello. New line. Bye.".to_string(), false))
        );
        assert_eq!(
            run("Please send it.", ALL),
            Some(("Please send it.".to_string(), false))
        );
        for raw in [
            "If you have the file, send it.",
            "Point one, buy milk. Point two, send it.",
        ] {
            let (_, enter) = run(raw, ALL).unwrap();
            assert!(!enter, "{raw}");
        }
    }

    #[test]
    fn nothing_left_after_spoken_commands_is_no_speech() {
        let run = |raw: &str| finish_transcript(raw, true, true, &[], ALL);
        assert_eq!(run("Scratch that."), None);
        assert_eq!(
            run("Press enter."),
            None,
            "a bare send phrase presses nothing"
        );
        assert_eq!(run("Hello. Scratch that. Send it."), None);
    }

    #[test]
    fn spoken_commands_need_english_output() {
        let out = finish_transcript("Hola. New line. Send it.", true, false, &[], ALL);
        assert_eq!(out, Some(("Hola. New line. Send it.".to_string(), false)));
    }

    #[test]
    fn the_send_phrase_is_read_before_replacements() {
        let rules = [rule("ship", "send it")];
        let out = finish_transcript("Done. Ship.", true, true, &rules, ALL);
        assert_eq!(out, Some(("Done. send it.".to_string(), false)));
    }

    #[test]
    fn a_salvaged_clip_is_copied_not_pasted() {
        assert!(!auto_paste_allowed(true));
        assert!(auto_paste_allowed(false));
        assert!(unpasted_label(false, true, true).contains("Ctrl+V"));
        assert!(unpasted_label(false, true, false).contains("Cmd+V"));
        assert!(unpasted_label(false, true, true).contains("Mic lost"));
    }

    fn entry(text: &str, ok: bool) -> history::Entry {
        history::Entry {
            id: 1,
            ts_ms: 1,
            text: text.to_string(),
            duration_ms: 1,
            model: "m".to_string(),
            ok,
        }
    }

    #[test]
    fn the_newest_copyable_dictation_skips_failed_and_empty_ones() {
        let entries = [
            entry("", false),
            entry("", true),
            entry("hello", true),
            entry("old", true),
        ];
        assert_eq!(
            newest_copyable(&entries).map(|e| e.text.as_str()),
            Some("hello")
        );
    }

    #[test]
    fn no_copyable_dictation_in_an_empty_or_all_failed_history() {
        assert!(newest_copyable(&[]).is_none());
        assert!(newest_copyable(&[entry("", false)]).is_none());
        assert!(newest_copyable(&[entry("text of a failed row", false)]).is_none());
    }

    #[test]
    fn a_pure_echo_is_decoded_again_in_the_final_pass_and_dropped_in_a_preview() {
        assert_eq!(echo_action(true, false), Echo::Redecode);
        assert_eq!(echo_action(true, true), Echo::Drop);
        assert_eq!(echo_action(false, false), Echo::Keep);
        assert_eq!(echo_action(false, true), Echo::Keep);
    }

    #[test]
    fn the_clipboard_comes_back_no_sooner_than_a_second_after_the_paste() {
        assert!(restore_delay() >= Duration::from_secs(1));
    }

    #[test]
    fn accessibility_changes_are_told_apart() {
        assert_eq!(trust_change(true, false), TrustChange::Lost);
        assert_eq!(trust_change(false, true), TrustChange::Gained);
        assert_eq!(trust_change(true, true), TrustChange::Same);
        assert_eq!(trust_change(false, false), TrustChange::Same);
        assert!(keeps_hook(TrustChange::Same));
        assert!(!keeps_hook(TrustChange::Gained));
        assert!(!keeps_hook(TrustChange::Lost));
    }

    #[test]
    fn the_note_notice_comes_once_at_the_third_failure() {
        assert!(!segment_notice_due(1) && !segment_notice_due(2));
        assert!(segment_notice_due(3));
        assert!(!segment_notice_due(4));
    }

    #[test]
    fn a_dead_microphone_is_flagged_after_one_and_a_half_seconds_once() {
        assert!(!mic_warning_due(1_499, true, false, false));
        assert!(mic_warning_due(1_500, true, false, false));
        assert!(
            !mic_warning_due(5_000, true, true, false),
            "sound was heard"
        );
        assert!(!mic_warning_due(5_000, true, false, true), "already warned");
        assert!(!mic_warning_due(5_000, false, false, false), "not open yet");
    }

    #[test]
    fn only_digital_silence_counts_as_no_sound() {
        assert!(!heard_sound(0.0));
        assert!(
            heard_sound(0.0005),
            "a very quiet room is still a live microphone"
        );
        assert!(
            heard_sound(0.01),
            "room noise at rms 0.0025 is a live microphone"
        );
    }

    #[test]
    fn a_damaged_model_is_removed_and_an_unreadable_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("lstt-verify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let damaged = dir.join("damaged.bin");
        std::fs::write(&damaged, b"not the pinned model").unwrap();
        let mut verified = Vec::new();
        let err = verify_model(&damaged, ModelId::Small, &mut verified).unwrap_err();
        assert!(err.contains("removed"));
        assert!(!damaged.exists());
        assert!(verified.is_empty());
        let missing = dir.join("missing.bin");
        let err = verify_model(&missing, ModelId::Small, &mut verified).unwrap_err();
        assert!(err.contains("cannot read"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
