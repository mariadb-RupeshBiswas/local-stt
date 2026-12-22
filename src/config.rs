//! User settings in config.json.

use crate::hotkey::Combo;
use crate::models::ModelId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    Pill,
    Waveform,
    Minimal,
}

/// Light or dark for the app's window; System follows the OS.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OverlayPos {
    pub monitor: String,
    pub x: f64,
    pub y: f64,
}

/// One "heard -> write" rule of the words list; matched case-insensitively as whole words.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct WordReplacement {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub hotkey: Combo,
    /// Hands-free shortcut: press to start listening, press again to stop. None turns it off.
    pub toggle_hotkey: Option<Combo>,
    /// Hold to rewrite the selected text by a spoken instruction; None (the default) turns it off.
    pub edit_hotkey: Option<Combo>,
    /// A quick tap then a press of push-to-talk keeps listening hands-free; off by default.
    pub double_tap_hands_free: bool,
    pub translate: bool,
    pub language: String,
    pub paste: bool,
    /// Tidy the transcript before pasting: spoken lists, fillers, spacing.
    pub smart_format: bool,
    /// Spoken "new line", "new paragraph" and "scratch that" edit a dictation (English output only).
    pub spoken_commands: bool,
    /// A dictation ending in "press enter" or "send it" is pasted, then Return is pressed once.
    pub press_enter_to_send: bool,
    /// After a paste, reads that text box for a while; words fixed there that sound like a mishearing are learned.
    pub learn_from_fixes: bool,
    pub restore_clipboard: bool,
    pub microphone: Option<String>,
    pub theme: Theme,
    pub show_overlay: bool,
    /// Live text above the pill while speaking (a preview; the pasted text is the final pass).
    pub live_transcription: bool,
    pub overlay_pos: Option<OverlayPos>,
    pub sounds: bool,
    pub save_history: bool,
    pub autostart: bool,
    /// Daily version check against PyPI; nothing but the request is sent.
    pub check_updates: bool,
    /// A version the user chose to skip; it is not offered again.
    pub skip_update: Option<String>,
    /// A local troubleshooting log of app events, never content; see diag.rs.
    pub diagnostic_log: bool,
    /// The one-time Notes consent sheet was read.
    pub notes_consent_seen: bool,
    /// Counts the words you use most for Insights; off deletes those counts.
    pub word_insights: bool,
    /// Counts words per app you dictate into for Insights (app names only); off deletes those counts.
    pub app_insights: bool,
    /// Learns your voice from your dictations so notes can tell you from people in the room; off deletes it.
    pub learn_my_voice: bool,
    /// First-run setup was finished or skipped; a config from before setup existed loads as done.
    pub setup_done: bool,
    /// What the app calls the user; never logged or put in a report.
    pub user_name: Option<String>,
    /// The build that last showed the macOS Accessibility prompt, so it shows once per build.
    pub accessibility_prompted: Option<String>,
    /// The version that last started, so the first start of a new one can say it was updated.
    pub last_version: Option<String>,
    pub model: ModelId,
    /// The language model chosen for note summaries; None until one is downloaded.
    pub summary_model: Option<crate::summary::SummaryModelId>,
    pub appearance: Appearance,
    /// Summarize on finished notes; off (the default) hides it and no summary model runs.
    pub summaries: bool,
    /// Takes the call's sound out of the microphone in notes, for laptop speakers.
    pub echo_cancellation: bool,
    /// Offers a note when a call app starts using the microphone.
    pub detect_calls: bool,
    /// Reads Zoom's green speaking border from its window's pixels (needs Screen Recording); off by default.
    pub speaking_border: bool,
    /// Runs speech on the GPU when there is one (Windows: Vulkan); off is the way out of a GPU driver crash.
    pub use_gpu: bool,
    /// Words fixed after every dictation; user text, never logged or put in a report.
    #[serde(default)]
    pub word_replacements: Vec<WordReplacement>,
    /// Names and terms given to Whisper as spelling hints; user text, never logged or put in a report.
    #[serde(default)]
    pub vocabulary: Vec<String>,
    /// Records from the built-in microphone, not a Bluetooth headset, when no microphone is chosen.
    pub builtin_microphone: bool,
    /// Dictations older than this many days are deleted; 0 keeps them for good.
    pub history_keep_days: u32,
    /// Finished notes older than this many days are deleted; 0 keeps them for good.
    pub notes_keep_days: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: crate::hotkey::default_combo(),
            toggle_hotkey: Some(crate::hotkey::default_toggle_combo()),
            edit_hotkey: None,
            double_tap_hands_free: false,
            translate: true,
            language: "auto".into(),
            paste: true,
            smart_format: true,
            spoken_commands: true,
            press_enter_to_send: false,
            learn_from_fixes: true,
            restore_clipboard: false,
            microphone: None,
            theme: Theme::Pill,
            show_overlay: true,
            live_transcription: true,
            overlay_pos: None,
            sounds: true,
            save_history: true,
            autostart: false,
            check_updates: true,
            skip_update: None,
            diagnostic_log: true,
            notes_consent_seen: false,
            word_insights: true,
            app_insights: true,
            learn_my_voice: true,
            setup_done: false,
            user_name: None,
            accessibility_prompted: None,
            last_version: None,
            model: ModelId::Small,
            summary_model: None,
            appearance: Appearance::System,
            summaries: false,
            echo_cancellation: true,
            detect_calls: true,
            speaking_border: false,
            use_gpu: true,
            word_replacements: Vec::new(),
            vocabulary: Vec::new(),
            builtin_microphone: false,
            history_keep_days: 0,
            notes_keep_days: 0,
        }
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

