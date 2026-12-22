//! User settings in config.json.

use crate::hotkey::Combo;
use crate::models::ModelId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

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
    pub translate: bool,
    pub language: String,
    pub paste: bool,
    /// Tidy the transcript before pasting: spoken lists, fillers, spacing.
    pub smart_format: bool,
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
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: crate::hotkey::default_combo(),
            toggle_hotkey: Some(crate::hotkey::default_toggle_combo()),
            edit_hotkey: None,
            translate: true,
            language: "auto".into(),
            paste: true,
            smart_format: true,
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

fn backup(path: &Path) {
    let _ = std::fs::copy(path, with_suffix(path, ".bak"));
}

// Keeps every field that parses on its own; a bad field falls back to its default.
fn parse_fields(parsed: Map<String, Value>) -> (Config, bool) {
    if let Ok(cfg) = serde_json::from_value::<Config>(Value::Object(parsed.clone())) {
        return (cfg, false);
    }
    let mut fields = match serde_json::to_value(Config::default()) {
        Ok(Value::Object(map)) => map,
        _ => return (Config::default(), true),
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
    (cfg, true)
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
            backup(path);
            return Config::default();
        }
    };
    let had_setup = parsed.contains_key("setup_done");
    let (mut cfg, mut repaired) = parse_fields(parsed);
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
        repaired = true;
    }
    let toggle_bad = cfg.toggle_hotkey.as_ref().is_some_and(|t| {
        crate::hotkey::validate(t).is_err() || crate::hotkey::same(t, &cfg.hotkey)
    });
    if toggle_bad {
        let fallback = crate::hotkey::default_toggle_combo();
        cfg.toggle_hotkey = (!crate::hotkey::same(&fallback, &cfg.hotkey)).then_some(fallback);
        repaired = true;
    }
    if edit_clash(&cfg).is_err() {
        cfg.edit_hotkey = None;
        repaired = true;
    }
    if repaired {
        backup(path);
    }
    cfg
}

pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(cfg).map_err(std::io::Error::other)?;
    let tmp = with_suffix(path, ".tmp");
    // A leftover tmp could carry looser permissions.
    let _ = std::fs::remove_file(&tmp);
    let written = private_options()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(&json));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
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
    fn toggle_can_be_turned_off() {
        let p = tmp("toggle-off");
        std::fs::write(&p, r#"{"toggle_hotkey":null}"#).unwrap();
        assert_eq!(load(&p).toggle_hotkey, None);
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
}
