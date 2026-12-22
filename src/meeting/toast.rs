//! The "call detected" toast: a small window at the bottom of the screen in use, offering to take a note.

use crate::app;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const TOAST: &str = "toast";
const SIZE: (f64, f64) = (360.0, 60.0);
const GAP: f64 = 28.0;
/// How long an ignored toast stays; the page pauses this while the pointer is on it.
const SHOW_MS: u64 = 20_000;
/// The "call ended" prompt stays longer: it asks about something already running.
const ENDED_SHOW_MS: u64 = 30_000;

/// Made hidden at start, so its page is already listening when the first call is offered.
pub fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, TOAST, WebviewUrl::App("toast.html".into()))
        .title("local-stt call detected")
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(cfg!(target_os = "macos"))
        .visible_on_all_workspaces(true)
        // Never focusable, so it cannot take typing away from the call or the user's app.
        .visible(false)
        .focused(false)
        .focusable(false);
    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        builder.effects(
            EffectsBuilder::new()
                .effects([Effect::LiquidGlassRegular, Effect::HudWindow])
                .state(EffectState::Active)
                .radius(18.0)
                .build(),
        )
    };
    builder.build()
}

// Bottom centre of the screen the user is working on, in the units each OS positions windows in.
fn place(app: &AppHandle, win: &WebviewWindow) {
    let list = app::screens(app);
    let plain: Vec<crate::overlay::Screen> = list.iter().map(|(s, _)| s.clone()).collect();
    let focus = app::focus_point(app, &plain);
    let Some(screen) = crate::overlay::screen_for_point(&plain, focus).or(plain.first()) else {
        return;
    };
    let scale = list
        .iter()
        .find(|(s, _)| s.name == screen.name)
        .map_or(1.0, |(_, scale)| *scale);
    let units = if cfg!(target_os = "macos") {
        1.0
    } else {
        scale
    };
    let size = (SIZE.0 * units, SIZE.1 * units);
    let pos = crate::overlay::toast_pos(screen, size, GAP * units);
    if cfg!(target_os = "macos") {
        let _ = win.set_position(tauri::LogicalPosition::new(pos.0, pos.1));
    } else {
        let _ = win.set_position(tauri::PhysicalPosition::new(
            pos.0.round() as i32,
            pos.1.round() as i32,
        ));
    }
}

// Windows has no window glass, so the page draws its own surface when `solid` is true.
fn payload(call: &str, theme: crate::config::Appearance, solid: bool) -> Value {
    json!({ "kind": "start", "call": call, "showMs": SHOW_MS, "theme": theme, "solid": solid })
}

// The note-still-recording prompt; call is null when no call app was seen, never an empty name.
fn ended_payload(
    reason: super::ended::Reason,
    call: Option<&str>,
    note_id: &str,
    theme: crate::config::Appearance,
    solid: bool,
) -> Value {
    json!({
        "kind": "ended",
        "reason": reason.as_str(),
        "call": call,
        "noteId": note_id,
        "showMs": ENDED_SHOW_MS,
        "theme": theme,
        "solid": solid,
    })
}

/// Offers a note for this call.
pub fn show(app: &AppHandle, call: &str) {
    let Some(win) = app.get_webview_window(TOAST).or_else(|| create(app).ok()) else {
        return;
    };
    place(app, &win);
    let theme = app::shared_of(app).config().appearance;
    let _ = app.emit_to(TOAST, "toast", payload(call, theme, cfg!(windows)));
    let _ = win.show();
}

/// Asks whether to stop the note that is still recording; it never stops it.
pub fn show_ended(
    app: &AppHandle,
    reason: super::ended::Reason,
    call: Option<&str>,
    note_id: &str,
) {
    let Some(win) = app.get_webview_window(TOAST).or_else(|| create(app).ok()) else {
        return;
    };
    place(app, &win);
    let theme = app::shared_of(app).config().appearance;
    let body = ended_payload(reason, call, note_id, theme, cfg!(windows));
    let _ = app.emit_to(TOAST, "toast", body);
    let _ = win.show();
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(TOAST) {
        let _ = win.hide();
    }
}

/// Which toast is on screen, so a note starting hides only the offer to start one.
#[derive(PartialEq, Clone, Copy)]
enum Shown {
    Nothing,
    Start,
    Ended,
}

/// Watches for calls: one start toast per new call outside a note, one "Stop note?" prompt when a note's call looks over.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let mut detector = super::Detector::default();
        let mut ended = super::ended::Ended::default();
        let mut ended_note: Option<String> = None;
        let mut last_call: Option<&'static str> = None;
        let mut shown = Shown::Nothing;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(super::EVERY_SECS));
            if !app::shared_of(&app).config().detect_calls {
                continue;
            }
            let calls = super::live_calls();
            let note = crate::notes::session::active(&app);
            let busy = note.is_some();
            if busy && shown == Shown::Start || !busy && shown == Shown::Ended {
                hide(&app);
                shown = Shown::Nothing;
            }
            if let Some((id, _)) = &note {
                if ended_note.as_deref() != Some(id.as_str()) {
                    // A prompt left from the previous note must not offer to stop this one.
                    if shown == Shown::Ended {
                        hide(&app);
                        shown = Shown::Nothing;
                    }
                    ended.reset();
                    ended_note = Some(id.clone());
                    last_call = None;
                }
                last_call = calls.first().copied().or(last_call);
                let (others_at, me_at) = crate::notes::session::last_sound_ms();
                let now = app::now_ms();
                let look = super::ended::Look {
                    now_ms: now,
                    call_held: !calls.is_empty(),
                    others_idle_ms: now.saturating_sub(others_at),
                    me_idle_ms: now.saturating_sub(me_at),
                };
                if let Some(reason) = ended.update(&look) {
                    crate::diag::log(&format!("call ended prompt: {}", reason.as_str()));
                    show_ended(&app, reason, last_call, id);
                    shown = Shown::Ended;
                }
            } else {
                ended_note = None;
            }
            if let Some(call) = detector.update(&calls, busy) {
                crate::diag::log(&format!("call detected: {call}"));
                show(&app, call);
                shown = Shown::Start;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_carries_the_solid_flag_and_the_old_fields() {
        let p = payload("Zoom", crate::config::Appearance::Dark, true);
        assert_eq!(p["solid"], json!(true));
        assert_eq!(p["call"], json!("Zoom"));
        assert_eq!(p["showMs"], json!(SHOW_MS));
        assert_eq!(p["theme"], json!("dark"));
        assert_eq!(p["kind"], json!("start"));
        let mac = payload("Zoom", crate::config::Appearance::System, false);
        assert_eq!(mac["solid"], json!(false));
    }

    #[test]
    fn the_ended_prompt_has_its_own_kind_and_a_null_call_when_unknown() {
        use super::super::ended::Reason;
        let p = ended_payload(
            Reason::Released,
            Some("Zoom"),
            "n1",
            crate::config::Appearance::Dark,
            false,
        );
        assert_eq!(p["kind"], json!("ended"));
        assert_eq!(p["reason"], json!("released"));
        assert_eq!(p["call"], json!("Zoom"));
        assert_eq!(p["noteId"], json!("n1"));
        assert_eq!(p["showMs"], json!(ENDED_SHOW_MS));
        assert_eq!(p["solid"], json!(false));
        let q = ended_payload(
            Reason::Quiet,
            None,
            "n2",
            crate::config::Appearance::System,
            true,
        );
        assert_eq!(q["reason"], json!("quiet"));
        assert!(q["call"].is_null());
    }
}