// Owner-only on Unix; the mode applies only when the file is created.
#[cfg(unix)]
pub(crate) fn private_options() -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut opts = OpenOptions::new();
    opts.mode(0o600);
    opts
}

// Windows profile folders are already per-user by ACL.
#[cfg(not(unix))]
pub(crate) fn private_options() -> OpenOptions {
    OpenOptions::new()
}

fn is_json_object(bytes: &[u8]) -> bool {
    matches!(serde_json::from_slice::<Value>(bytes), Ok(Value::Object(_)))
}

// A broken file never replaces a .bak that still parses.
fn backup_broken(path: &Path) {
    let bak = with_suffix(path, ".bak");
    if std::fs::read(&bak).is_ok_and(|b| is_json_object(&b)) {
        return;
    }
    let _ = std::fs::copy(path, bak);
}

// The last readable file stays as .bak, so a later broken file has something to fall back on.
fn refresh_backup(path: &Path, bytes: &[u8]) {
    let bak = with_suffix(path, ".bak");
    if std::fs::read(&bak).is_ok_and(|old| old == bytes) {
        return;
    }
    let _ = std::fs::copy(path, bak);
}

// Keeps every field that parses on its own; a bad field falls back to its default.
fn parse_fields(parsed: Map<String, Value>) -> Config {
    if let Ok(cfg) = serde_json::from_value::<Config>(Value::Object(parsed.clone())) {
        return cfg;
    }
    let mut fields = match serde_json::to_value(Config::default()) {
        Ok(Value::Object(map)) => map,
        _ => return Config::default(),
    };
    let mut cfg = Config::default();
    for (key, value) in parsed {
        if !fields.contains_key(&key) {
            continue;
        }
        let previous = fields.insert(key.clone(), value);
        match serde_json::from_value::<Config>(Value::Object(fields.clone())) {
            Ok(candidate) => cfg = candidate,
            Err(_) => {
                if let Some(previous) = previous {
                    fields.insert(key, previous);
                }
            }
        }
    }
    cfg
}

pub const MAX_NAME_CHARS: usize = 60;
pub const MAX_WORD_ENTRIES: usize = 200;
pub const MAX_WORD_CHARS: usize = 100;

fn word_fits(raw: &str, allow_newline: bool) -> bool {
    raw.chars().count() <= MAX_WORD_CHARS
        && !raw
            .chars()
            .any(|c| c.is_control() && !(allow_newline && c == '\n'))
}

/// The words lists a hand-edited or UI-sent config may hold: trimmed, no empty or oversized entries, no repeats, 200 at most.
pub fn clean_word_lists(cfg: &mut Config) {
    let mut seen = std::collections::HashSet::new();
    let rules = std::mem::take(&mut cfg.word_replacements);
    for rule in rules {
        let from = rule.from.trim().to_string();
        // A replacement may hold a line break (a snippet); the heard side may not.
        let fits = !from.is_empty() && word_fits(&from, false) && word_fits(&rule.to, true);
        if fits
            && seen.insert(from.to_lowercase())
            && cfg.word_replacements.len() < MAX_WORD_ENTRIES
        {
            cfg.word_replacements
                .push(WordReplacement { from, to: rule.to });
        }
    }
    seen.clear();
    let words = std::mem::take(&mut cfg.vocabulary);
    for word in words {
        let word = word.trim().to_string();
        let fits = !word.is_empty() && word_fits(&word, false);
        if fits && seen.insert(word.to_lowercase()) && cfg.vocabulary.len() < MAX_WORD_ENTRIES {
            cfg.vocabulary.push(word);
        }
    }
}

/// A name as typed: trimmed, empty means none, at most 60 characters and no control characters.
pub fn clean_name(raw: &str) -> Result<Option<String>, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Use {MAX_NAME_CHARS} characters or fewer."));
    }
    if name.chars().any(char::is_control) {
        return Err("Use letters, spaces and punctuation only.".into());
    }
    Ok(Some(name.to_string()))
}

/// The edit shortcut must be a valid combo that neither dictation shortcut already uses.
pub fn edit_clash(cfg: &Config) -> Result<(), String> {
    let Some(edit) = cfg.edit_hotkey.as_ref() else {
        return Ok(());
    };
    crate::hotkey::validate(edit)?;
    let taken = crate::hotkey::same(edit, &cfg.hotkey)
        || cfg
            .toggle_hotkey
            .as_ref()
            .is_some_and(|t| crate::hotkey::same(edit, t));
    if taken {
        return Err("Edit selection needs its own shortcut.".into());
    }
    // Edit fires on the way to a longer shortcut that starts with it; a hold that grows into edit is the supported way round.
    let toggle = cfg.toggle_hotkey.as_ref();
    let starts_other = crate::hotkey::leads_into(edit, &cfg.hotkey)
        || toggle.is_some_and(|t| {
            crate::hotkey::leads_into(edit, t) || crate::hotkey::leads_into(t, edit)
        });
    if starts_other {
        return Err(
            "Edit selection must not start with, or be the start of, another shortcut.".into(),
        );
    }
    Ok(())
}

