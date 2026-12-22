//! Clipboard writes marked private, so clipboard managers, Windows history and cloud sync skip them.

#[cfg(target_os = "macos")]
use arboard::SetExtApple;
#[cfg(windows)]
use arboard::SetExtWindows;
use std::time::Duration;

pub fn write_private(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let set = clipboard.set();
    #[cfg(target_os = "macos")]
    let set = set.exclude_from_history();
    #[cfg(windows)]
    let set = set
        .exclude_from_history()
        .exclude_from_cloud()
        .exclude_from_monitoring();
    set.text(text.to_string()).map_err(|e| e.to_string())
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

pub fn read_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// Empties the clipboard, for putting back a clipboard that held no text.
pub fn clear() -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.clear().map_err(|e| e.to_string())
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
}
