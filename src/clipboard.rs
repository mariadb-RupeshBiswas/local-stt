//! Clipboard writes marked private, so clipboard managers, Windows history and cloud sync skip them.

#[cfg(target_os = "macos")]
use arboard::SetExtApple;
#[cfg(windows)]
use arboard::SetExtWindows;
use std::time::Duration;

fn private_set(clipboard: &mut arboard::Clipboard) -> arboard::Set<'_> {
    let set = clipboard.set();
    #[cfg(target_os = "macos")]
    let set = set.exclude_from_history();
    #[cfg(windows)]
    let set = set
        .exclude_from_history()
        .exclude_from_cloud()
        .exclude_from_monitoring();
    set
}

pub fn write_private(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    private_set(&mut clipboard)
        .text(text.to_string())
        .map_err(|e| e.to_string())
}

// arboard retries a busy Windows clipboard only about 25 ms; a clipboard manager can hold it longer.
const RETRIES: u32 = 3;
const RETRY_GAP: Duration = Duration::from_millis(50);

/// `write_private`, tried again a few times 50 ms apart when the clipboard is busy.
pub fn write_private_retrying(text: &str) -> Result<(), String> {
    retry(RETRIES, RETRY_GAP, || write_private(text))
}

fn retry<T>(
    retries: u32,
    gap: Duration,
    mut op: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let mut result = op();
    for _ in 0..retries {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(gap);
        result = op();
    }
    result
}

/// What the clipboard held before a dictation: plain text and, for a rich copy, its HTML.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    text: Option<String>,
    html: Option<String>,
}

pub fn read_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// Empties the clipboard, for putting back a clipboard that held no text or HTML.
pub fn clear() -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.clear().map_err(|e| e.to_string())
}

/// Text and HTML in one clipboard session; images stay out (arboard's image-data feature is off).
pub fn read_saved() -> Option<Saved> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().ok();
    let html = clipboard.get().html().ok();
    saved_from(text, html)
}

fn saved_from(text: Option<String>, html: Option<String>) -> Option<Saved> {
    let html = html
        .map(|h| strip_wrapper(&h).to_string())
        .filter(|h| !h.trim().is_empty());
    let text = text.filter(|t| !t.is_empty());
    (text.is_some() || html.is_some()).then_some(Saved { text, html })
}

// arboard wraps HTML on macOS when writing; unwrapping on read stops the wrapper nesting on every restore.
const WRAP_HEAD: &str = r#"<html><head><meta http-equiv="content-type" content="text/html; charset=utf-8"></head><body>"#;
const WRAP_TAIL: &str = "</body></html>";

fn strip_wrapper(html: &str) -> &str {
    html.strip_prefix(WRAP_HEAD)
        .and_then(|rest| rest.strip_suffix(WRAP_TAIL))
        .unwrap_or(html)
}

/// Puts the saved clipboard back, with the same private marks as a dictation.
pub fn restore_private(saved: &Saved) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let set = private_set(&mut clipboard);
    match (&saved.text, &saved.html) {
        (_, Some(html)) => set.html(html.as_str(), saved.text.as_deref()),
        (Some(text), None) => set.text(text.as_str()),
        (None, None) => Ok(()),
    }
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_clipboard_that_frees_up_succeeds_on_a_later_try() {
        let mut calls = 0;
        let result = retry(3, Duration::ZERO, || {
            calls += 1;
            if calls < 3 {
                Err("busy".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Ok(()));
        assert_eq!(calls, 3);
    }

    #[test]
    fn a_clipboard_that_stays_busy_is_tried_four_times_then_fails() {
        let mut calls = 0;
        let result: Result<(), String> = retry(3, Duration::ZERO, || {
            calls += 1;
            Err("busy".to_string())
        });
        assert_eq!(result, Err("busy".to_string()));
        assert_eq!(calls, 4, "the first try plus three retries");
    }

    #[test]
    fn a_first_try_that_works_is_not_repeated() {
        let mut calls = 0;
        let result = retry(3, Duration::ZERO, || {
            calls += 1;
            Ok::<(), String>(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_text_only_clipboard_is_saved_as_text() {
        let saved = saved_from(Some("hi".into()), None).unwrap();
        assert_eq!(saved.text.as_deref(), Some("hi"));
        assert_eq!(saved.html, None);
    }

    #[test]
    fn a_rich_copy_keeps_its_html_beside_the_text() {
        let saved = saved_from(Some("hi".into()), Some("<b>hi</b>".into())).unwrap();
        assert_eq!(saved.html.as_deref(), Some("<b>hi</b>"));
        assert_eq!(saved.text.as_deref(), Some("hi"));
    }

    #[test]
    fn an_html_only_clipboard_is_still_saved() {
        let saved = saved_from(None, Some("<i>x</i>".into())).unwrap();
        assert_eq!(saved.text, None);
    }

    #[test]
    fn an_empty_or_blank_clipboard_saves_nothing() {
        assert_eq!(saved_from(None, None), None);
        assert_eq!(saved_from(Some(String::new()), Some("  ".into())), None);
    }

    #[test]
    fn the_wrapper_arboard_adds_is_taken_off_once() {
        let wrapped = format!("{WRAP_HEAD}<b>x</b>{WRAP_TAIL}");
        assert_eq!(strip_wrapper(&wrapped), "<b>x</b>");
        assert_eq!(strip_wrapper("<b>x</b>"), "<b>x</b>");
    }
}