pub fn load(path: &Path) -> Config {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return Config::default(),
    };
    let parsed = match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => map,
        _ => {
            backup_broken(path);
            return Config::default();
        }
    };
    refresh_backup(path, &bytes);
    let had_setup = parsed.contains_key("setup_done");
    let mut cfg = parse_fields(parsed);
    // People with a config from before onboarding are already set up.
    if !had_setup {
        cfg.setup_done = true;
    }
    // A hand-edited file gets the same name rules as Settings.
    if let Some(raw) = cfg.user_name.take() {
        cfg.user_name = clean_name(&raw).ok().flatten();
    }
    clean_word_lists(&mut cfg);
    if crate::hotkey::validate(&cfg.hotkey).is_err() {
        cfg.hotkey = crate::hotkey::default_combo();
    }
    let toggle_bad = cfg.toggle_hotkey.as_ref().is_some_and(|t| {
        crate::hotkey::validate(t).is_err() || crate::hotkey::same(t, &cfg.hotkey)
    });
    if toggle_bad {
        let fallback = crate::hotkey::default_toggle_combo();
        cfg.toggle_hotkey = (!crate::hotkey::same(&fallback, &cfg.hotkey)).then_some(fallback);
    }
    if edit_clash(&cfg).is_err() {
        cfg.edit_hotkey = None;
    }
    cfg
}

// Enum settings a newer build may have given a value this one cannot read; the file keeps that value.
const KEEP_RAW: [&str; 4] = ["theme", "appearance", "model", "summary_model"];
const KEEP_BACKUPS: usize = 3;

fn default_fields() -> Map<String, Value> {
    match serde_json::to_value(Config::default()) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn read_object(path: &Path) -> Option<Map<String, Value>> {
    match serde_json::from_slice(&std::fs::read(path).ok()?) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

// Whether this build, with every other field at its default, cannot read the value.
fn unreadable(key: &str, value: &Value, defaults: &Map<String, Value>) -> bool {
    let mut probe = defaults.clone();
    probe.insert(key.to_string(), value.clone());
    serde_json::from_value::<Config>(Value::Object(probe)).is_err()
}

// Keys this build does not know, and unreadable enum values it left at the default, stay as they were on disk.
fn carry_over(json: &mut Map<String, Value>, on_disk: &Map<String, Value>) {
    let defaults = default_fields();
    for (key, value) in on_disk {
        let keep = match defaults.get(key) {
            None => true,
            Some(default) => {
                KEEP_RAW.contains(&key.as_str())
                    && json.get(key) == Some(default)
                    && unreadable(key, value, &defaults)
            }
        };
        if keep {
            json.insert(key.clone(), value.clone());
        }
    }
}

// Only file-name-safe characters, so a hand-edited version cannot name a path.
fn backup_label(version: Option<&str>) -> String {
    let clean: String = version
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .take(32)
        .collect();
    if clean.is_empty() || clean.starts_with('.') {
        "unknown".into()
    } else {
        clean
    }
}

/// Names to delete so only the `keep` newest remain; ties go to the later name.
fn stale_backups(mut found: Vec<(String, u128)>, keep: usize) -> Vec<String> {
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    found.into_iter().skip(keep).map(|(name, _)| name).collect()
}

fn prune_backups(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let prefix = format!("{name}.bak-");
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found = Vec::new();
    for entry in read.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.starts_with(&prefix) {
            continue;
        }
        let age = entry.metadata().and_then(|m| m.modified()).ok();
        let stamp = age
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        found.push((file, stamp));
    }
    for stale in stale_backups(found, KEEP_BACKUPS) {
        let _ = std::fs::remove_file(dir.join(stale));
    }
}

// A copy of the file as the previous version left it, before this version writes anything.
fn backup_for_new_version(path: &Path, on_disk: &Map<String, Value>, running: &str) {
    let last = on_disk.get("last_version").and_then(Value::as_str);
    if last == Some(running) {
        return;
    }
    let target = with_suffix(path, &format!(".bak-{}", backup_label(last)));
    if std::fs::copy(path, target).is_ok() {
        prune_backups(path);
    }
}

// Only the first save of a run can be the first by this version.
fn first_save_of_run(path: &Path) -> bool {
    static SEEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.iter().any(|p| p == path) {
        return false;
    }
    seen.push(path.to_path_buf());
    true
}

pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let first = first_save_of_run(path).then_some(env!("CARGO_PKG_VERSION"));
    save_as(path, cfg, first)
}

// `new_version` is Some only on the run's first save, which may need a backup of the older version's file.
fn save_as(path: &Path, cfg: &Config, new_version: Option<&str>) -> std::io::Result<()> {
    let Value::Object(mut json) = serde_json::to_value(cfg).map_err(std::io::Error::other)? else {
        return Err(std::io::Error::other("config is not an object"));
    };
    if let Some(on_disk) = read_object(path) {
        if let Some(running) = new_version {
            backup_for_new_version(path, &on_disk, running);
        }
        carry_over(&mut json, &on_disk);
    }
    let bytes = serde_json::to_vec_pretty(&json).map_err(std::io::Error::other)?;
    crate::history::replace(path, &bytes)
}

pub const DAY_MS: u64 = 86_400_000;

/// Entries stamped before this time are due for deletion; None when the setting is 0 (keep for good).
pub fn retention_cutoff(now_ms: u64, keep_days: u32) -> Option<u64> {
    (keep_days > 0).then(|| now_ms.saturating_sub(u64::from(keep_days) * DAY_MS))
}

pub fn is_expired(stamp_ms: u64, cutoff_ms: u64) -> bool {
    stamp_ms < cutoff_ms
}

fn peek_days(path: &Path, key: &str) -> u32 {
    let days = peek(path, key).and_then(|v| v.as_u64());
    days.and_then(|d| u32::try_from(d).ok()).unwrap_or(0)
}

/// Deletes dictations and notes past the keep-days settings; returns how many of each went.
pub fn run_retention(now_ms: u64) -> (usize, usize) {
    let path = crate::paths::config_path();
    let mut gone = (0, 0);
    if let Some(cutoff) = retention_cutoff(now_ms, peek_days(&path, "history_keep_days")) {
        match crate::history::purge_older_than(&crate::paths::history_path(), cutoff) {
            Ok(n) => gone.0 = n,
            Err(e) => crate::diag::log(&format!("auto-delete of dictations failed: {e}")),
        }
    }
    if let Some(cutoff) = retention_cutoff(now_ms, peek_days(&path, "notes_keep_days")) {
        match crate::notes::purge_older_than(cutoff) {
            Ok(n) => gone.1 = n,
            Err(e) => crate::diag::log(&format!("auto-delete of notes failed: {e}")),
        }
    }
    if gone != (0, 0) {
        crate::diag::log(&format!(
            "auto-delete: {} dictations, {} notes",
            gone.0, gone.1
        ));
    }
    gone
}

/// One top-level setting as the file holds it, without loading or repairing anything.
pub fn peek(path: &Path, key: &str) -> Option<Value> {
    read_object(path)?.remove(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lstt-cfg-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join("config.json")
    }
    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(load(&tmp("missing")), Config::default());
    }
    #[test]
    fn fresh_install_runs_setup_but_an_older_config_does_not() {
        assert!(!Config::default().setup_done);
        let p = tmp("pre-setup");
        std::fs::write(&p, r#"{"paste": false}"#).unwrap();
        assert!(
            load(&p).setup_done,
            "a config from before onboarding is already set up"
        );
        std::fs::write(&p, r#"{"setup_done": false}"#).unwrap();
        assert!(!load(&p).setup_done);
        std::fs::write(&p, r#"{"user_name": "  Avery\u0007 "}"#).unwrap();
        assert_eq!(
            load(&p).user_name,
            None,
            "a hand-edited bad name is dropped"
        );
        std::fs::write(&p, r#"{"user_name": "  Avery "}"#).unwrap();
        assert_eq!(load(&p).user_name.as_deref(), Some("Avery"));
    }
    #[test]
    fn names_are_trimmed_capped_and_plain() {
        assert_eq!(clean_name("  Avery "), Ok(Some("Avery".into())));
        assert_eq!(clean_name("   "), Ok(None));
        assert_eq!(
            clean_name(&"\u{e9}".repeat(60)),
            Ok(Some("\u{e9}".repeat(60)))
        );
        assert!(clean_name(&"a".repeat(61)).is_err());
        assert!(clean_name("Ann\u{7}").is_err());
        assert!(clean_name("Ann\nLee").is_err());
    }
    #[test]
    fn words_lists_start_empty_and_an_older_config_loads() {
        let c = Config::default();
        assert!(c.word_replacements.is_empty() && c.vocabulary.is_empty());
        let p = tmp("words-old");
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        let c = load(&p);
        assert!(c.word_replacements.is_empty() && c.vocabulary.is_empty());
    }

    #[test]
    fn words_lists_round_trip_through_the_file() {
        let p = tmp("words-rt");
        let c = Config {
            word_replacements: vec![WordReplacement {
                from: "open ai".into(),
                to: "OpenAI".into(),
            }],
            vocabulary: vec!["Kubernetes".into(), "Priya".into()],
            ..Config::default()
        };
        save(&p, &c).unwrap();
        assert_eq!(load(&p), c);
        let json = std::fs::read_to_string(&p).unwrap();
        assert!(json.contains(r#""word_replacements""#) && json.contains(r#""from": "open ai""#));
        assert!(json.contains(r#""vocabulary""#));
    }

    #[test]
    fn a_bad_words_list_falls_back_without_touching_other_settings() {
        let p = tmp("words-bad");
        std::fs::write(&p, r#"{"vocabulary":[1,2],"paste":false}"#).unwrap();
        let c = load(&p);
        assert!(c.vocabulary.is_empty());
        assert!(!c.paste);
    }

    fn rule(from: &str, to: &str) -> WordReplacement {
        WordReplacement {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn replacements_are_trimmed_and_empty_or_oversized_entries_dropped() {
        let mut c = Config {
            word_replacements: vec![
                rule("  open ai ", "OpenAI"),
                rule("   ", "nothing"),
                rule("", "nothing"),
                rule(&"a".repeat(101), "too long"),
                rule("ok", &"b".repeat(101)),
                rule("bell\u{7}", "x"),
                rule("my email", "me@example.com"),
                rule("sign off", "Thanks,\nAvery"),
                rule("gone", ""),
            ],
            ..Config::default()
        };
        clean_word_lists(&mut c);
        let froms: Vec<&str> = c
            .word_replacements
            .iter()
            .map(|r| r.from.as_str())
            .collect();
        assert_eq!(froms, ["open ai", "my email", "sign off", "gone"]);
        assert_eq!(c.word_replacements[2].to, "Thanks,\nAvery");
        assert_eq!(
            c.word_replacements[3].to, "",
            "an empty replacement deletes the heard words"
        );
    }

    #[test]
    fn a_hundred_character_entry_is_kept_and_repeats_are_dropped() {
        let long = "a".repeat(100);
        let mut c = Config {
            word_replacements: vec![rule(&long, &long), rule("Dup", "1"), rule("dup", "2")],
            vocabulary: vec![long.clone(), "Priya".into(), " priya ".into(), "".into()],
            ..Config::default()
        };
        clean_word_lists(&mut c);
        assert_eq!(c.word_replacements.len(), 2);
        assert_eq!(
            c.word_replacements[1].to, "1",
            "the first of two repeats wins"
        );
        assert_eq!(c.vocabulary, vec![long, "Priya".to_string()]);
    }

    #[test]
    fn each_list_stops_at_two_hundred_entries() {
        let mut c = Config {
            word_replacements: (0..250).map(|i| rule(&format!("w{i}"), "x")).collect(),
            vocabulary: (0..250).map(|i| format!("term{i}")).collect(),
            ..Config::default()
        };
        clean_word_lists(&mut c);
        assert_eq!(c.word_replacements.len(), MAX_WORD_ENTRIES);
        assert_eq!(c.vocabulary.len(), MAX_WORD_ENTRIES);
        assert_eq!(c.vocabulary[199], "term199");
    }

    #[test]
    fn loading_cleans_a_hand_edited_words_list() {
        let p = tmp("words-edited");
        std::fs::write(
            &p,
            r#"{"word_replacements":[{"from":" ","to":"x"},{"from":"kube","to":"Kubernetes"}],"vocabulary":["  ","Priya"]}"#,
        )
        .unwrap();
        let c = load(&p);
        assert_eq!(c.word_replacements, vec![rule("kube", "Kubernetes")]);
        assert_eq!(c.vocabulary, vec!["Priya".to_string()]);
    }

    #[test]
    fn roundtrip() {
        let p = tmp("rt");
        let c = Config {
            theme: Theme::Waveform,
            paste: false,
            ..Config::default()
        };
        save(&p, &c).unwrap();
        assert_eq!(load(&p), c);
    }
    #[test]
    fn corrupt_file_falls_back_and_backs_up() {
        let p = tmp("corrupt");
        std::fs::write(&p, "{not json").unwrap();
        assert_eq!(load(&p), Config::default());
        assert!(p.with_extension("json.bak").exists());
    }
    #[test]
    fn unknown_fields_ignored_and_missing_fields_default() {
        let p = tmp("partial");
        std::fs::write(&p, r#"{"theme":"minimal","bogus":1}"#).unwrap();
        let c = load(&p);
        assert_eq!(c.theme, Theme::Minimal);
        assert_eq!(c.toggle_hotkey, Some(crate::hotkey::default_toggle_combo()));
    }
    #[test]
    fn invalid_hotkey_replaced_by_default() {
        let p = tmp("hk");
        std::fs::write(&p, r#"{"hotkey":{"modifiers":[],"key":"A"}}"#).unwrap();
        assert_eq!(load(&p).hotkey, crate::hotkey::default_combo());
    }
    #[test]
    fn unknown_theme_falls_back_but_other_fields_survive() {
        let p = tmp("badtheme");
        std::fs::write(&p, r#"{"theme":"neon","paste":false}"#).unwrap();
        let c = load(&p);
        assert_eq!(c.theme, Theme::Pill);
        assert!(!c.paste);
        assert!(p.with_extension("json.bak").exists());
    }
    #[test]
    fn appearance_is_system_until_chosen_and_round_trips() {
        assert_eq!(Config::default().appearance, Appearance::System);
        let p = tmp("appearance");
        std::fs::write(&p, r#"{"appearance":"dark"}"#).unwrap();
        assert_eq!(load(&p).appearance, Appearance::Dark);
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        assert_eq!(
            load(&p).appearance,
            Appearance::System,
            "an older config follows the OS"
        );
    }

    #[test]
    fn summaries_are_off_until_turned_on() {
        assert!(!Config::default().summaries);
        let p = tmp("summaries");
        std::fs::write(&p, r#"{"summaries":true}"#).unwrap();
        assert!(load(&p).summaries);
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        assert!(
            !load(&p).summaries,
            "an older config starts with summaries off"
        );
    }

    #[test]
    fn double_tap_is_off_until_turned_on() {
        assert!(!Config::default().double_tap_hands_free);
        let p = tmp("double-tap");
        std::fs::write(&p, r#"{"double_tap_hands_free":true}"#).unwrap();
        assert!(load(&p).double_tap_hands_free);
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        assert!(
            !load(&p).double_tap_hands_free,
            "an older config keeps it off"
        );
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!((c.theme, c.model), (Theme::Pill, ModelId::Small));
        assert!(c.translate && c.paste && c.show_overlay && c.sounds && c.save_history);
        assert!(!c.restore_clipboard && !c.autostart);
        assert!(
            c.learn_my_voice,
            "on by default; an older config gets it too"
        );
        assert_eq!(c.language, "auto");
        assert!(c.microphone.is_none() && c.overlay_pos.is_none());
        assert!(c.hotkey.key.is_none() && crate::hotkey::validate(&c.hotkey).is_ok());
    }
    #[test]
    fn toggle_equal_to_hold_is_replaced() {
        let p = tmp("toggle-same");
        let hold = crate::hotkey::default_combo();
        let json = serde_json::json!({ "hotkey": hold, "toggle_hotkey": hold });
        std::fs::write(&p, json.to_string()).unwrap();
        let c = load(&p);
        assert_ne!(c.toggle_hotkey.as_ref(), Some(&c.hotkey));
    }
    #[test]
    fn edit_shortcut_is_off_by_default_and_a_clashing_one_is_dropped() {
        assert_eq!(Config::default().edit_hotkey, None);
        let p = tmp("edit-hk");
        let hold = crate::hotkey::default_combo();
        let json = serde_json::json!({ "edit_hotkey": hold, "paste": false });
        std::fs::write(&p, json.to_string()).unwrap();
        let c = load(&p);
        assert_eq!(c.edit_hotkey, None, "same as push to talk");
        assert!(!c.paste);
        let mut own = hold.clone();
        own.key = Some("E".into());
        let json = serde_json::json!({ "edit_hotkey": own });
        std::fs::write(&p, json.to_string()).unwrap();
        assert_eq!(load(&p).edit_hotkey, Some(own));
        let toggle = crate::hotkey::default_toggle_combo();
        let json = serde_json::json!({ "edit_hotkey": toggle });
        std::fs::write(&p, json.to_string()).unwrap();
        assert_eq!(load(&p).edit_hotkey, None, "same as hands-free");
    }
    #[test]
    fn an_edit_shortcut_that_starts_another_one_is_refused() {
        use crate::hotkey::{Combo, Modifier::*};
        let combo = |m: &[crate::hotkey::Modifier], k: Option<&str>| Combo {
            modifiers: m.to_vec(),
            key: k.map(String::from),
        };
        let mut cfg = Config {
            hotkey: combo(&[Ctrl, Alt], None),
            toggle_hotkey: Some(combo(&[Fn, Shift], Some("Space"))),
            ..Config::default()
        };
        cfg.edit_hotkey = Some(combo(&[Fn, Shift], None));
        assert!(edit_clash(&cfg).is_err(), "fires on the way to hands-free");
        cfg.edit_hotkey = Some(combo(&[Ctrl], None));
        assert!(
            edit_clash(&cfg).is_err(),
            "single modifier is invalid anyway"
        );
        cfg.edit_hotkey = Some(combo(&[Ctrl, Alt], Some("E")));
        assert!(
            edit_clash(&cfg).is_ok(),
            "a hold that grows into edit is supported"
        );
        cfg.hotkey = combo(&[Ctrl, Alt, Shift], None);
        cfg.toggle_hotkey = None;
        cfg.edit_hotkey = Some(combo(&[Ctrl, Alt], None));
        assert!(
            edit_clash(&cfg).is_err(),
            "fires on the way to a bigger hold"
        );
        cfg.hotkey = combo(&[Ctrl, Alt], None);
        cfg.toggle_hotkey = Some(combo(&[Ctrl, Shift], None));
        cfg.edit_hotkey = Some(combo(&[Ctrl, Shift, Alt], Some("E")));
        assert!(
            edit_clash(&cfg).is_err(),
            "hands-free starts on the way to edit"
        );
    }
    #[test]
    fn toggle_can_be_turned_off() {
        let p = tmp("toggle-off");
        std::fs::write(&p, r#"{"toggle_hotkey":null}"#).unwrap();
        assert_eq!(load(&p).toggle_hotkey, None);
    }
    fn read_json(p: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    }

    #[test]
    fn save_goes_through_the_durable_replace_and_leaves_no_temp_file() {
        let p = tmp("durable");
        save(&p, &Config::default()).unwrap();
        save(&p, &Config::default()).unwrap();
        assert!(!with_suffix(&p, ".tmp").exists());
        assert_eq!(load(&p), Config::default());
    }

    #[test]
    fn keys_a_newer_build_wrote_survive_a_save() {
        let p = tmp("extra-keys");
        std::fs::write(
            &p,
            r#"{"paste":false,"future_flag":{"a":[1,2]},"zeta":"z"}"#,
        )
        .unwrap();
        let mut c = load(&p);
        c.sounds = false;
        save(&p, &c).unwrap();
        let json = read_json(&p);
        assert_eq!(json["future_flag"], serde_json::json!({"a":[1,2]}));
        assert_eq!(json["zeta"], "z");
        assert_eq!(json["paste"], false);
        assert_eq!(json["sounds"], false);
    }

    #[test]
    fn the_edit_shortcut_survives_the_durable_save_with_unknown_keys() {
        let p = tmp("edit-hk-save");
        std::fs::write(&p, r#"{"future_flag":1}"#).unwrap();
        let mut c = load(&p);
        let mut own = crate::hotkey::default_combo();
        own.key = Some("E".into());
        c.edit_hotkey = Some(own.clone());
        save(&p, &c).unwrap();
        assert_eq!(read_json(&p)["future_flag"], 1);
        assert_eq!(load(&p).edit_hotkey, Some(own));
        c.edit_hotkey = None;
        save(&p, &c).unwrap();
        assert_eq!(load(&p).edit_hotkey, None);
    }

    #[test]
    fn an_unreadable_theme_or_model_stays_in_the_file_until_the_user_picks_another() {
        let p = tmp("raw-theme");
        std::fs::write(
            &p,
            r#"{"theme":"neon","model":"huge-v9","appearance":"sepia"}"#,
        )
        .unwrap();
        let mut c = load(&p);
        assert_eq!((c.theme, c.appearance), (Theme::Pill, Appearance::System));
        c.paste = false;
        save(&p, &c).unwrap();
        let json = read_json(&p);
        assert_eq!(json["theme"], "neon");
        assert_eq!(json["model"], "huge-v9");
        assert_eq!(json["appearance"], "sepia");
        c.theme = Theme::Waveform;
        save(&p, &c).unwrap();
        assert_eq!(read_json(&p)["theme"], "waveform");
        c.theme = Theme::Pill;
        save(&p, &c).unwrap();
        assert_eq!(
            read_json(&p)["theme"],
            "pill",
            "a chosen value is never undone"
        );
    }

    #[test]
    fn a_readable_value_is_never_replaced_by_the_file_copy() {
        let p = tmp("raw-readable");
        std::fs::write(&p, r#"{"theme":"minimal"}"#).unwrap();
        let c = Config {
            theme: Theme::Pill,
            ..Config::default()
        };
        save(&p, &c).unwrap();
        assert_eq!(read_json(&p)["theme"], "pill");
    }

    #[test]
    fn the_first_save_by_a_new_version_keeps_the_old_file() {
        let p = tmp("ver-bak");
        std::fs::write(&p, r#"{"last_version":"0.14.6","paste":false}"#).unwrap();
        save_as(&p, &Config::default(), Some("0.15.0")).unwrap();
        let bak = with_suffix(&p, ".bak-0.14.6");
        assert_eq!(read_json(&bak)["paste"], false);
        save_as(&p, &Config::default(), None).unwrap();
        assert!(read_json(&bak)["paste"] == false);
    }

    #[test]
    fn no_versioned_backup_when_the_same_version_wrote_the_file() {
        let p = tmp("ver-same");
        std::fs::write(&p, r#"{"last_version":"0.15.0"}"#).unwrap();
        save_as(&p, &Config::default(), Some("0.15.0")).unwrap();
        assert!(!with_suffix(&p, ".bak-0.15.0").exists());
        let fresh = tmp("ver-fresh");
        save_as(&fresh, &Config::default(), Some("0.15.0")).unwrap();
        assert!(!with_suffix(&fresh, ".bak-unknown").exists());
    }

    #[test]
    fn a_file_without_a_version_is_backed_up_as_unknown_and_names_stay_safe() {
        let p = tmp("ver-unknown");
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        save_as(&p, &Config::default(), Some("0.15.0")).unwrap();
        assert!(with_suffix(&p, ".bak-unknown").exists());
        assert_eq!(backup_label(Some("../../x")), "unknown");
        assert_eq!(backup_label(Some("1.0/../x")), "1.0..x");
        assert_eq!(backup_label(Some("..")), "unknown");
        assert_eq!(backup_label(Some("")), "unknown");
        assert_eq!(backup_label(Some("0.14.6")), "0.14.6");
    }

    #[test]
    fn only_the_three_newest_versioned_backups_are_kept() {
        let found = vec![
            ("a".to_string(), 10),
            ("b".to_string(), 40),
            ("c".to_string(), 20),
            ("d".to_string(), 30),
            ("e".to_string(), 5),
        ];
        let mut gone = stale_backups(found, 3);
        gone.sort();
        assert_eq!(gone, ["a", "e"]);
        assert!(stale_backups(vec![("a".to_string(), 1)], 3).is_empty());
    }

    #[test]
    fn saving_over_a_directory_of_old_backups_prunes_to_three() {
        let p = tmp("ver-prune");
        for (i, v) in ["0.10.0", "0.11.0", "0.12.0", "0.13.0"].iter().enumerate() {
            let bak = with_suffix(&p, &format!(".bak-{v}"));
            std::fs::write(&bak, "{}").unwrap();
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + i as u64);
            std::fs::File::options()
                .write(true)
                .open(&bak)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        std::fs::write(&p, r#"{"last_version":"0.14.0"}"#).unwrap();
        save_as(&p, &Config::default(), Some("0.15.0")).unwrap();
        let dir = p.parent().unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("config.json.bak-"))
            .collect();
        names.sort();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names.contains(&"config.json.bak-0.14.0".to_string()));
        assert!(!names.contains(&"config.json.bak-0.10.0".to_string()));
    }

    #[test]
    fn a_broken_file_does_not_replace_a_good_backup() {
        let p = tmp("bak-keep");
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        load(&p);
        let bak = with_suffix(&p, ".bak");
        assert_eq!(read_json(&bak)["paste"], false);
        std::fs::write(&p, "").unwrap();
        assert_eq!(load(&p), Config::default());
        assert_eq!(
            read_json(&bak)["paste"],
            false,
            "the zero-length file stayed out of .bak"
        );
        std::fs::write(&bak, "{broken").unwrap();
        load(&p);
        assert_eq!(
            std::fs::read(&bak).unwrap(),
            b"",
            "no good copy: the broken file is kept for a look"
        );
    }

    #[test]
    fn loading_a_good_file_refreshes_the_backup() {
        let p = tmp("bak-refresh");
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        load(&p);
        std::fs::write(&p, r#"{"paste":true,"sounds":false}"#).unwrap();
        load(&p);
        assert_eq!(read_json(&with_suffix(&p, ".bak"))["sounds"], false);
    }

    #[test]
    fn new_settings_are_off_and_an_older_config_loads() {
        let c = Config::default();
        assert!(!c.builtin_microphone);
        assert_eq!((c.history_keep_days, c.notes_keep_days), (0, 0));
        let p = tmp("new-settings-old");
        std::fs::write(&p, r#"{"paste":false}"#).unwrap();
        assert_eq!(load(&p).history_keep_days, 0);
        std::fs::write(
            &p,
            r#"{"builtin_microphone":true,"history_keep_days":7,"notes_keep_days":30}"#,
        )
        .unwrap();
        let c = load(&p);
        assert!(c.builtin_microphone);
        assert_eq!((c.history_keep_days, c.notes_keep_days), (7, 30));
    }

    #[test]
    fn peek_reads_one_key_without_repairing_the_file() {
        let p = tmp("peek");
        std::fs::write(&p, r#"{"builtin_microphone":true,"hotkey":"junk"}"#).unwrap();
        assert_eq!(peek(&p, "builtin_microphone"), Some(Value::Bool(true)));
        assert_eq!(peek(&p, "missing"), None);
        assert_eq!(peek(&tmp("peek-none"), "x"), None);
        assert_eq!(peek_days(&p, "history_keep_days"), 0);
        assert!(!with_suffix(&p, ".bak").exists());
    }

    #[test]
    fn retention_cutoff_is_days_back_and_zero_keeps_everything() {
        assert_eq!(retention_cutoff(10 * DAY_MS, 0), None);
        assert_eq!(retention_cutoff(10 * DAY_MS, 7), Some(3 * DAY_MS));
        assert_eq!(retention_cutoff(DAY_MS, 90), Some(0), "never below zero");
        assert_eq!(retention_cutoff(DAY_MS, u32::MAX), Some(0));
        assert!(is_expired(99, 100) && !is_expired(100, 100) && !is_expired(101, 100));
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let p = tmp("perm");
        save(&p, &Config::default()).unwrap();
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn backups_hold_the_name_and_words_so_they_are_owner_only_too() {
        use std::os::unix::fs::PermissionsExt;
        let p = tmp("perm-bak");
        save_as(&p, &Config::default(), None).unwrap();
        std::fs::write(&p, r#"{"last_version":"0.16.0","user_name":"Ada"}"#).unwrap();
        load(&p);
        save_as(&p, &Config::default(), Some("0.17.0")).unwrap();
        for bak in [with_suffix(&p, ".bak"), with_suffix(&p, ".bak-0.16.0")] {
            let mode = std::fs::metadata(&bak).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{}", bak.display());
        }
    }

    // Every key 0.16.0 wrote, each away from its default, so a dropped or reset key shows.
    const CONFIG_0_16_0: &str = r#"{
        "hotkey": {"modifiers": ["Ctrl", "Shift"], "key": null},
        "toggle_hotkey": {"modifiers": ["Ctrl", "Alt"], "key": "H"},
        "translate": false, "language": "de", "paste": false, "smart_format": false,
        "restore_clipboard": true, "microphone": "USB Mic", "theme": "waveform",
        "show_overlay": false, "live_transcription": false,
        "overlay_pos": {"monitor": "Built-in", "x": 0.25, "y": 0.75},
        "sounds": false, "save_history": false, "autostart": true, "check_updates": false,
        "skip_update": "0.15.0", "diagnostic_log": false, "notes_consent_seen": true,
        "word_insights": false, "app_insights": false, "learn_my_voice": false,
        "setup_done": true, "user_name": "Ada", "accessibility_prompted": "0.16.0",
        "last_version": "0.16.0", "model": "base", "summary_model": "granite-micro",
        "appearance": "dark", "summaries": true, "echo_cancellation": false,
        "detect_calls": false, "speaking_border": true, "use_gpu": false,
        "word_replacements": [{"from": "gonna", "to": "going to"}],
        "vocabulary": ["Kubernetes"]
    }"#;

    #[test]
    fn a_0_16_0_config_round_trips_with_no_key_lost() {
        let p = tmp("from-0.16.0");
        std::fs::write(&p, CONFIG_0_16_0).unwrap();
        let old: Map<String, Value> = serde_json::from_str(CONFIG_0_16_0).unwrap();
        let defaults = default_fields();
        let added = [
            "builtin_microphone",
            "history_keep_days",
            "notes_keep_days",
            "double_tap_hands_free",
            "edit_hotkey",
            "spoken_commands",
            "press_enter_to_send",
            "learn_from_fixes",
        ];
        let mut known: Vec<&String> = defaults
            .keys()
            .filter(|k| !added.contains(&k.as_str()))
            .collect();
        known.sort();
        let mut listed: Vec<&String> = old.keys().collect();
        listed.sort();
        assert_eq!(listed, known, "the fixture lists every 0.16.0 key");
        for (key, value) in &old {
            assert_ne!(
                defaults.get(key),
                Some(value),
                "{key} must not be its default"
            );
        }
        let cfg = load(&p);
        save_as(&p, &cfg, Some("0.17.0")).unwrap();
        let Value::Object(saved) = read_json(&p) else {
            panic!("config is not an object")
        };
        for (key, value) in &old {
            assert_eq!(saved.get(key), Some(value), "{key} changed on save");
        }
        assert_eq!(saved["builtin_microphone"], false);
        assert_eq!(saved["history_keep_days"], 0);
        assert_eq!(saved["notes_keep_days"], 0);
        assert_eq!(saved["double_tap_hands_free"], false);
        assert_eq!(saved["edit_hotkey"], Value::Null);
        assert_eq!(saved["spoken_commands"], Config::default().spoken_commands);
        assert_eq!(saved["press_enter_to_send"], false);
        assert_eq!(saved["learn_from_fixes"], true);
        let bak = with_suffix(&p, ".bak-0.16.0");
        assert_eq!(
            read_json(&bak),
            Value::Object(old),
            "the old file is kept as it was"
        );
    }
}
